use core::sync::atomic::{AtomicU32, Ordering};

use crate::routine::{FEED_AGE, TICKS_PER_MS};

/// The oldest report of a path with which an operation may begin, 250 ms.
const REPORT_AGE: u32 = 250 * TICKS_PER_MS;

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
    /// The oldest feed of the watchdog, in ticks, with which an operation may begin.
    pub const LONGEST_FEED_AGE: u32 = FEED_AGE;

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

    /// Returns how many ticks ago the watchdog was fed, or `None` if it never was. No later
    /// note than `now` may exist.
    #[must_use]
    pub fn feed_age(&self, now: u32) -> Option<u32> {
        let fed = self.watchdog.load(Ordering::Relaxed);
        (fed != 0).then(|| now.wrapping_sub(fed))
    }

    /// Returns whether every path runs, and the audio path and USB have reported since the last
    /// operation ended, which held them up. For the watchdog, only the age of its feed counts,
    /// so several short operations can follow one feed.
    ///
    /// `ticks` reads the clock. This happens after the reports are read, because one that an
    /// interrupt makes in between would otherwise lie after the present time and look very old.
    #[must_use]
    pub fn are_fresh(&self, ticks: impl FnOnce() -> u32, last_end: Option<u32>) -> bool {
        let read = |time: &AtomicU32| time.load(Ordering::Acquire);
        let (main_loop, audio) = (read(&self.main_loop), read(&self.audio));
        let (usb, watchdog) = (read(&self.usb), read(&self.watchdog));
        let now = ticks();
        let is_fresh = |time: u32, limit: u32, last_end: Option<u32>| {
            let age = now.wrapping_sub(time);
            let is_new = last_end.is_none_or(|end| age <= now.wrapping_sub(end));
            time != 0 && age <= limit && is_new
        };
        is_fresh(main_loop, REPORT_AGE, None)
            && is_fresh(audio, REPORT_AGE, last_end)
            && is_fresh(usb, REPORT_AGE, last_end)
            && is_fresh(watchdog, FEED_AGE, None)
    }
}
