//! What reaches the display, and when.

use fm1_soc::Soc;

const WIDTH: usize = 240;
/// The rows of a strip, which the image draws at once.
const ROWS: usize = 8;
/// The strips in which each move of the water changes something while the song is loud.
const WATER: u32 = 0b11 << 28;
/// More strips than the overview changes in 300 ms while the song plays.
const MOST_STRIPS: u32 = 20;
/// Regions of the water that are further apart belong to two moves.
const REST_MILLIS: u64 = 8;
/// A display that rests for longer has a complete picture.
const PICTURE_REST_MILLIS: u64 = 20;

/// The time of a region in milliseconds, and a bit for each strip that it has changed.
type Change = (u64, u32);

/// Notes each region that changes the display.
pub(crate) struct DisplayWatch {
    windows: u64,
    shown: Vec<u16>,
    changes: Vec<Change>,
}

/// The time between the starts of two moves of the water that follow each other, or between one
/// and an edge of the measurement.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gap {
    pub(crate) millis: u64,
    /// The first strip and the number of strips above the water that were drawn meanwhile.
    pub(crate) others: (u32, u32),
}

impl DisplayWatch {
    pub(crate) fn new(soc: &Soc) -> Self {
        Self {
            windows: soc.lcd.frames,
            shown: soc.lcd.fb.clone(),
            changes: Vec::new(),
        }
    }

    pub(crate) fn note(&mut self, soc: &Soc) {
        if soc.lcd.frames == self.windows {
            return;
        }
        self.windows = soc.lcd.frames;
        let strips = soc.lcd.fb.chunks(WIDTH * ROWS);
        let old = self.shown.chunks_mut(WIDTH * ROWS);
        let mut changed = 0;
        for (number, (new, old)) in strips.zip(old).enumerate() {
            if new != old {
                old.copy_from_slice(new);
                changed |= 1 << number;
            }
        }
        if changed != 0 {
            self.changes.push((soc.periph.ms(), changed));
        }
    }

    pub(crate) fn forget(&mut self) {
        self.changes.clear();
    }

    /// Returns the gaps between the moves of the water from `start` to `end`, with those before
    /// the first move and after the last one.
    pub(crate) fn gaps(&self, mut start: u64, end: u64) -> Vec<Gap> {
        let mut gaps = Vec::new();
        let mut last = None;
        let mut others = 0;
        for (time, strips) in &self.changes {
            if strips & WATER == 0 {
                others |= strips;
                continue;
            }
            if last.is_none_or(|last| time - last > REST_MILLIS) {
                gaps.push(Gap {
                    millis: time - start,
                    others: (others.trailing_zeros(), others.count_ones()),
                });
                start = *time;
                others = 0;
            }
            last = Some(*time);
        }
        gaps.push(Gap {
            millis: end - start,
            others: (others.trailing_zeros(), others.count_ones()),
        });
        gaps
    }

    /// Returns the time from `start` until a new page is complete, in milliseconds. This is
    /// the end of the picture after which most strips of the display have changed. Returns
    /// `None` if there is no such picture before `now`.
    pub(crate) fn page_after(&self, start: u64, now: u64) -> Option<u64> {
        let mut changed = 0_u32;
        let mut end: Option<Change> = None;
        for (time, strips) in self.changes.iter().filter(|(time, _)| *time >= start) {
            if let Some((last, before)) = end
                && changed.count_ones() >= MOST_STRIPS
                && (strips.trailing_zeros() < before.trailing_zeros()
                    || time - last > PICTURE_REST_MILLIS)
            {
                return Some(last - start);
            }
            changed |= strips;
            end = Some((*time, *strips));
        }
        let (last, _) = end?;
        (changed.count_ones() >= MOST_STRIPS && now - last > PICTURE_REST_MILLIS)
            .then(|| last - start)
    }
}
