//! Native engine configuration. Protocol limits remain fixed in the domain.
use std::{env, time::Duration};

pub(crate) const MAX_REQUEST_BYTES: usize = 1_048_576;
pub(crate) const MAX_ROOT_BYTES: usize = 4_096;
pub(crate) const DEFAULT_CONTROL_PORT: u16 = 45_843;

#[derive(Clone, Copy)]
pub(crate) struct EngineConfig {
    pub(crate) workers: usize,
    pub(crate) legacy_timeout: Duration,
    pub(crate) stream_kib_per_second: usize,
}

impl EngineConfig {
    pub(crate) fn load() -> crate::Result<Self> {
        Ok(Self {
            workers: bounded("SENDNEAR_WORKER_THREADS", 2, 1, 8)?,
            stream_kib_per_second: {
                let rate = bounded("SENDNEAR_STREAM_KIB_PER_SECOND", 0, 0, 1048576)?;
                if rate != 0 && rate < 64 {
                    return Err("Invalid configuration: SENDNEAR_STREAM_KIB_PER_SECOND".into());
                }
                rate
            },
            legacy_timeout: Duration::from_secs(bounded(
                "SENDNEAR_LEGACY_TIMEOUT_SECONDS",
                180,
                30,
                3600,
            )? as u64),
        })
    }
}

fn bounded(key: &str, default: usize, min: usize, max: usize) -> crate::Result<usize> {
    match env::var(key) {
        Ok(raw) => parse_bounded(&raw, min, max)
            .ok_or_else(|| format!("Invalid configuration: {key}").into()),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(_) => Err(format!("Invalid configuration: {key}").into()),
    }
}
fn parse_bounded(raw: &str, min: usize, max: usize) -> Option<usize> {
    raw.parse::<usize>()
        .ok()
        .filter(|n| (min..=max).contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_configuration() {
        for value in ["", "-1", "0", "9", "abc", "9999999999999999999999"] {
            assert!(parse_bounded(value, 1, 8).is_none());
        }
        assert_eq!(parse_bounded("1", 1, 8), Some(1));
        assert_eq!(parse_bounded("8", 1, 8), Some(8));
    }
}
