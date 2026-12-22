//! TIMER4 as a free-running counter of the 24 MHz crystal.

use crate::registers::{TIMER4_CONTROL, TIMER4_COUNT, TIMER4_PERIOD};

const CLEAR_PENDING: u32 = 1 << 14;
const COUNT_CRYSTAL: u32 = (2 << 2) | 1;
const TICKS_PER_US: u32 = 24;
// A poll takes more than one cycle, and the CPU runs at 360 MHz at most, so the
// limit never cuts a wait short.
const POLLS_PER_US: u32 = 360;

pub(crate) fn start() {
    TIMER4_CONTROL.write(0);
    TIMER4_PERIOD.write(u32::MAX);
    TIMER4_COUNT.write(0);
    TIMER4_CONTROL.write(CLEAR_PENDING | COUNT_CRYSTAL);
}

pub(crate) fn now() -> u32 {
    TIMER4_COUNT.read()
}

/// Waits for `us` microseconds of the crystal, or somewhat longer when the
/// counter does not run.
pub(crate) fn wait_us(us: u32) {
    let start = now();
    for _ in 0..us * POLLS_PER_US {
        if now().wrapping_sub(start) >= us * TICKS_PER_US {
            break;
        }
    }
}
