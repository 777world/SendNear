//! Read-only telemetry for the ordered v1 manifest. A digest ACK is not a
//! public-destination receipt. Stable ordinals are scoped to a local attempt.
use crate::manifest::Manifest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePhase {
    Queued,
    Transferring,
    AwaitingVerification,
    Verifying,
    Verified,
    Published,
}

impl FilePhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Transferring => "transferring",
            Self::AwaitingVerification => "awaiting_verification",
            Self::Verifying => "verifying",
            Self::Verified => "verified",
            Self::Published => "published",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileEvent {
    Start,
    Payload(u64),
    PayloadSent,
    VerifyStart,
    VerifyBytes(u64),
    Verified,
    Published,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackingError {
    UnknownFile,
    InvalidTransition,
    InvalidByteCount,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileProgress {
    pub name: String,
    pub size: u64,
    pub payload_bytes: u64,
    pub verification_bytes: u64,
    pub phase: FilePhase,
}

impl FileProgress {
    fn apply(&mut self, event: FileEvent) -> Result<(), TrackingError> {
        use FileEvent as E;
        use FilePhase as P;
        use TrackingError as Err;
        // A peer ACK may race the sender's final flush. A late payload event
        // must not regress the verified row or count its bytes twice.
        if matches!(self.phase, P::Verified | P::Published) {
            return match event {
                E::Payload(_) | E::PayloadSent | E::Verified => Ok(()),
                E::Published if self.phase == P::Verified => {
                    self.phase = P::Published;
                    Ok(())
                }
                E::Published => Ok(()),
                _ => Err(Err::InvalidTransition),
            };
        }
        match event {
            E::Start if self.phase == P::Queued => self.phase = P::Transferring,
            E::Payload(bytes) if self.phase == P::Transferring => {
                self.payload_bytes = self.payload_bytes.checked_add(bytes)
                    .filter(|&n| n <= self.size).ok_or(Err::InvalidByteCount)?;
            }
            E::PayloadSent if self.phase == P::Transferring && self.payload_bytes == self.size => {
                self.phase = P::AwaitingVerification;
            }
            E::VerifyStart if self.phase == P::Transferring && self.payload_bytes == self.size => {
                self.phase = P::Verifying;
            }
            E::VerifyBytes(bytes) if self.phase == P::Verifying => {
                self.verification_bytes = self.verification_bytes.checked_add(bytes)
                    .filter(|&n| n <= self.size).ok_or(Err::InvalidByteCount)?;
            }
            E::Verified if matches!(self.phase, P::Transferring | P::AwaitingVerification | P::Verifying) => {
                // Caller emits this ONLY after digest validation. For sender
                // pipelining the authenticated ACK proves the full payload.
                self.payload_bytes = self.size;
                self.phase = P::Verified;
            }
            _ => return Err(Err::InvalidTransition),
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct BatchProgress {
    files: Vec<FileProgress>,
    valid: bool,
}

impl BatchProgress {
    pub fn new(manifest: &Manifest) -> Self {
        Self {
            files: manifest.files().iter().map(|entry| FileProgress {
                name: entry.name.clone(), size: entry.size, payload_bytes: 0,
                verification_bytes: 0, phase: FilePhase::Queued,
            }).collect(),
            valid: true,
        }
    }
    pub fn files(&self) -> &[FileProgress] { &self.files }
    pub const fn valid(&self) -> bool { self.valid }
    pub fn apply(&mut self, index: usize, event: FileEvent) -> Result<(), TrackingError> {
        let result = self.files.get_mut(index).ok_or(TrackingError::UnknownFile)
            .and_then(|file| file.apply(event));
        if result.is_err() { self.valid = false; }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::ManifestEntry;
    fn batch() -> BatchProgress {
        BatchProgress::new(&Manifest::new(vec![
            ManifestEntry{name:"a.bin".into(),size:8,hash:[1;32]},
            ManifestEntry{name:"empty.txt".into(),size:0,hash:[2;32]},
            ManifestEntry{name:"folder/c.bin".into(),size:3,hash:[3;32]},
        ]).unwrap())
    }
    #[test]
    fn rows_are_independent_and_publication_is_explicit() {
        let mut b=batch();
        b.apply(0,FileEvent::Start).unwrap();
        b.apply(0,FileEvent::Payload(4)).unwrap();
        assert_eq!(b.files()[0].payload_bytes,4);
        assert_eq!(b.files()[2].phase,FilePhase::Queued);
        b.apply(0,FileEvent::Payload(4)).unwrap();
        b.apply(0,FileEvent::VerifyStart).unwrap();
        b.apply(0,FileEvent::VerifyBytes(8)).unwrap();
        b.apply(0,FileEvent::Verified).unwrap();
        assert_eq!(b.files()[0].phase,FilePhase::Verified);
        b.apply(0,FileEvent::Published).unwrap();
        assert_eq!(b.files()[0].phase,FilePhase::Published);
        b.apply(1,FileEvent::Start).unwrap();
        b.apply(1,FileEvent::PayloadSent).unwrap();
        b.apply(1,FileEvent::Verified).unwrap();
        assert_eq!(b.files()[1].payload_bytes,0);
        assert!(b.valid());
    }
    #[test]
    fn pipelined_ack_does_not_regress() {
        let mut b=batch();
        b.apply(0,FileEvent::Start).unwrap();
        b.apply(0,FileEvent::Verified).unwrap();
        b.apply(0,FileEvent::Payload(8)).unwrap();
        b.apply(0,FileEvent::PayloadSent).unwrap();
        assert_eq!(b.files()[0].payload_bytes,8);
        assert_eq!(b.files()[0].phase,FilePhase::Verified);
        assert!(b.valid());
    }
    #[test]
    fn invalid_events_disable_telemetry_not_transfer() {
        let mut b=batch();
        assert_eq!(b.apply(2,FileEvent::Published),Err(TrackingError::InvalidTransition));
        assert!(!b.valid());
        b.apply(2,FileEvent::Start).unwrap();
        assert_eq!(b.apply(2,FileEvent::Payload(u64::MAX)),Err(TrackingError::InvalidByteCount));
        assert_eq!(b.files()[2].payload_bytes,0);
        assert_eq!(b.apply(128,FileEvent::Start),Err(TrackingError::UnknownFile));
    }
}
