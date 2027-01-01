//! The spectrum behind the curve of an equalizer.

use core::ops::Range;

use vave_dsp::spectrum::LEVELS;
use vave_mod::InsertIndex;
use vave_seq::TrackIndex;

use crate::{
    canvas::{Area, ROWS},
    shown::Strips,
};

/// The part of the page of an insert effect that its picture takes. Each level of the spectrum has
/// a bar of 4 columns there.
pub(crate) const PLOT: Area = Area::new(18, 41, 204, 87);
const _: () = assert!(
    PLOT.width.cast_unsigned() as usize == 4 * LEVELS,
    "the bars do not fill the picture"
);

/// The level at the lower edge, in decibels. A sine of full scale reaches the upper edge.
const LOWEST: f32 = -72.0;
/// How far a bar falls in each picture, in decibels.
const FALL: f32 = 1.5;

const FIRST_STRIP: usize = PLOT.y as usize / ROWS;
const STRIPS: usize = ((PLOT.y + PLOT.height) as usize).div_ceil(ROWS) - FIRST_STRIP;

/// The bars that have changed in each strip of the picture, from the first to behind the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bars([(u8, u8); STRIPS]);

impl Bars {
    const NONE_OF_STRIP: (u8, u8) = (u8::MAX, 0);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the bars fill a picture of fewer than 256 columns"
    )]
    const ALL_OF_STRIP: (u8, u8) = (0, LEVELS as u8);
    pub(crate) const NONE: Self = Self([Self::NONE_OF_STRIP; STRIPS]);
    pub(crate) const ALL: Self = Self([Self::ALL_OF_STRIP; STRIPS]);

    /// Adds the bars of `others` in these strips.
    pub(crate) fn add(&mut self, others: &Self, strips: Strips) {
        for ((strip, own), other) in (FIRST_STRIP..).zip(&mut self.0).zip(&others.0) {
            if strips.contains(strip) {
                *own = (own.0.min(other.0), own.1.max(other.1));
            }
        }
    }

    /// Adds a bar whose upper row has moved.
    fn add_bar(&mut self, bar: u8, old: i16, new: i16) {
        let moved = Self([(bar, bar + 1); STRIPS]);
        self.add(&moved, Strips::of_rows(old.min(new), old.max(new) + 1));
    }

    pub(crate) fn strips(&self) -> Strips {
        let mut all = Strips::NONE;
        for (strip, bars) in (FIRST_STRIP..).zip(&self.0) {
            if *bars != Self::NONE_OF_STRIP {
                all.add(Strips::only(strip));
            }
        }
        all
    }

    /// Returns the columns of the bars in a strip, and forgets them.
    pub(crate) fn take(&mut self, strip: usize) -> Range<usize> {
        let bars = strip.checked_sub(FIRST_STRIP);
        let bars = bars.and_then(|strip| self.0.get_mut(strip));
        let (first, end) = bars.map_or(Self::ALL_OF_STRIP, |bars| {
            core::mem::replace(bars, Self::NONE_OF_STRIP)
        });
        let column = |bar: u8| usize::from(PLOT.x.unsigned_abs()) + 4 * usize::from(bar);
        column(first.min(end))..column(end)
    }
}

/// What the bars do, which a turn of a knob decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pace {
    Moves,
    /// They stand still, and the engine copies the sound again.
    Waits,
    /// They stand still, and nothing works for them.
    Rests,
}

/// The levels behind an insert slot, on their way from the engine to the screen.
#[derive(Clone, Debug)]
pub(crate) struct Spectrum {
    /// The slot whose page is open, if it holds an equalizer.
    tapped: Option<(TrackIndex, InsertIndex)>,
    /// The levels that no picture shows yet.
    new: Option<[f32; LEVELS]>,
    /// The levels of the bars, in decibels.
    levels: [f32; LEVELS],
    /// The upper row of each bar. That of an empty one is below the picture.
    tops: [u8; LEVELS],
    pace: Pace,
    changes: u32,
    /// The bars that the last change has moved.
    changed: Bars,
}

impl Spectrum {
    pub(crate) const fn new() -> Self {
        Self {
            tapped: None,
            new: None,
            levels: [LOWEST; LEVELS],
            tops: [top_of(LOWEST); LEVELS],
            pace: Pace::Moves,
            changes: 0,
            changed: Bars::NONE,
        }
    }

    /// Follows the sound behind another slot, or nothing. All bars are empty then.
    pub(crate) fn tap(&mut self, tapped: Option<(TrackIndex, InsertIndex)>) {
        if self.tapped != tapped {
            *self = Self {
                tapped,
                changes: self.changes.wrapping_add(1),
                changed: Bars::ALL,
                ..const { Self::new() }
            };
        }
    }

    pub(crate) const fn tapped(&self) -> Option<(TrackIndex, InsertIndex)> {
        self.tapped
    }

    /// Lets the bars stand still, or go on from where they are.
    pub(crate) fn set_pace(&mut self, pace: Pace) {
        self.pace = pace;
        if pace != Pace::Moves {
            self.new = None;
        }
    }

