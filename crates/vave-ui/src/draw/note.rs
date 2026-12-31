//! The look of a note, which is the same in the step editors of drums, chops, and melodies.

use core::ops::Range;

use vave_seq::{ClipId, NOTE_REPEATS, Note, NoteNumbers, Repeats};

use super::{STEP_WIDTH, column};
use crate::{
    Session,
    canvas::{Area, Canvas, Colour, Icon},
    notes::{self, Bar, NotePlace, PAGE_STEPS, STEP_PULSES},
    theme,
};

/// The distance from one step to the next one in the same quarter.
const STEP_DISTANCE: i16 = STEP_WIDTH + 1;
/// The rows of the mark of an early or a late note.
pub(super) const MARK_HEIGHT: i16 = 3;

/// The estimated cycles to look for the notes of one number, for each note of the clip.
const SEARCH_CYCLES: u32 = 150;

/// The part that a chance below 100% cuts off.
pub(super) static CORNER: Icon = Icon::new(
    0,
    0,
    6,
    &[
        0xff, 0xff, 0xff, 0x0f, 0xff, 0xff, 0x00, 0xff, 0xff, 0x00, 0x0f, 0xff, 0x00, 0x00, 0xff,
        0x00, 0x00, 0x0f,
    ],
);

/// The place of a note on the page in view.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub(super) note: Note,
    /// The first pulse of the page.
    first: u16,
    /// The first pulse after the note.
    end: u16,
    /// The columns between a note and the edges of its steps.
    inset: i16,
}

impl Place {
    pub(super) fn new(bar: Bar, page: u8, inset: i16) -> Self {
        Self {
            note: bar.note,
            first: u16::from(page * PAGE_STEPS) * STEP_PULSES,
            end: bar.end,
            inset,
        }
    }

    /// Returns the same place for a note that ends after a step.
    pub(super) fn of_one_step(self) -> Self {
        let end = notes::start(self.note) + STEP_PULSES;
        Self {
            end: end.min(self.end),
            ..self
        }
    }

    const fn end_of_page(self) -> u16 {
        self.first + PAGE_STEPS as u16 * STEP_PULSES
    }

    /// Returns whether a step of the clip lies in the note.
    pub(super) fn holds(self, step: u8) -> bool {
        let time = u16::from(step) * STEP_PULSES;
        notes::start(self.note) <= time && time < self.end
    }

    /// Returns whether the note begins on the page, and not on an earlier one.
    fn begins_here(self) -> bool {
        notes::start(self.note) >= self.first
    }

    /// Returns the column of a time in a note that lies on the page.
    fn column(self, time: u16) -> i16 {
        let time = time.saturating_sub(self.first);
        let inside = (time % STEP_PULSES).cast_signed();
        let width = STEP_DISTANCE - 2 * self.inset;
        self.left_of(time / STEP_PULSES) + inside * width / STEP_PULSES.cast_signed()
    }

    fn left_of(self, step: u16) -> i16 {
        column(u8::try_from(step).unwrap_or(PAGE_STEPS)) + self.inset
    }

    /// Returns the first column of the note and the one after its last. It fills each
    /// step in which it sounds.
    pub(super) fn columns(self) -> (i16, i16) {
        let start = notes::start(self.note).max(self.first);
        let end = self.end.max(start + 1).min(self.end_of_page());
        let last = (end - 1 - self.first) / STEP_PULSES;
        let right = self.left_of(last) - 2 * self.inset + STEP_WIDTH;
        (self.column(start), right)
    }

    /// Draws the note in some rows. The brightness shows the level, also that of each
    /// repeat, and a chance below 100% cuts the upper right corner off.
    pub(super) fn draw(self, canvas: &mut Canvas<'_>, y: i16, height: i16, hue: Colour) {
        let (left, right) = self.columns();
        let area = Area::new(left, y, right - left, height);
        if self.end <= self.first || !canvas.touches(area) {
            return;
        }
        let repeats = self.shown_repeats();
        if repeats.count() == 1 {
            canvas.fill(area, theme::shade(hue, self.note.level()));
        } else {
            let start = notes::start(self.note);
            let end = self.end.min(self.end_of_page());
            let shown = self.first.saturating_sub(start)..end.saturating_sub(start);
            let column = |since: u16| self.column(start.saturating_add(since));
            let length = self.length();
            slices(
                canvas,
                area,
                (self.note, repeats),
                (length, shown),
                hue,
                column,
            );
        }
        if self.note.chance().number() < 100 && self.end <= self.end_of_page() {
            canvas.icon(&CORNER, (right - 6, y), theme::INK);
        }
    }

