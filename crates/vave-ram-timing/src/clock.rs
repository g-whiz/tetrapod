//! The cycle counter of CPU0, and TIMER4 as a second clock that does not depend on
//! the frequency of the processor.

use vave_ram_timing::Header;

use crate::registers::{
    COUNTER_CONTROL, CYCLE_COUNT, TIMER4_CONTROL, TIMER4_COUNT, TIMER4_PERIOD, synchronize,
};

const COUNTER_ENABLE: u32 = 0b111;
const TIMER_MODE: u32 = 0b11;
const CLEAR_PENDING: u32 = 1 << 14;
/// Counts a quarter of the 24 MHz crystal, a setting that has run on an FM-1.
const COUNT_CRYSTAL: u32 = (1 << 4) | (2 << 2) | 1;

/// The running clocks. [`stop`](Self::stop) puts every register back.
pub(crate) struct Clock {
    counter_control: u32,
    timer: Timer,
}

struct Timer {
    control: u32,
    count: u32,
    period: u32,
}

impl Timer {
    /// Whether nothing used the timer. The program leaves a running one alone.
    const fn is_free(&self) -> bool {
        self.control & TIMER_MODE == 0
    }
}

impl Clock {
    pub(crate) fn start() -> Self {
        let timer = Timer {
            control: TIMER4_CONTROL.read(),
            count: TIMER4_COUNT.read(),
            period: TIMER4_PERIOD.read(),
        };
        if timer.is_free() {
            TIMER4_CONTROL.write(0);
            TIMER4_PERIOD.write(u32::MAX);
            TIMER4_COUNT.write(0);
            TIMER4_CONTROL.write(CLEAR_PENDING | COUNT_CRYSTAL);
        }
        let counter_control = COUNTER_CONTROL.read();
        COUNTER_CONTROL.write(counter_control | COUNTER_ENABLE);
        synchronize();
        Self {
            counter_control,
            timer,
        }
    }

    pub(crate) fn stop(self) {
        COUNTER_CONTROL.write(self.counter_control);
        if self.timer.is_free() {
            TIMER4_CONTROL.write(0);
            TIMER4_PERIOD.write(self.timer.period);
            TIMER4_COUNT.write(self.timer.count);
            TIMER4_CONTROL.write(self.timer.control);
        }
        synchronize();
    }

    pub(crate) const fn header(&self) -> Header {
        Header {
            timer_control: self.timer.control,
            counter_control: self.counter_control,
        }
    }

    pub(crate) const fn is_timer_free(&self) -> bool {
        self.timer.is_free()
    }
}

pub(crate) fn cycles() -> u32 {
    CYCLE_COUNT.read()
}

pub(crate) fn ticks() -> u32 {
    TIMER4_COUNT.read()
}
