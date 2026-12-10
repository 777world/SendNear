//! Durable attempt states. Interrupted does not imply that publication failed.
/// A locally generated attempt identifier, never a peer-provided authorization token.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TransferId(String);

impl TransferId {
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() == 32
            && raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Some(Self(raw.to_owned()))
        } else {
            None
        }
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Send,
    Receive,
}

impl Direction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::Receive => "receive",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferState {
    Running,
    Completed,
    Failed,
    Cancelled,
    Paused,
    Interrupted,
}

impl TransferState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Paused => "paused",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        self == Self::Running && next != Self::Running
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_states_cannot_be_reopened() {
        for state in [
            TransferState::Completed,
            TransferState::Failed,
            TransferState::Cancelled,
            TransferState::Paused,
            TransferState::Interrupted,
        ] {
            assert!(TransferState::Running.can_transition_to(state));
            assert!(!state.can_transition_to(TransferState::Running));
            assert!(!state.can_transition_to(state));
        }
        assert!(!TransferState::Running.can_transition_to(TransferState::Running));
    }
}
