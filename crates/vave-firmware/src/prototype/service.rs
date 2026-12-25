//! The service interrupt, which only scans the panel here.

use fm1::{
    panel::Play,
    time::{Alarm, Timer2, Timers},
};

use crate::{
    scanner::Scanner,
    vector::{self, HandlerCell},
};

// Half the recommended rate, because the emulator has to emulate each scan.
const PERIOD: u32 = Timers::CRYSTAL_HZ / 5000;

struct Service {
    alarm: Alarm,
    scanner: Scanner,
}

static SERVICE: HandlerCell<Service> = HandlerCell::new();

/// Starts the scans.
#[expect(unsafe_code, reason = "the handler is reached through a static")]
pub(crate) fn start(timer: Timer2, panel: Play) {
    let mut alarm = timer.into_alarm();
    alarm.arm_after(PERIOD);
    let scanner = Scanner::new(panel);
    // SAFETY: There is one timer, so this runs once, and the interrupt is still off.
    unsafe { SERVICE.fill(Service { alarm, scanner }) };
    vector::enable_service();
}

impl Service {
    fn run(&mut self) {
        // Arming the alarm again also acknowledges the interrupt.
        self.alarm.arm_after(PERIOD);
        self.scanner.scan();
    }
}

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
pub(crate) extern "C" fn handle() {
    // SAFETY: This is the handler, and `run` does not use the cell.
    unsafe { SERVICE.with(Service::run) };
}
