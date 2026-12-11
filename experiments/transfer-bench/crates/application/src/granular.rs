//! Persist-before-acknowledge orchestration for a granular batch.
use sendnear_domain::{
    granular::{Batch, Command, Error, Event, Lease},
    transfer::TransferId,
};
use std::fmt;

pub trait Journal {
    type Error: std::error::Error;
    /// Atomically persist the complete scheduler snapshot against the previous
    /// sequence, or fail without changing it. No worker may act before success.
    fn commit(&mut self, expected: u64, next: &Batch) -> Result<(), Self::Error>;
}
#[derive(Debug)]
pub enum Failure<E> {
    Domain(Error),
    Journal(E),
    SequenceExhausted,
    WrongBatch,
    Poisoned,
}
impl<E: fmt::Display> fmt::Display for Failure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(e) => write!(f, "{e}"),
            Self::Journal(_) => f.write_str("Granular journal unavailable"),
            Self::SequenceExhausted => f.write_str("Granular sequence exhausted"),
            Self::WrongBatch => f.write_str("Wrong batch"),
            Self::Poisoned => f.write_str("Granular coordinator requires reconciliation"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Failure<E> {}
pub struct Coordinator<J> {
    batch: Batch,
    journal: J,
    sequence: u64,
    poisoned: bool,
}
impl<J: Journal> Coordinator<J> {
    /// Only construct after the journal has atomically recorded the initial batch.
    pub fn new(batch: Batch, journal: J) -> Self {
        Self {
            batch,
            journal,
            sequence: 0,
            poisoned: false,
        }
    }
    pub fn batch(&self) -> &Batch {
        &self.batch
    }
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn poisoned(&self) -> bool {
        self.poisoned
    }
    fn apply<T>(
        &mut self,
        change: impl FnOnce(&mut Batch) -> Result<T, Error>,
        persist: bool,
    ) -> Result<T, Failure<J::Error>> {
        if self.poisoned {
            return Err(Failure::Poisoned);
        }
        let mut candidate = self.batch.clone();
        let result = change(&mut candidate).map_err(Failure::Domain)?;
        if persist {
            let sequence = self
                .sequence
                .checked_add(1)
                .ok_or(Failure::SequenceExhausted)?;
            if let Err(e) = self.journal.commit(self.sequence, &candidate) {
                // A commit error can leave its outcome uncertain. Never allow
                // more work from this coordinator until storage is reconciled.
                self.poisoned = true;
                return Err(Failure::Journal(e));
            }
            self.sequence = sequence;
        }
        self.batch = candidate;
        Ok(result)
    }
    pub fn admit(&mut self) -> Result<Option<Lease>, Failure<J::Error>> {
        if self.poisoned {
            return Err(Failure::Poisoned);
        }
        if self.batch.active() >= sendnear_domain::granular::ACTIVE_LANES
            || !self
                .batch
                .rows()
                .iter()
                .any(|r| r.state() == sendnear_domain::granular::State::Queued)
        {
            return Ok(None);
        }
        self.apply(Batch::admit, true)
    }
    pub fn command(
        &mut self,
        id: &TransferId,
        index: usize,
        generation: u64,
        revision: u64,
        command: Command,
    ) -> Result<(), Failure<J::Error>> {
        if self.batch.id() != id {
            return Err(Failure::WrongBatch);
        }
        let row = self
            .batch
            .rows()
            .get(index)
            .ok_or(Failure::Domain(Error::UnknownFile))?;
        if row.generation() != generation {
            return Err(Failure::Domain(Error::StaleAttempt));
        }
        self.apply(|b| b.command(index, revision, command), true)
    }
    pub fn cleanup_lease(&mut self, index: usize) -> Result<Lease, Failure<J::Error>> {
        self.apply(|b| b.cleanup_lease(index), true)
    }
    pub fn event(&mut self, lease: Lease, event: Event) -> Result<(), Failure<J::Error>> {
        // A verified checkpoint is already durable in the storage adapter.
        // Domain checkpoint updates validate before mutation; avoid both SQL
        // and a full manifest clone per chunk. Transitions persist the snapshot.
        if self.poisoned {
            return Err(Failure::Poisoned);
        }
        if matches!(event, Event::Checkpoint(_)) {
            return self.batch.event(lease, event).map_err(Failure::Domain);
        }
        self.apply(|b| b.event(lease, event), true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use sendnear_domain::{
        granular::{CHECKPOINT_BYTES, State},
        manifest::{Manifest, ManifestEntry},
    };
    use std::io;
    struct Fake {
        fail_at: u64,
        commits: u64,
    }
    impl Journal for Fake {
        type Error = io::Error;
        fn commit(&mut self, expected: u64, _: &Batch) -> Result<(), Self::Error> {
            assert_eq!(expected, self.commits);
            if expected == self.fail_at {
                return Err(io::Error::other("injected write failure"));
            }
            self.commits += 1;
            Ok(())
        }
    }
    fn service(fail_at: u64) -> Coordinator<Fake> {
        let batch = Batch::new(
            TransferId::parse(&"a".repeat(32)).unwrap(),
            Manifest::new(vec![ManifestEntry {
                name: "x".into(),
                size: 2 * CHECKPOINT_BYTES,
                hash: [1; 32],
            }])
            .unwrap(),
        );
        Coordinator::new(
            batch,
            Fake {
                fail_at,
                commits: 0,
            },
        )
    }
    #[test]
    fn failed_admission_never_returns_lease() {
        let mut s = service(0);
        assert!(matches!(s.admit(), Err(Failure::Journal(_))));
        assert_eq!(s.batch().rows()[0].state(), State::Queued);
        assert!(s.poisoned());
        assert!(matches!(s.admit(), Err(Failure::Poisoned)));
    }
    #[test]
    fn checkpoint_does_not_write_sql_and_pause_persists() {
        let mut s = service(u64::MAX);
        let lease = s.admit().unwrap().unwrap();
        s.event(lease, Event::Checkpoint(CHECKPOINT_BYTES)).unwrap();
        assert_eq!(s.sequence(), 1);
        let id = s.batch().id().clone();
        let row = &s.batch().rows()[0];
        let (generation, rev) = (row.generation(), row.revision());
        assert!(matches!(
            s.command(&id, 0, generation + 1, rev, Command::Pause),
            Err(Failure::Domain(Error::StaleAttempt))
        ));
        s.command(&id, 0, generation, rev, Command::Pause).unwrap();
        s.event(lease, Event::Paused(CHECKPOINT_BYTES)).unwrap();
        assert_eq!(s.sequence(), 3);
        assert_eq!(s.batch().rows()[0].state(), State::Paused);
    }
    #[test]
    fn failed_publication_seal_never_authorizes_publish() {
        let mut s = service(2);
        let lease = s.admit().unwrap().unwrap();
        s.event(lease, Event::Checkpoint(2 * CHECKPOINT_BYTES))
            .unwrap();
        s.event(lease, Event::VerificationStarted).unwrap();
        assert!(matches!(
            s.event(lease, Event::PublicationSealed),
            Err(Failure::Journal(_))
        ));
        assert_eq!(s.batch().rows()[0].state(), State::Verifying);
        assert!(s.poisoned());
    }
}
