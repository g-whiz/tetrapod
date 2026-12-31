//! The interrupt that stands for the paths of the firmware that report.

use fm1::{
    audio::{BLOCK_FRAMES, Block, Refill, Stream},
    time::{Alarm, Timer2, Timers, cycles},
};
use vave_hal::Reporter;
use vave_store_check::{AUDIO_STOPS, FEED_STOPS, SOUNDS, USB_STOPS};

use crate::{
    REPORTS, mailbox,
    vector::{self, HandlerCell},
};

const PERIOD: u32 = Timers::CRYSTAL_HZ / 1000;
static SILENCE: Block = [[0; 2]; BLOCK_FRAMES];
static SOUND: Block = [[1; 2]; BLOCK_FRAMES];

struct Service {
    alarm: Alarm,
    stream: Stream,
}

static SERVICE: HandlerCell<Service> = HandlerCell::new();

/// Starts the interrupt.
#[expect(unsafe_code, reason = "the handler is reached through a static")]
pub(crate) fn start(timer: Timer2, stream: Stream) {
    let mut alarm = timer.into_alarm();
    alarm.arm_after(PERIOD);
    // SAFETY: There is one timer, so this runs once, and the interrupt is still off.
    unsafe { SERVICE.fill(Service { alarm, stream }) };
    vector::enable_service();
}

impl Service {
    fn run(&mut self) {
        self.alarm.arm_after(PERIOD);
        let block = if mailbox::has_flag(SOUNDS) {
            &SOUND
        } else {
            &SILENCE
        };
        let has_written = self.stream.try_write(block) != Refill::WouldBlock;
        let now = cycles();
        for (reporter, runs) in [
            (
                Reporter::Audio,
                has_written && !mailbox::has_flag(AUDIO_STOPS),
            ),
            (Reporter::Usb, !mailbox::has_flag(USB_STOPS)),
            (Reporter::Watchdog, !mailbox::has_flag(FEED_STOPS)),
        ] {
            if runs {
                REPORTS.note(reporter, now);
            }
        }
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