    /// Returns whether the engine copies the sound behind the slot.
    pub(crate) fn needs_sound(&self) -> bool {
        self.tapped.is_some() && self.pace != Pace::Rests
    }

    pub(crate) fn needs_levels(&self) -> bool {
        self.tapped.is_some() && self.pace == Pace::Moves && self.new.is_none()
    }

    pub(crate) fn set_levels(&mut self, levels: [f32; LEVELS]) {
        if self.needs_levels() {
            self.new = Some(levels);
        }
    }

    /// Moves the bars for the next picture, if new levels have come. They rise at once and fall
    /// slowly.
    pub(crate) fn sample(&mut self) {
        let Some(new) = self.new.take() else {
            return;
        };
        let mut changed = Bars::NONE;
        let bars = (0..)
            .zip(self.levels.iter_mut().zip(&mut self.tops))
            .zip(new);
        for ((bar, (level, top)), new) in bars {
            *level = new.max(*level - FALL).clamp(LOWEST, 0.0);
            let old = i16::from(*top);
            *top = top_of(*level);
            let new = i16::from(*top);
            if new != old {
                changed.add_bar(bar, old, new);
            }
        }
        if changed != Bars::NONE {
            self.changes = self.changes.wrapping_add(1);
            self.changed = changed;
        }
    }

    pub(crate) const fn tops(&self) -> &[u8; LEVELS] {
        &self.tops
    }

    /// Returns the number of the last change, and the bars that it has moved.
    pub(crate) const fn change(&self) -> (u32, Bars) {
        (self.changes, self.changed)
    }
}

/// Returns the upper row of the bar for a level in decibels.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the row is limited to those of the picture"
)]
const fn top_of(level: f32) -> u8 {
    const LAST: u8 = (PLOT.y + PLOT.height) as u8;
    const ROWS: f32 = PLOT.height as f32;
    let height = (ROWS * (1.0 - level / LOWEST) + 0.5) as u8;
    LAST - if height > PLOT.height as u8 {
        PLOT.height as u8
    } else {
        height
    }
}

#[cfg(test)]
mod tests {
    use vave_dsp::spectrum::LEVELS;
    use vave_mod::InsertIndex;
    use vave_seq::TrackIndex;

    use super::{Pace, Spectrum};

    const EMPTY: [u8; LEVELS] = [128; LEVELS];
    const FULL: [u8; LEVELS] = [41; LEVELS];

    fn tapped() -> Spectrum {
        let mut spectrum = Spectrum::new();
        let slot = InsertIndex::new(1).unwrap();
        spectrum.tap(Some((TrackIndex::new(2).unwrap(), slot)));
        spectrum
    }

    fn show(spectrum: &mut Spectrum, level: f32) {
        spectrum.set_levels([level; LEVELS]);
        spectrum.sample();
    }

    #[test]
    fn a_bar_rises_at_once_and_falls_by_a_decibel_and_a_half() {
        let mut spectrum = tapped();
        assert_eq!(*spectrum.tops(), EMPTY);
        show(&mut spectrum, 3.0);
        assert_eq!(*spectrum.tops(), FULL);
        show(&mut spectrum, 0.0);
        for pictures in 1_u8..=48 {
            show(&mut spectrum, -120.0);
            let expected = -1.5 * f32::from(pictures);
            assert!((spectrum.levels[7] - expected).abs() < 0.01, "{pictures}");
        }
        assert_eq!(*spectrum.tops(), EMPTY);
        let last = spectrum.change();
        show(&mut spectrum, -120.0);
        assert_eq!(spectrum.change(), last, "nothing has moved");
    }

    #[test]
    fn held_bars_go_on_from_where_they_were() {
        let mut spectrum = tapped();
        show(&mut spectrum, -12.0);
        let (tops, last) = (*spectrum.tops(), spectrum.change());
        spectrum.set_levels([0.0; LEVELS]);
        spectrum.set_pace(Pace::Waits);
        assert!(!spectrum.needs_levels());
        show(&mut spectrum, 0.0);
        assert_eq!((*spectrum.tops(), spectrum.change()), (tops, last));
        spectrum.set_pace(Pace::Moves);
        spectrum.sample();
        assert_eq!(spectrum.change(), last, "the old levels are gone");
        show(&mut spectrum, -72.0);
        assert!((spectrum.levels[0] + 13.5).abs() < 0.01);
    }

    #[test]
    fn another_slot_begins_with_empty_bars() {
        let mut spectrum = tapped();
        show(&mut spectrum, 0.0);
        spectrum.set_levels([0.0; LEVELS]);
        let (last, _) = spectrum.change();
        spectrum.tap(None);
        assert_eq!(*spectrum.tops(), EMPTY);
        assert!(!spectrum.needs_levels());
        show(&mut spectrum, 0.0);
        assert_eq!(*spectrum.tops(), EMPTY);
        assert_ne!(spectrum.change().0, last);
    }
}
