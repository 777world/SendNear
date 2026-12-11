//! Bounded v2 headers. A matching binding is necessary, never sufficient for consent.
//! This module does not negotiate capabilities or open a listener.
use sendnear_domain::{
    granular::{CHECKPOINT_BYTES, Command, State},
    manifest::Manifest,
    transfer::TransferId,
};
use std::fmt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const HEADER_BYTES: usize = 63;
const MAGIC: [u8; 4] = *b"SNB2";
pub type Digest = [u8; 32];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    batch: TransferId,
    session: TransferId,
    sender: Digest,
    receiver: Digest,
    manifest: Manifest,
    tag: Digest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Sender,
    Receiver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidIdentity,
    WrongPeer,
    InvalidHeader,
    WrongBinding,
    UnknownFile,
    InvalidField,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Granular protocol: {self:?}")
    }
}
impl std::error::Error for Error {}

impl Binding {
    /// Caller supplies certificate hashes obtained from an authenticated connection
    /// and the exact manifest approved by the receiver. No consent is inferred here.
    pub fn new(
        batch: TransferId,
        session: TransferId,
        sender: Digest,
        receiver: Digest,
        manifest: Manifest,
    ) -> Result<Self, Error> {
        if sender == receiver || sender == [0; 32] || receiver == [0; 32] || batch == session {
            return Err(Error::InvalidIdentity);
        }
        let mut h = blake3::Hasher::new_derive_key("SendNear granular batch binding v2");
        h.update(batch.as_str().as_bytes());
        h.update(session.as_str().as_bytes());
        h.update(&sender);
        h.update(&receiver);
        h.update(&(manifest.files().len() as u16).to_be_bytes());
        for entry in manifest.files() {
            h.update(&(entry.name.len() as u32).to_be_bytes());
            h.update(entry.name.as_bytes());
            h.update(&entry.size.to_be_bytes());
            h.update(&entry.hash);
        }
        let tag = *h.finalize().as_bytes();
        Ok(Self {
            batch,
            session,
            sender,
            receiver,
            manifest,
            tag,
        })
    }
    pub fn batch(&self) -> &TransferId {
        &self.batch
    }
    pub fn session(&self) -> &TransferId {
        &self.session
    }
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn tag(&self) -> Digest {
        self.tag
    }
    pub fn authenticate(&self, role: Role, local: Digest, peer: Digest) -> Result<(), Error> {
        let expected = match role {
            Role::Sender => (self.sender, self.receiver),
            Role::Receiver => (self.receiver, self.sender),
        };
        if (local, peer) != expected {
            return Err(Error::WrongPeer);
        }
        Ok(())
    }
    fn validate(&self, frame: Frame) -> Result<(), Error> {
        let file = self
            .manifest
            .files()
            .get(frame.index as usize)
            .ok_or(Error::UnknownFile)?;
        let boundary = |offset: u64| {
            offset <= file.size && (offset == file.size || offset.is_multiple_of(CHECKPOINT_BYTES))
        };
        match frame.message {
            Message::Open { generation, offset } if generation > 0 && boundary(offset) => Ok(()),
            Message::Control {
                generation: _,
                revision: _,
                command: _,
            } => Ok(()),
            Message::Status {
                generation,
                revision,
                offset,
                state,
            } if boundary(offset)
                && (generation > 0
                    || offset == 0
                        && matches!(state, State::Queued | State::Paused | State::Cancelled))
                && (!matches!(
                    state,
                    State::Verifying
                        | State::Publishing
                        | State::Completed
                        | State::PublicationUnknown
                ) || offset == file.size)
                && (generation == 0 || revision > 0) =>
            {
                Ok(())
            }
            _ => Err(Error::InvalidField),
        }
    }
    pub fn encode(&self, frame: Frame) -> Result<[u8; HEADER_BYTES], Error> {
        self.validate(frame)?;
        let (code, generation, revision, offset) = match frame.message {
            Message::Open { generation, offset } => (1, generation, 0, offset),
            Message::Control {
                generation,
                revision,
                command,
            } => (
                match command {
                    Command::Pause => 2,
                    Command::Resume => 3,
                    Command::Cancel => 4,
                },
                generation,
                revision,
                0,
            ),
            Message::Status {
                generation,
                revision,
                offset,
                state,
            } => (16 + state_code(state), generation, revision, offset),
        };
        let mut bytes = [0; HEADER_BYTES];
        bytes[..4].copy_from_slice(&MAGIC);
        bytes[4..36].copy_from_slice(&self.tag);
        bytes[36] = code;
        bytes[37..39].copy_from_slice(&frame.index.to_be_bytes());
        bytes[39..47].copy_from_slice(&generation.to_be_bytes());
        bytes[47..55].copy_from_slice(&revision.to_be_bytes());
        bytes[55..63].copy_from_slice(&offset.to_be_bytes());
        Ok(bytes)
    }
    pub fn decode(&self, bytes: &[u8]) -> Result<Frame, Error> {
        if bytes.len() != HEADER_BYTES || bytes[..4] != MAGIC {
            return Err(Error::InvalidHeader);
        }
        if bytes[4..36] != self.tag {
            return Err(Error::WrongBinding);
        }
        let index = u16::from_be_bytes(bytes[37..39].try_into().map_err(|_| Error::InvalidHeader)?);
        let number = |start: usize| -> Result<u64, Error> {
            Ok(u64::from_be_bytes(
                bytes[start..start + 8]
                    .try_into()
                    .map_err(|_| Error::InvalidHeader)?,
            ))
        };
        let (generation, revision, offset) = (number(39)?, number(47)?, number(55)?);
        let message = match bytes[36] {
            1 if revision == 0 => Message::Open { generation, offset },
            code @ 2..=4 if offset == 0 => Message::Control {
                generation,
                revision,
                command: match code {
                    2 => Command::Pause,
                    3 => Command::Resume,
                    _ => Command::Cancel,
                },
            },
            code @ 16..=26 => Message::Status {
                generation,
                revision,
                offset,
                state: state_from_code(code - 16).ok_or(Error::InvalidField)?,
            },
            _ => return Err(Error::InvalidField),
        };
        let frame = Frame { index, message };
        self.validate(frame)?;
        Ok(frame)
    }
    /// Fixed-size header, no peer-controlled allocation. Caller enforces deadlines.
    pub async fn read<R: AsyncRead + Unpin>(&self, r: &mut R) -> crate::Result<Frame> {
        let mut bytes = [0; HEADER_BYTES];
        r.read_exact(&mut bytes).await?;
        Ok(self.decode(&bytes)?)
    }
    pub async fn write<W: AsyncWrite + Unpin>(&self, w: &mut W, frame: Frame) -> crate::Result<()> {
        w.write_all(&self.encode(frame)?).await?;
        w.flush().await?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub index: u16,
    pub message: Message,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Open {
        generation: u64,
        offset: u64,
    },
    Control {
        generation: u64,
        revision: u64,
        command: Command,
    },
    Status {
        generation: u64,
        revision: u64,
        offset: u64,
        state: State,
    },
}
pub fn state_code(state: State) -> u8 {
    match state {
        State::Queued => 0,
        State::Running => 1,
        State::PauseRequested => 2,
        State::Paused => 3,
        State::CancelRequested => 4,
        State::Verifying => 5,
        State::Publishing => 6,
        State::Completed => 7,
        State::Cancelled => 8,
        State::Failed => 9,
        State::PublicationUnknown => 10,
    }
}
pub fn state_from_code(code: u8) -> Option<State> {
    Some(match code {
        0 => State::Queued,
        1 => State::Running,
        2 => State::PauseRequested,
        3 => State::Paused,
        4 => State::CancelRequested,
        5 => State::Verifying,
        6 => State::Publishing,
        7 => State::Completed,
        8 => State::Cancelled,
        9 => State::Failed,
        10 => State::PublicationUnknown,
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use sendnear_domain::manifest::ManifestEntry;
    pub(crate) fn binding() -> Binding {
        Binding::new(
            TransferId::parse(&"a".repeat(32)).unwrap(),
            TransferId::parse(&"b".repeat(32)).unwrap(),
            [1; 32],
            [2; 32],
            Manifest::new(vec![
                ManifestEntry {
                    name: "folder/a.bin".into(),
                    size: 2 * CHECKPOINT_BYTES + 1,
                    hash: [3; 32],
                },
                ManifestEntry {
                    name: "empty".into(),
                    size: 0,
                    hash: [4; 32],
                },
            ])
            .unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn control_roundtrip_and_peer_roles() {
        let b = binding();
        b.authenticate(Role::Sender, [1; 32], [2; 32]).unwrap();
        b.authenticate(Role::Receiver, [2; 32], [1; 32]).unwrap();
        assert_eq!(
            b.authenticate(Role::Receiver, [1; 32], [2; 32]),
            Err(Error::WrongPeer)
        );
        for command in [Command::Pause, Command::Resume, Command::Cancel] {
            let f = Frame {
                index: 0,
                message: Message::Control {
                    generation: 2,
                    revision: 7,
                    command,
                },
            };
            assert_eq!(b.decode(&b.encode(f).unwrap()).unwrap(), f);
        }
    }
    #[test]
    fn rejects_wrong_manifest_session_and_version() {
        let b = binding();
        let f = Frame {
            index: 0,
            message: Message::Open {
                generation: 1,
                offset: 0,
            },
        };
        let mut bytes = b.encode(f).unwrap();
        let mut files = b.manifest().files().to_vec();
        files[0].hash = [9; 32];
        let altered = Binding::new(
            b.batch.clone(),
            b.session.clone(),
            b.sender,
            b.receiver,
            Manifest::new(files).unwrap(),
        )
        .unwrap();
        assert_eq!(altered.decode(&bytes), Err(Error::WrongBinding));
        let other = Binding::new(
            b.batch.clone(),
            TransferId::parse(&"c".repeat(32)).unwrap(),
            b.sender,
            b.receiver,
            b.manifest.clone(),
        )
        .unwrap();
        assert_eq!(other.decode(&bytes), Err(Error::WrongBinding));
        bytes[3] = b'1';
        assert_eq!(b.decode(&bytes), Err(Error::InvalidHeader));
    }
    #[test]
    fn rejects_invalid_frames() {
        let b = binding();
        let open = Frame {
            index: 0,
            message: Message::Open {
                generation: 1,
                offset: 0,
            },
        };
        let bytes = b.encode(open).unwrap();
        for length in 0..HEADER_BYTES {
            assert!(b.decode(&bytes[..length]).is_err())
        }
        for f in [
            Frame { index: 128, ..open },
            Frame {
                index: 0,
                message: Message::Open {
                    generation: 0,
                    offset: 0,
                },
            },
            Frame {
                index: 0,
                message: Message::Open {
                    generation: 1,
                    offset: 1,
                },
            },
            Frame {
                index: 0,
                message: Message::Open {
                    generation: 1,
                    offset: u64::MAX,
                },
            },
            Frame {
                index: 0,
                message: Message::Status {
                    generation: 1,
                    revision: 1,
                    offset: 0,
                    state: State::Completed,
                },
            },
        ] {
            assert!(b.encode(f).is_err())
        }
        let mut bad = bytes;
        bad[36] = 255;
        assert!(b.decode(&bad).is_err());
        bad = bytes;
        bad[54] = 1;
        assert!(b.decode(&bad).is_err());
        let control = Frame {
            index: 0,
            message: Message::Control {
                generation: 0,
                revision: 0,
                command: Command::Pause,
            },
        };
        bad = b.encode(control).unwrap();
        bad[62] = 1;
        assert!(b.decode(&bad).is_err());
    }
    #[tokio::test]
    async fn bounded_stream_and_truncation() {
        let b = binding();
        let f = Frame {
            index: 1,
            message: Message::Status {
                generation: 1,
                revision: 4,
                offset: 0,
                state: State::Completed,
            },
        };
        let (mut a, mut c) = tokio::io::duplex(16);
        let (sent, received) = tokio::join!(b.write(&mut a, f), b.read(&mut c));
        sent.unwrap();
        assert_eq!(received.unwrap(), f);
        let bytes = b.encode(f).unwrap();
        assert!(b.read(&mut &bytes[..20]).await.is_err());
    }
}
