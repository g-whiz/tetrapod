use core::sync::atomic::{AtomicU32, Ordering};

use crate::routine::{FEED_AGE, TICKS_PER_MS};

/// The oldest report of a path with which an operation may begin, 250 ms.
const REPORT_AGE: u32 = 250 * TICKS_PER_MS;
/// The time without masked interrupts after which the recovery core has fed the watchdog. It
/// feeds every 250 ms, as long as every path makes progress, or a little later when the bridge
/// to the watchdog is in use.
const FEED_LAG: u32 = 300 * TICKS_PER_MS;
/// The pause while the last feed is young enough, in which the audio path and USB report.
const SHORT_PAUSE: u32 = 20 * TICKS_PER_MS;
/// The oldest feed with which a short pause suffices. The driver may still wait for a report for
/// 100 ms after it, and an operation masks the interrupts from then on.
const SHORT_PAUSE_FEED_AGE: u32 = FEED_AGE - 200 * TICKS_PER_MS;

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
    /// A pause, in ticks, in which the recovery core feeds the watchdog for sure, and
    /// [`note_feed`](Self::note_feed) learns of it.
    pub const LONG_PAUSE: u32 = 350 * TICKS_PER_MS;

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

    /// Notes that the recovery core has just run, which does not tell whether it has fed the
    /// watchdog. `last_dark` is the time at which interrupts were last masked for an operation.
    ///
    /// After an operation, only a run that comes late enough counts. The noted time is then
    /// never later than the last feed as long as every path reports, and the driver writes only
    /// then.
    pub fn note_feed(&self, now: u32, last_dark: u32) {
        if now.wrapping_sub(last_dark) >= FEED_LAG {
            self.note(Reporter::Watchdog, now.wrapping_sub(FEED_LAG));
        }
    }

    /// Returns whether the driver can go on after the last operation, which ended at `last_end`:
    /// every path has reported since then, and the pause is long enough. A short one suffices as
    /// long as the last feed of the watchdog is young. `ticks` reads the clock.
    #[must_use]
    pub fn has_rested(&self, ticks: impl Fn() -> u32, last_end: u32) -> bool {
        let pause = ticks().wrapping_sub(last_end);
        let is_fed = || {
            let fed = self.watchdog.load(Ordering::Relaxed);
            fed != 0 && ticks().wrapping_sub(fed) <= SHORT_PAUSE_FEED_AGE
        };
        (pause >= Self::LONG_PAUSE || pause >= SHORT_PAUSE && is_fed())
            && self.are_fresh(ticks, Some(last_end))
    }

    /// Returns whether every path runs, and the audio path and USB have reported since the last
    /// operation ended, which held them up. For the watchdog, only the age of its feed counts,
    /// so several short operations can follow one feed.
    ///
    /// `ticks` reads the clock. This happens after the reports are read, because one that an
    /// interrupt makes in between would otherwise lie after the present time and look very old.
    pub(crate) fn are_fresh(&self, ticks: impl FnOnce() -> u32, last_end: Option<u32>) -> bool {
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
