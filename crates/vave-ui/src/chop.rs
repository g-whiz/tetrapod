//! The view of the chop editor, how its controls move a chop, and the values of the chops.

use vave_engine::chops::{CHOP, Chop, ChopSpeed, Chops};
use vave_mod::{Descriptor, Norm};
use vave_seq::OTHER_BYTES;

use crate::waves::Part;

const COLUMNS: u32 = crate::waves::COLUMNS as u32;
/// How many columns a coarse step, or a step of scrolling, moves.
const COARSE_COLUMNS: u32 = 8;

/// The end of a chop that the knobs move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Edge {
    #[default]
    Start,
    End,
}

impl Edge {
    pub(crate) const BOTH: [Self; 2] = [Self::Start, Self::End];

    pub(crate) const fn of(self, chop: Chop) -> u32 {
        match self {
            Self::Start => chop.start(),
            Self::End => chop.end(),
        }
    }
}

/// The part of a recording that the editor shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct View {
    first: u32,
    length: u32,
}

impl View {
    /// Shows a chop with a sixth of the view free on each side.
    pub(crate) fn around(chop: Chop, samples: u32) -> Self {
        let length = chop.end() - chop.start();
        Self {
            first: chop.start().saturating_sub(length / 4),
            length: length + length / 2,
        }
        .within(samples)
    }

    /// Keeps the view inside a recording. The closest view has a sample for each column.
    fn within(self, samples: u32) -> Self {
        let length = self.length.min(samples).max(COLUMNS);
        Self {
            first: self.first.min(samples.saturating_sub(length)),
            length,
        }
    }

    pub(crate) const fn part(self, recording: u8) -> Part {
        Part {
            recording,
            start: self.first,
            end: self.first + self.length,
        }
    }

    /// Shows less for positive `detents`. An edge in view stays where it is on the
    /// display, and otherwise the middle does.
    pub(crate) fn zoom(self, detents: i8, edge: u32, samples: u32) -> Self {
        let offset = edge.checked_sub(self.first);
        let offset = offset.filter(|offset| *offset <= self.length);
        let offset = offset.unwrap_or(self.length / 2);
        let length = (0..detents.unsigned_abs()).fold(self.length, |length, _| {
            if detents > 0 {
                (length / 5 * 4).max(COLUMNS)
            } else {
                length.saturating_add(length / 4).min(samples)
            }
        });
        let new_offset = scaled(offset, length, self.length);
        Self {
            first: (self.first + offset).saturating_sub(new_offset),
            length,
        }
        .within(samples)
    }

    pub(crate) fn scroll(self, detents: i8, samples: u32) -> Self {
        Self {
            first: moved(self.first, detents, self.coarse()),
            ..self
        }
        .within(samples)
    }

    /// Scrolls no further than it must to show a sample.
    pub(crate) fn showing(self, sample: u32, samples: u32) -> Self {
        let margin = self.coarse();
        let first = self
            .first
            .min(sample.saturating_sub(margin))
            .max((sample + margin).saturating_sub(self.length));
        Self { first, ..self }.within(samples)
    }

    const fn coarse(self) -> u32 {
        self.length * COARSE_COLUMNS / COLUMNS
    }

    /// Returns a sample moved by some steps. A step is a little longer if a column holds no
    /// whole number of samples.
    pub(crate) fn moved(self, sample: u32, detents: i8, step: Step) -> u32 {
        let columns = match step {
            Step::Coarse => COARSE_COLUMNS,
            Step::Fine => 1,
        };
        moved(sample, detents, self.length.div_ceil(COLUMNS) * columns)
    }
}

/// How far a detent moves an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Coarse,
    /// A column of the screen.
    Fine,
}

/// Moves one edge of a chop to a sample, or as close to it as the other edge and the
/// recording allow.
pub(crate) fn with_edge(chop: Chop, edge: Edge, sample: u32, samples: u32) -> Chop {
    let (start, end) = match edge {
        Edge::Start => (
            sample.min(chop.end().saturating_sub(Chop::MIN_SAMPLES)),
            chop.end(),
        ),
        Edge::End => (
            chop.start(),
            sample.clamp(
                chop.start() + Chop::MIN_SAMPLES,
                samples.max(chop.start() + Chop::MIN_SAMPLES),
            ),
        ),
    };
    let moved = Chop::new(chop.recording(), start, end);
    moved.map_or(chop, |moved| moved.with_settings(chop.settings()))
}

