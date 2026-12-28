//! The times of the parts of the service interrupt.

use core::sync::atomic::{AtomicU32, Ordering};

use fm1::time::cycles;

/// The parts of the interrupt whose times it notes: the scan of the panel, the USB
/// device, the recovery core, and the interrupt that only blanks the lights.
pub(crate) const PARTS: usize = 4;

/// The times of one part since the start. Only the interrupt writes them.
struct PartTimes {
    ticks: AtomicU32,
    count: AtomicU32,
    largest: AtomicU32,
}

static TIMES: [PartTimes; PARTS] = [const {
    PartTimes {
        ticks: AtomicU32::new(0),
        count: AtomicU32::new(0),
        largest: AtomicU32::new(0),
    }
}; PARTS];

impl PartTimes {
    /// Notes the time since `start` and returns the present one.
    fn add(&self, start: u32) -> u32 {
        let now = cycles();
        let ticks = now.wrapping_sub(start);
        // After some minutes the sum is full, and the mean time stays as it is.
        if let Some(sum) = self.ticks.load(Ordering::Relaxed).checked_add(ticks) {
            self.ticks.store(sum, Ordering::Relaxed);
            let count = self.count.load(Ordering::Relaxed);
            self.count.store(count + 1, Ordering::Relaxed);
        }
        let largest = self.largest.load(Ordering::Relaxed).max(ticks);
        self.largest.store(largest, Ordering::Relaxed);
        now
    }
}

/// Notes the time of a part since `start`, and returns the present one.
pub(crate) fn note(part: usize, start: u32) -> u32 {
    TIMES.get(part).map_or(start, |times| times.add(start))
}

/// Returns the mean time of a part in sixteenths of a tick, and its largest one in ticks.
pub(crate) fn times(part: usize) -> [u32; 2] {
    let Some(times) = TIMES.get(part) else {
        return [0; 2];
    };
    let (ticks, count) = (
        times.ticks.load(Ordering::Relaxed),
        times.count.load(Ordering::Relaxed).max(1),
    );
    let mean = ticks / count * 16 + ticks % count * 16 / count;
    [mean, times.largest.load(Ordering::Relaxed)]
}
