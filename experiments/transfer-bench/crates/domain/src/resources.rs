//! Pure bounded streaming resource policy. No OS or transport dependencies.
const KIB: usize = 1024;
pub const MAX_BLOCK: usize = 1024 * KIB;
const MIN_BLOCK: usize = 64 * KIB;
#[derive(Debug, Clone, Copy)]
pub struct StreamPolicy {
    ceiling: usize,
    current: usize,
    slow: u8,
    fast: u8,
    adaptive: bool,
}
impl StreamPolicy {
    pub fn new(size: u64, parallel: bool) -> Self {
        let size_ceiling = match size {
            0..=262144 => size.max(1) as usize,
            262145..=16777215 => 256 * KIB,
            16777216..=268435455 => 512 * KIB,
            _ => MAX_BLOCK,
        };
        let ceiling = size_ceiling.min(if parallel { MAX_BLOCK / 2 } else { MAX_BLOCK });
        Self {
            ceiling,
            current: ceiling,
            slow: 0,
            fast: 0,
            adaptive: true,
        }
    }
    /// Fixed-size policy for matched private benchmarks.
    pub fn fixed(capacity: usize) -> Self {
        let ceiling = capacity.clamp(1, MAX_BLOCK);
        Self {
            ceiling,
            current: ceiling,
            slow: 0,
            fast: 0,
            adaptive: false,
        }
    }
    pub fn ceiling(&self) -> usize {
        self.ceiling
    }
    pub fn block(&self) -> usize {
        self.current
    }
    /// Hysteresis on complete pipeline iterations; ignore partial tail samples.
    pub fn observe(&mut self, bytes: usize, elapsed: std::time::Duration) {
        if !self.adaptive || bytes != self.current {
            return;
        }
        if elapsed >= std::time::Duration::from_millis(24) {
            self.slow = self.slow.saturating_add(1);
            self.fast = 0;
            if self.slow >= 3 {
                self.current = (self.current / 2).max(MIN_BLOCK.min(self.ceiling));
                self.slow = 0;
            }
        } else if elapsed <= std::time::Duration::from_millis(4) {
            self.fast = self.fast.saturating_add(1);
            self.slow = 0;
            if self.fast >= 8 {
                self.current = self.current.saturating_mul(2).min(self.ceiling);
                self.fast = 0;
            }
        } else {
            self.slow = 0;
            self.fast = 0;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn ceilings_and_small_files() {
        assert_eq!(StreamPolicy::new(0, false).ceiling(), 1);
        assert_eq!(StreamPolicy::new(17, true).ceiling(), 17);
        assert_eq!(StreamPolicy::new(u64::MAX, false).ceiling(), MAX_BLOCK);
        assert_eq!(StreamPolicy::new(u64::MAX, true).ceiling(), MAX_BLOCK / 2);
        assert_eq!(
            2 * 2 * StreamPolicy::new(u64::MAX, true).ceiling(),
            2 * MAX_BLOCK
        );
    }
    #[test]
    fn sustained_pressure_and_recovery_are_bounded() {
        let mut p = StreamPolicy::new(u64::MAX, false);
        for _ in 0..12 {
            p.observe(p.block(), Duration::from_millis(30));
        }
        assert_eq!(p.block(), MIN_BLOCK);
        for _ in 0..32 {
            p.observe(p.block(), Duration::from_millis(1));
        }
        assert_eq!(p.block(), MAX_BLOCK);
        for _ in 0..30 {
            p.observe(1, Duration::from_secs(1));
        }
        assert_eq!(p.block(), MAX_BLOCK);
        let mut p = StreamPolicy::fixed(123);
        for _ in 0..20 {
            p.observe(123, Duration::from_secs(1));
        }
        assert_eq!(p.block(), 123);
    }
}
