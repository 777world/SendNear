//! Process-local progress for the single active application transfer.
//! A coherent snapshot is available without acquiring the engine request lock.
use std::sync::{Mutex,atomic::{AtomicU8,Ordering}};
use super::Result;
// 0 idle, 1 running, 2 cancellation requested. Separate from progress snapshots.
static TRANSFER:AtomicU8=AtomicU8::new(0);
pub(super) struct CancelGuard;
impl CancelGuard {
    pub(super) fn acquire()->Result<Self>{
        TRANSFER.compare_exchange(0,1,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"Another transfer is active")?;
        Ok(Self)
    }
}
impl Drop for CancelGuard{fn drop(&mut self){TRANSFER.store(0,Ordering::Release);}}
pub(super) fn cancel()->bool{TRANSFER.compare_exchange(1,2,Ordering::AcqRel,Ordering::Acquire).is_ok()}
#[cfg(target_os="android")]
pub(super) fn seal()->Result<()>{
    TRANSFER.compare_exchange(1,4,Ordering::AcqRel,Ordering::Acquire).map(|_|()).map_err(|_|"Transfer cancelled before publication".into())
}
pub(super) fn reject()->bool{TRANSFER.compare_exchange(1,3,Ordering::AcqRel,Ordering::Acquire).is_ok()}
pub(super) async fn cancelled()->&'static str{loop{match TRANSFER.load(Ordering::Acquire){2=>return "Transfer cancelled",3=>return "Receiver declined transfer",_=>tokio::time::sleep(std::time::Duration::from_millis(40)).await}}}

#[derive(Clone, Copy, Default)]
struct State {
    phase: u64,
    done: u64,
    total: u64,
    verification_done: u64,
    verification_total: u64,
}
static STATE: Mutex<State> = Mutex::new(State {
    phase: 0,
    done: 0,
    total: 0,
    verification_done: 0,
    verification_total: 0,
});
pub(super) struct Guard;
pub(super) fn start(total: u64) -> Guard {
    if let Ok(mut s) = STATE.lock() {
        *s = State {
            phase: 1,
            done: 0,
            total,
            verification_done: 0,
            verification_total: 0,
        };
    }
    Guard
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut s) = STATE.lock() {
            *s = State::default();
        }
    }
}
pub(super) fn phase(phase: u64) {
    if let Ok(mut s) = STATE.lock()
        && s.phase != 0
    {
        s.phase = phase;
    }
}
pub(super) fn advance(bytes: u64) {
    if let Ok(mut s) = STATE.lock()
        && s.phase != 0
    {
        s.done = s.done.saturating_add(bytes).min(s.total);
        s.phase = 3;
    }
}
/// Phase 5 reuses the existing snapshot ABI for real per-file readback bytes.
/// Keep batch payload counters intact for the next file's transfer.
pub(super) fn verify_start(total: u64) {
    if let Ok(mut s) = STATE.lock() && s.phase != 0 {
        s.phase = 5;
        s.verification_done = 0;
        s.verification_total = total;
    }
}
pub(super) fn verify_advance(bytes: u64) {
    if let Ok(mut s) = STATE.lock() && s.phase == 5 {
        s.verification_done = s.verification_done.saturating_add(bytes).min(s.verification_total);
    }
}
pub(super) fn snapshot() -> [u64; 3] {
    STATE
        .lock()
        .map(|s| if s.phase == 5 { [5, s.verification_done, s.verification_total] } else { [s.phase, s.done, s.total] })
        .unwrap_or([0; 3])
}
