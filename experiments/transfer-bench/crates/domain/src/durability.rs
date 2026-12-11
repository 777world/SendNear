//! Receiver-local completion policy. It is never negotiated by the sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReceiveDurability {
    FastTransfer,
    #[default]
    SecureStorage,
}

impl ReceiveDurability {
    /// Missing, malformed or unsupported settings retain strict completion.
    pub fn from_local_choice(choice: Option<&str>) -> Self {
        match choice {
            Some("fast_transfer") => Self::FastTransfer,
            _ => Self::SecureStorage,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::FastTransfer => "fast_transfer",
            Self::SecureStorage => "secure_storage",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_local_fast_choice_changes_default() {
        assert_eq!(ReceiveDurability::default(), ReceiveDurability::SecureStorage);
        for value in [None, Some(""), Some("secure_storage"), Some("fast"), Some("FAST_TRANSFER")] {
            assert_eq!(ReceiveDurability::from_local_choice(value), ReceiveDurability::SecureStorage);
        }
        assert_eq!(ReceiveDurability::from_local_choice(Some("fast_transfer")), ReceiveDurability::FastTransfer);
    }
}
