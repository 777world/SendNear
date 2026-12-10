//! Transfer progress value model. No global state or runtime dependencies.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u64)]
pub enum Phase {
    #[default]
    Idle = 0,
    AwaitingConsent = 1,
    Preparing = 2,
    Transferring = 3,
    Finalizing = 4,
    Verifying = 5,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    phase: Phase,
    done: u64,
    total: u64,
    verification_done: u64,
    verification_total: u64,
}

impl Progress {
    pub const fn idle() -> Self {
        Self {
            phase: Phase::Idle,
            done: 0,
            total: 0,
            verification_done: 0,
            verification_total: 0,
        }
    }

    pub fn start(total: u64) -> Self {
        Self {
            phase: Phase::AwaitingConsent,
            total,
            ..Self::idle()
        }
    }

    pub fn phase(&mut self, phase: Phase) {
        if self.phase != Phase::Idle {
            self.phase = phase;
        }
    }

    pub fn advance(&mut self, bytes: u64) {
        if self.phase != Phase::Idle {
            self.done = self.done.saturating_add(bytes).min(self.total);
            self.phase = Phase::Transferring;
        }
    }

    pub fn verify_start(&mut self, total: u64) {
        if self.phase != Phase::Idle {
            self.phase = Phase::Verifying;
            self.verification_done = 0;
            self.verification_total = total;
        }
    }

    pub fn verify_advance(&mut self, bytes: u64) {
        if self.phase == Phase::Verifying {
            self.verification_done = self
                .verification_done
                .saturating_add(bytes)
                .min(self.verification_total);
        }
    }

    /// ABI v1: [phase, bytes completed, bytes expected].
    pub fn snapshot(self) -> [u64; 3] {
        if self.phase == Phase::Verifying {
            [
                self.phase as u64,
                self.verification_done,
                self.verification_total,
            ]
        } else {
            [self.phase as u64, self.done, self.total]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_phase_codes_and_per_file_verification() {
        let mut p = Progress::start(100);
        assert_eq!(p.snapshot(), [1, 0, 100]);
        p.phase(Phase::Preparing);
        assert_eq!(p.snapshot(), [2, 0, 100]);
        p.advance(40);
        assert_eq!(p.snapshot(), [3, 40, 100]);
        p.verify_start(40);
        p.verify_advance(u64::MAX);
        assert_eq!(p.snapshot(), [5, 40, 40]);
        p.phase(Phase::Finalizing);
        assert_eq!(p.snapshot(), [4, 40, 100]);
        p.advance(u64::MAX);
        assert_eq!(p.snapshot(), [3, 100, 100]);
    }

    #[test]
    fn inactive_progress_ignores_events() {
        let mut p = Progress::idle();
        p.phase(Phase::Preparing);
        p.advance(1);
        p.verify_start(100);
        p.verify_advance(100);
        assert_eq!(p.snapshot(), [0, 0, 0]);
    }

    #[test]
    fn independent_progress_and_empty_files() {
        let mut first = Progress::start(0);
        let mut second = Progress::start(10);
        first.verify_start(0);
        first.verify_advance(99);
        second.advance(4);
        assert_eq!(first.snapshot(), [5, 0, 0]);
        assert_eq!(second.snapshot(), [3, 4, 10]);
        second.verify_advance(100);
        assert_eq!(second.snapshot(), [3, 4, 10]);
    }
}
