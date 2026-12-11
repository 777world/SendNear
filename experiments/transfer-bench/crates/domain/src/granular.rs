//! Independent-file scheduling policy; no networking, storage or framework dependencies.
use crate::{manifest::Manifest, transfer::TransferId};
use std::fmt;

pub const CHECKPOINT_BYTES: u64 = 4 * 1024 * 1024;
pub const ACTIVE_LANES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Queued,
    Running,
    PauseRequested,
    Paused,
    CancelRequested,
    Verifying,
    Publishing,
    Completed,
    Cancelled,
    Failed,
    PublicationUnknown,
}
impl State {
    pub const fn terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Cancelled | Self::Failed | Self::PublicationUnknown
        )
    }
    const fn occupies_lane(self) -> bool {
        matches!(
            self,
            Self::Running | Self::PauseRequested | Self::Verifying | Self::Publishing
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Pause,
    Resume,
    Cancel,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Checkpoint(u64),
    Paused(u64),
    Cancelled,
    VerificationStarted,
    PublicationSealed,
    Published,
    Failed,
    PublicationUnknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    UnknownFile,
    WrongBatch,
    StaleRevision,
    StaleAttempt,
    InvalidTransition,
    InvalidCheckpoint,
    CounterExhausted,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    batch: [u8; 32],
    index: usize,
    generation: u64,
    offset: u64,
    cleanup: bool,
}
impl Lease {
    pub const fn index(self) -> usize {
        self.index
    }
    pub const fn generation(self) -> u64 {
        self.generation
    }
    pub const fn offset(self) -> u64 {
        self.offset
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    state: State,
    size: u64,
    durable: u64,
    generation: u64,
    revision: u64,
    // Cancellation of an active worker must retain its lane until cleanup.
    lane: bool,
    cleanup_claimed: bool,
}
impl Row {
    pub const fn state(&self) -> State {
        self.state
    }
    pub const fn size(&self) -> u64 {
        self.size
    }
    pub const fn durable(&self) -> u64 {
        self.durable
    }
    pub const fn revision(&self) -> u64 {
        self.revision
    }
    pub const fn generation(&self) -> u64 {
        self.generation
    }
    fn boundary(&self, n: u64) -> bool {
        n >= self.durable
            && n <= self.size
            && (n == self.size || n.is_multiple_of(CHECKPOINT_BYTES))
    }
    fn bump(&mut self) -> Result<(), Error> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(Error::CounterExhausted)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub planned_bytes: u64,
    pub completed_bytes: u64,
    pub completed: usize,
    pub cancelled: usize,
    pub failed: usize,
    pub unknown: usize,
    pub terminal: bool,
}
#[derive(Clone, Debug)]
pub struct Batch {
    id: TransferId,
    manifest: Manifest,
    rows: Vec<Row>,
}
impl Batch {
    pub fn new(id: TransferId, manifest: Manifest) -> Self {
        let rows = manifest
            .files()
            .iter()
            .map(|f| Row {
                state: State::Queued,
                size: f.size,
                durable: 0,
                generation: 0,
                revision: 0,
                lane: false,
                cleanup_claimed: false,
            })
            .collect();
        Self { id, manifest, rows }
    }
    pub fn id(&self) -> &TransferId {
        &self.id
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    fn tag(&self) -> [u8; 32] {
        let mut tag = [0; 32];
        tag.copy_from_slice(self.id.as_str().as_bytes());
        tag
    }
    pub fn active(&self) -> usize {
        self.rows.iter().filter(|r| r.lane).count()
    }
    pub fn summary(&self) -> Summary {
        let mut s = Summary {
            planned_bytes: self.manifest.total(),
            completed_bytes: 0,
            completed: 0,
            cancelled: 0,
            failed: 0,
            unknown: 0,
            terminal: true,
        };
        for r in &self.rows {
            match r.state {
                State::Completed => {
                    s.completed += 1;
                    s.completed_bytes += r.size;
                }
                State::Cancelled => s.cancelled += 1,
                State::Failed => s.failed += 1,
                State::PublicationUnknown => s.unknown += 1,
                _ => s.terminal = false,
            }
        }
        s
    }
    pub fn admit(&mut self) -> Result<Option<Lease>, Error> {
        if self.active() >= ACTIVE_LANES {
            return Ok(None);
        }
        let batch = self.tag();
        let Some((index, row)) = self
            .rows
            .iter_mut()
            .enumerate()
            .find(|(_, r)| r.state == State::Queued)
        else {
            return Ok(None);
        };
        let generation = row
            .generation
            .checked_add(1)
            .ok_or(Error::CounterExhausted)?;
        row.bump()?;
        row.generation = generation;
        row.state = State::Running;
        row.lane = true;
        Ok(Some(Lease {
            batch,
            index,
            generation,
            offset: row.durable,
            cleanup: false,
        }))
    }
    pub fn command(&mut self, index: usize, revision: u64, command: Command) -> Result<(), Error> {
        let row = self.rows.get_mut(index).ok_or(Error::UnknownFile)?;
        if revision != row.revision {
            return Err(Error::StaleRevision);
        }
        let next = match (row.state, command) {
            (State::Queued, Command::Pause) => State::Paused,
            (State::Running, Command::Pause) => State::PauseRequested,
            (State::Paused, Command::Resume) => State::Queued,
            // Never-started rows have no retained data; resumed queued rows do.
            (State::Queued | State::Paused, Command::Cancel) if row.generation == 0 => {
                State::Cancelled
            }
            (
                State::Queued
                | State::Paused
                | State::Running
                | State::PauseRequested
                | State::Verifying,
                Command::Cancel,
            ) => State::CancelRequested,
            _ => return Err(Error::InvalidTransition),
        };
        row.bump()?;
        row.state = next;
        Ok(())
    }
    /// Cleanup lease for a cancelled inactive row, with no payload lane.
    pub fn cleanup_lease(&mut self, index: usize) -> Result<Lease, Error> {
        let batch = self.tag();
        let r = self.rows.get_mut(index).ok_or(Error::UnknownFile)?;
        if r.state != State::CancelRequested || r.lane || r.cleanup_claimed {
            return Err(Error::InvalidTransition);
        }
        r.cleanup_claimed = true;
        Ok(Lease {
            batch,
            index,
            generation: r.generation,
            offset: r.durable,
            cleanup: true,
        })
    }
    /// Only the owner of a live attempt (or explicit cleanup lease) may report events.
    pub fn event(&mut self, lease: Lease, event: Event) -> Result<(), Error> {
        if lease.batch != self.tag() {
            return Err(Error::WrongBatch);
        }
        let r = self.rows.get_mut(lease.index).ok_or(Error::UnknownFile)?;
        if lease.generation != r.generation {
            return Err(Error::StaleAttempt);
        }
        if lease.cleanup {
            if r.lane
                || !r.cleanup_claimed
                || r.state != State::CancelRequested
                || !matches!(event, Event::Cancelled | Event::Failed)
            {
                return Err(Error::InvalidTransition);
            }
        } else if !r.lane {
            return Err(Error::InvalidTransition);
        }
        let (next, offset) = match (r.state, event) {
            (
                State::Running | State::PauseRequested | State::CancelRequested,
                Event::Checkpoint(n),
            ) if r.lane => {
                if !r.boundary(n) {
                    return Err(Error::InvalidCheckpoint);
                }
                (r.state, n)
            }
            (State::PauseRequested, Event::Paused(n)) => {
                if !r.boundary(n) {
                    return Err(Error::InvalidCheckpoint);
                }
                (State::Paused, n)
            }
            (State::CancelRequested, Event::Cancelled) => (State::Cancelled, r.durable),
            (State::Running, Event::VerificationStarted) if r.durable == r.size => {
                (State::Verifying, r.durable)
            }
            (State::Verifying, Event::PublicationSealed) => (State::Publishing, r.durable),
            (State::Publishing, Event::Published) => (State::Completed, r.durable),
            (State::Publishing, Event::Failed | Event::PublicationUnknown) => {
                (State::PublicationUnknown, r.durable)
            }
            (
                State::Running | State::PauseRequested | State::CancelRequested | State::Verifying,
                Event::Failed,
            ) => (State::Failed, r.durable),
            _ => return Err(Error::InvalidTransition),
        };
        // Byte telemetry does not invalidate a command based on the same state.
        if next != r.state {
            r.bump()?;
        }
        r.state = next;
        r.durable = offset;
        r.lane = next.occupies_lane() || (next == State::CancelRequested && r.lane);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::ManifestEntry;
    fn batch() -> Batch {
        Batch::new(
            TransferId::parse("0123456789abcdef0123456789abcdef").unwrap(),
            Manifest::new(
                (0..4)
                    .map(|i| ManifestEntry {
                        name: format!("{i}.bin"),
                        size: 2 * CHECKPOINT_BYTES,
                        hash: [i; 32],
                    })
                    .collect(),
            )
            .unwrap(),
        )
    }
    fn cmd(b: &mut Batch, i: usize, c: Command) {
        b.command(i, b.rows()[i].revision(), c).unwrap();
    }
    fn finish(b: &mut Batch, l: Lease) {
        b.event(l, Event::Checkpoint(2 * CHECKPOINT_BYTES)).unwrap();
        b.event(l, Event::VerificationStarted).unwrap();
        b.event(l, Event::PublicationSealed).unwrap();
        b.event(l, Event::Published).unwrap();
    }
    #[test]
    fn pause_releases_only_its_lane_and_resume_keeps_checkpoint() {
        let mut b = batch();
        let a = b.admit().unwrap().unwrap();
        let c = b.admit().unwrap().unwrap();
        assert!(b.admit().unwrap().is_none());
        b.event(a, Event::Checkpoint(CHECKPOINT_BYTES)).unwrap();
        cmd(&mut b, 0, Command::Pause);
        assert_eq!(b.active(), 2);
        b.event(a, Event::Paused(CHECKPOINT_BYTES)).unwrap();
        let d = b.admit().unwrap().unwrap();
        assert_eq!(d.index(), 2);
        finish(&mut b, c);
        finish(&mut b, d);
        cmd(&mut b, 0, Command::Resume);
        let resumed = b.admit().unwrap().unwrap();
        assert_eq!(resumed.offset(), CHECKPOINT_BYTES);
        assert_ne!(a.generation(), resumed.generation());
        assert_eq!(b.event(a, Event::Failed), Err(Error::StaleAttempt));
        finish(&mut b, resumed);
        let rev = b.rows()[3].revision();
        b.command(3, rev, Command::Cancel).unwrap();
        assert_eq!(b.summary().completed, 3);
        assert_eq!(b.summary().cancelled, 1);
        assert!(b.summary().terminal);
        assert_eq!(b.summary().completed_bytes, 6 * CHECKPOINT_BYTES);
    }
    #[test]
    fn cancellation_waits_for_cleanup_and_preserves_other_lane() {
        let mut b = batch();
        let a = b.admit().unwrap().unwrap();
        let c = b.admit().unwrap().unwrap();
        cmd(&mut b, 0, Command::Cancel);
        assert_eq!(b.active(), 2);
        assert_eq!(
            b.event(a, Event::PublicationSealed),
            Err(Error::InvalidTransition)
        );
        b.event(a, Event::Cancelled).unwrap();
        assert_eq!(b.active(), 1);
        finish(&mut b, c);
        assert_eq!(b.rows()[0].state(), State::Cancelled);
        assert_eq!(b.rows()[1].state(), State::Completed);
    }
    #[test]
    fn stale_commands_and_invalid_offsets_do_not_mutate() {
        let mut b = batch();
        let a = b.admit().unwrap().unwrap();
        let row = b.rows()[0].clone();
        assert_eq!(b.command(0, 0, Command::Cancel), Err(Error::StaleRevision));
        assert_eq!(
            b.event(a, Event::Checkpoint(1)),
            Err(Error::InvalidCheckpoint)
        );
        assert_eq!(
            b.event(a, Event::Checkpoint(u64::MAX)),
            Err(Error::InvalidCheckpoint)
        );
        assert_eq!(
            b.event(a, Event::VerificationStarted),
            Err(Error::InvalidTransition)
        );
        assert_eq!(b.rows()[0], row);
    }
    #[test]
    fn publication_seal_is_irreversible() {
        let mut b = batch();
        let a = b.admit().unwrap().unwrap();
        b.event(a, Event::Checkpoint(2 * CHECKPOINT_BYTES)).unwrap();
        b.event(a, Event::VerificationStarted).unwrap();
        b.event(a, Event::PublicationSealed).unwrap();
        let rev = b.rows()[0].revision();
        assert_eq!(
            b.command(0, rev, Command::Cancel),
            Err(Error::InvalidTransition)
        );
        b.event(a, Event::Failed).unwrap();
        assert_eq!(b.rows()[0].state(), State::PublicationUnknown);
        assert_eq!(b.summary().unknown, 1);
        assert_eq!(b.summary().completed, 0);
        assert_eq!(
            b.command(0, b.rows()[0].revision(), Command::Resume),
            Err(Error::InvalidTransition)
        );
    }
    #[test]
    fn paused_retained_data_requires_cleanup() {
        let mut b = batch();
        let a = b.admit().unwrap().unwrap();
        cmd(&mut b, 0, Command::Pause);
        b.event(a, Event::Paused(0)).unwrap();
        cmd(&mut b, 0, Command::Cancel);
        assert_eq!(b.rows()[0].state(), State::CancelRequested);
        assert_eq!(b.event(a, Event::Cancelled), Err(Error::InvalidTransition));
        let cleanup = b.cleanup_lease(0).unwrap();
        assert_eq!(b.cleanup_lease(0), Err(Error::InvalidTransition));
        b.event(cleanup, Event::Cancelled).unwrap();
        assert_eq!(b.rows()[0].state(), State::Cancelled);
    }
    #[test]
    fn progress_does_not_invalidate_current_control_revision() {
        let mut b = batch();
        let lease = b.admit().unwrap().unwrap();
        let rev = b.rows()[0].revision();
        b.event(lease, Event::Checkpoint(CHECKPOINT_BYTES)).unwrap();
        b.command(0, rev, Command::Pause).unwrap();
        assert_eq!(
            b.command(0, rev, Command::Cancel),
            Err(Error::StaleRevision)
        );
    }
    #[test]
    fn leases_are_bound_to_batch() {
        let mut a = batch();
        let lease = a.admit().unwrap().unwrap();
        let mut other = Batch::new(
            TransferId::parse("1123456789abcdef0123456789abcdef").unwrap(),
            a.manifest().clone(),
        );
        other.admit().unwrap().unwrap();
        assert_eq!(
            other.event(lease, Event::Checkpoint(CHECKPOINT_BYTES)),
            Err(Error::WrongBatch)
        );
    }
    #[test]
    fn zero_size_still_requires_publication() {
        let mut b = Batch::new(
            TransferId::parse("0123456789abcdef0123456789abcdef").unwrap(),
            Manifest::new(vec![ManifestEntry {
                name: "empty".into(),
                size: 0,
                hash: [0; 32],
            }])
            .unwrap(),
        );
        let a = b.admit().unwrap().unwrap();
        assert!(!b.summary().terminal);
        b.event(a, Event::VerificationStarted).unwrap();
        b.event(a, Event::PublicationSealed).unwrap();
        assert!(!b.summary().terminal);
        b.event(a, Event::Published).unwrap();
        assert!(b.summary().terminal);
    }
}