    /// Returns the length of the whole note, which has at least a step on the display.
    fn length(self) -> u16 {
        self.note.length().number().max(STEP_PULSES)
    }

    /// Returns the repeats for which there is room. Each needs a column and a gap.
    fn shown_repeats(self) -> Repeats {
        let repeats = self.note.repeats();
        if repeats.count() == 1 {
            return repeats;
        }
        let columns = u32::from((STEP_DISTANCE - 2 * self.inset).unsigned_abs());
        let room = u32::from(self.length()) * columns / u32::from(2 * STEP_PULSES);
        let count = u8::try_from(room).map_or(repeats.count(), |room| room.min(repeats.count()));
        Repeats::new(count, repeats.level()).unwrap_or(repeats)
    }

    /// Draws a dim line around the time that is left between the end of another place of the
    /// same note and the end of this one.
    pub(super) fn outline_after(
        self,
        canvas: &mut Canvas<'_>,
        shorter: Self,
        (y, height): (i16, i16),
        hue: Colour,
    ) {
        if self.end <= shorter.end.max(self.first) {
            return;
        }
        let left = if shorter.end > self.first {
            shorter.columns().1
        } else {
            self.columns().0
        };
        let right = self.columns().1;
        let colour = theme::quiet_shade(hue);
        for y in [y, y + height - 1] {
            canvas.fill(Area::new(left, y, right - left, 1), colour);
        }
        canvas.fill(Area::new(right - 1, y, 1, height), colour);
    }

    /// Draws how early or late the note plays, as a dot on a line as long as its step.
    pub(super) fn mark(self, canvas: &mut Canvas<'_>, y: i16, colour: Colour) {
        /// The columns between the places of the dot for a whole step.
        const DISTANCE: i32 = 10;
        const STEP: i32 = STEP_PULSES as i32;
        if self.note.micro_timing() == 0 || !self.begins_here() {
            return;
        }
        let x = self.columns().0 - self.inset;
        canvas.fill(Area::new(x, y + 1, STEP_WIDTH, 1), theme::SHIFT_LINE);
        let shift = (notes::shift(self.note) * DISTANCE + STEP / 2).div_euclid(STEP);
        let shift = i16::try_from(shift).unwrap_or_default();
        let dot = Area::new(x + STEP_WIDTH / 2 - 1 + shift, y, MARK_HEIGHT, MARK_HEIGHT);
        canvas.fill(dot, colour);
    }
}

/// Returns the notes with the number of a note, which takes [`spend_search`].
pub(super) fn of_same_number(session: &Session, place: NotePlace) -> impl Iterator<Item = Note> {
    let mut numbers = NoteNumbers::default();
    numbers.insert(place.number);
    session.clip(place.clip).notes_with(numbers)
}

/// Takes off the estimated cycles of a search. Whoever draws what it finds spends them again
/// after the last shape, so that a step with a long clip searches it once.
pub(super) fn spend_search(canvas: &mut Canvas<'_>, session: &Session, clip: ClipId) {
    canvas.spend(u32::from(session.clip(clip).note_count()) * SEARCH_CYCLES);
}

/// Draws the repeats of a note as stripes, each with the brightness of its level.
///
/// `length` is the pulses of the whole note, `shown` the part of them in the area, and
/// `column` returns the column of a pulse since the start of the note.
pub(super) fn slices(
    canvas: &mut Canvas<'_>,
    area: Area,
    (note, repeats): (Note, Repeats),
    (length, shown): (u16, Range<u16>),
    hue: Colour,
    column: impl Fn(u16) -> i16,
) {
    let count = u32::from(repeats.count());
    let time = |index: u8| {
        let since = u32::from(length) * u32::from(index) / count;
        u16::try_from(since).unwrap_or(u16::MAX)
    };
    let gap = theme::quiet_shade(hue);
    let mut stripes = [(area.x + area.width, gap); 2 * NOTE_REPEATS];
    let (places, _) = stripes.as_chunks_mut::<2>();
    let mut used = 0;
    let is_shown = |index: &u8| time(index + 1) > shown.start && time(*index) < shown.end;
    let indexes = (0..repeats.count()).filter(is_shown);
    for (index, [stripe, line]) in indexes.zip(places) {
        let shade = theme::shade(hue, repeats.level_of(index, note.level()));
        let next = time(index + 1);
        if next < shown.end {
            let next = column(next);
            (*stripe, *line) = ((next - 1, shade), (next, gap));
            used += 2;
        } else {
            stripe.1 = shade;
            used += 1;
        }
    }
    canvas.stripes(area, stripes.get(..used).unwrap_or_default());
}
