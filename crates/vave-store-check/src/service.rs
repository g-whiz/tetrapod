//! The interrupt that stands for the paths of the firmware that report.

use core::cell::UnsafeCell;

use fm1::{
    audio::{BLOCK_FRAMES, Block, Refill, Stream},
    time::{Alarm, Timer2, Timers, cycles},
};
use vave_hal::Reporter;
use vave_store_check::{AUDIO_STOPS, FEED_STOPS, SOUNDS, USB_STOPS};

use crate::{REPORTS, mailbox, vector};

const PERIOD: u32 = Timers::CRYSTAL_HZ / 1000;
static SILENCE: Block = [[0; 2]; BLOCK_FRAMES];
static SOUND: Block = [[1; 2]; BLOCK_FRAMES];

struct Service {
    alarm: Alarm,
    stream: Stream,
}

struct Shared(UnsafeCell<Option<Service>>);

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
// SAFETY: `start` fills the cell before it enables the interrupt, and from then on only the
// handler uses it. Both run on CPU0, and the handler does not interrupt itself.
unsafe impl Sync for Shared {}

static SERVICE: Shared = Shared(UnsafeCell::new(None));

/// Starts the interrupt.
#[expect(unsafe_code, reason = "the handler is reached through a static")]
pub(crate) fn start(timer: Timer2, stream: Stream) {
    let mut alarm = timer.into_alarm();
    alarm.arm_after(PERIOD);
    // SAFETY: There is one timer, so this runs once, and the interrupt is still off, so nothing
    // else uses the cell.
    unsafe { *SERVICE.0.get() = Some(Service { alarm, stream }) };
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
    // SAFETY: `start` filled the cell before it enabled the interrupt, only this handler uses it
    // now, and a handler does not interrupt itself.
    if let Some(service) = unsafe { &mut *SERVICE.0.get() } {
        service.run();
    }
}
