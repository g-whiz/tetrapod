use core::sync::atomic::{AtomicU32, Ordering};

use crate::routine::FEED_AGE;

/// The oldest report of a path with which an operation may begin, 250 ms.
const REPORT_AGE: u32 = 250 * 24_000;

/// When each path of the firmware last showed that it runs.
///
/// The times are counts of the 24 MHz crystal. The counter comes round after 179 s, so an age
/// is right only for that long. The watchdog resets the cores long before.
#[derive(Debug, Default)]
pub struct Reports {
    main_loop: AtomicU32,
    audio: AtomicU32,
    usb: AtomicU32,
    pub(crate) watchdog: AtomicU32,
}

/// A path that reports, or the watchdog.
#[expect(
    clippy::exhaustive_enums,
    reason = "a write waits for each of them, so a new one changes every caller"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reporter {
    /// The main loop goes round.
    MainLoop,
    /// The audio path has filled a block.
    Audio,
    /// USB was polled.
    Usb,
    /// The watchdog was fed.
    Watchdog,
}

impl Reports {
    /// Creates reports of paths that have never run.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            main_loop: AtomicU32::new(0),
            audio: AtomicU32::new(0),
            usb: AtomicU32::new(0),
            watchdog: AtomicU32::new(0),
        }
    }

    /// Notes that a path runs at the time `now`.
    pub fn note(&self, reporter: Reporter, now: u32) {
        let time = match reporter {
            Reporter::MainLoop => &self.main_loop,
            Reporter::Audio => &self.audio,
            Reporter::Usb => &self.usb,
            Reporter::Watchdog => &self.watchdog,
        };
        // Zero stands for a path that has never run. A time after the report would look like one
        // that is very old.
        let now = if now == 0 { u32::MAX } else { now };
        time.store(now, Ordering::Relaxed);
    }

    /// Returns whether every path runs at the time `now`, and the ones that an operation holds
    /// up have reported since the last one ended.
    pub(crate) fn are_fresh(&self, now: u32, last_end: Option<u32>) -> bool {
        let is_fresh = |time: &AtomicU32, limit: u32, last_end: Option<u32>| {
            let time = time.load(Ordering::Relaxed);
            let age = now.wrapping_sub(time);
            let is_new = last_end.is_none_or(|end| age <= now.wrapping_sub(end));
            time != 0 && age <= limit && is_new
        };
        is_fresh(&self.main_loop, REPORT_AGE, None)
            && is_fresh(&self.audio, REPORT_AGE, last_end)
            && is_fresh(&self.usb, REPORT_AGE, last_end)
            && is_fresh(&self.watchdog, FEED_AGE, last_end)
    }
}