/// Returns the chop at the same place of another recording. The place is a share of the
/// length, so an eighth stays an eighth if both have as many bars.
pub(crate) fn from_recording(chop: Chop, recording: u8, (old, new): (u32, u32)) -> Option<Chop> {
    let end = scaled(chop.end(), new, old).min(new);
    let start = scaled(chop.start(), new, old).min(end.saturating_sub(Chop::MIN_SAMPLES));
    let moved = Chop::new(recording, start, end).ok()?;
    Some(moved.with_settings(chop.settings()))
}

/// Returns `value` x `new` / `old`. A recording has fewer than 2^24 samples, which a
/// float holds exactly.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "samples are positive and fit into the 24 bits of a float"
)]
fn scaled(value: u32, new: u32, old: u32) -> u32 {
    if new == old {
        return value;
    }
    (value as f32 * (new as f32 / old.max(1) as f32) + 0.5) as u32
}

fn moved(sample: u32, detents: i8, step: u32) -> u32 {
    let distance = u32::from(detents.unsigned_abs()) * step;
    if detents < 0 {
        sample.saturating_sub(distance)
    } else {
        sample.saturating_add(distance)
    }
}

/// Returns a chop in the form that the undo keeps: the start, the end, and the
/// recording. The undo keeps each setting by itself.
pub(crate) fn to_bytes(chop: Chop) -> [u8; OTHER_BYTES] {
    let words = [chop.start(), chop.end(), chop.recording().into()].map(u32::to_le_bytes);
    let mut bytes = [0; OTHER_BYTES];
    for (byte, value) in bytes.iter_mut().zip(words.as_flattened()) {
        *byte = *value;
    }
    bytes
}

/// Returns the chop that [`to_bytes`] turned into bytes, with the settings of a new one.
pub(crate) fn from_bytes(bytes: [u8; OTHER_BYTES]) -> Option<Chop> {
    let mut words = bytes.as_chunks().0.iter().copied().map(u32::from_le_bytes);
    let (start, end, recording) = (words.next()?, words.next()?, words.next()?);
    Chop::new(u8::try_from(recording).ok()?, start, end).ok()
}

/// A value of one of the chops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChopValue {
    pub(crate) chop: u8,
    /// The number of the value in the settings of the chop.
    pub(crate) setting: u8,
}

impl ChopValue {
    /// The distance between the numbers of the values of two chops.
    const CHOP_NUMBERS: u8 = 16;

    /// Returns the number of the value among those of all chops.
    pub(crate) const fn number(self) -> u8 {
        self.chop * Self::CHOP_NUMBERS + self.setting
    }

    /// Returns the value that has a number among those of all chops.
    pub(crate) const fn from_number(number: u8) -> Self {
        Self {
            chop: number / Self::CHOP_NUMBERS,
            setting: number % Self::CHOP_NUMBERS,
        }
    }
}

/// Returns a value of the chops, and what describes it.
pub(crate) fn value(chops: &Chops, place: ChopValue) -> Option<(Descriptor, Norm)> {
    let ChopValue { chop, setting } = place;
    let settings = chops.get(chop)?.settings();
    Some((*CHOP.get(usize::from(setting))?, settings.value(setting)))
}

/// Replaces a value of the chops and returns the old one.
pub(crate) fn replace(chops: &mut Chops, place: ChopValue, value: Norm) -> Option<Norm> {
    let ChopValue { chop, setting } = place;
    let old = chops.get(chop)?;
    let settings = old.settings();
    let changed = old.with_settings(settings.with(setting, value));
    chops.set(chop, Some(changed)).ok()?;
    Some(settings.value(setting))
}

/// Returns a chop whose bars last as long as those of the song.
pub(crate) fn in_time(chop: Chop) -> Chop {
    chop.with_settings(chop.settings().with_speed(ChopSpeed::Tempo))
}

/// Returns the part of its recording that a chop plays.
pub(crate) const fn part(chop: Chop) -> Part {
    Part {
        recording: chop.recording(),
        start: chop.start(),
        end: chop.end(),
    }
}
