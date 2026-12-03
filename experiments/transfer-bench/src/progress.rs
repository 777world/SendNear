//! Process-local progress for the single active application transfer.
//! A coherent snapshot is available without acquiring the engine request lock.
use std::sync::Mutex;
#[derive(Clone, Copy, Default)]
struct State {
    phase: u64,
    done: u64,
    total: u64,
}
static STATE: Mutex<State> = Mutex::new(State {
    phase: 0,
    done: 0,
    total: 0,
});
pub(super) struct Guard;
pub(super) fn start(total: u64) -> Guard {
    if let Ok(mut s) = STATE.lock() {
        *s = State {
            phase: 1,
            done: 0,
            total,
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
pub(super) fn snapshot() -> [u64; 3] {
    STATE
        .lock()
        .map(|s| [s.phase, s.done, s.total])
        .unwrap_or([0; 3])
}
