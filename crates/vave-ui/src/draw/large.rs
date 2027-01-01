//! The large view of a held note, which shows when it plays and how loud each repeat is.

use vave_seq::{CLIP_STEPS, Note};

use super::{
    STEP_WIDTH,
    note::{self, of_same_number, spend_search},
    passes,
};
use crate::{
    Session, TrackKind,
    canvas::{Area, Canvas, Colour},
    notes::{self, NotePlace, STEP_PULSES},
    shapes::CORNER,
    theme,
};

/// The rows between the panel and what is left of the screen around it.
const MARGIN: i16 = 3;
const LEFT: i16 = 12;
const WIDTH: i16 = 216;
const STEP: i32 = STEP_PULSES as i32;
/// The most cells of the grid, which are quarters instead of steps for a long note.
const MOST_CELLS: u8 = 20;

/// The colours of the notes and of the frame around the held one.
#[derive(Clone, Copy, Debug)]
pub(super) enum Look {
    /// One colour for all notes.
    Hits,
    /// The colour of each note shows its place between left and right.
    Melody,
}

impl Look {
    fn hue(self, note: Note) -> Colour {
        match self {
            Self::Hits => theme::SELECTED,
            Self::Melody => theme::hue_of_pan(note.pan()),
        }
    }

    const fn frame(self) -> Colour {
        match self {
            Self::Hits => theme::TEXT,
            Self::Melody => theme::SELECTED,
        }
    }
}

/// The large view of a note, with the rows from its first one up to the one after its last.
#[derive(Clone, Copy, Debug)]
pub(super) struct Panel {
    top: i16,
    end: i16,
    place: NotePlace,
    look: Look,
}

impl Panel {
    /// Returns the panel of a note above or below its row, where there is more room, with
    /// at most `most` rows. The panel lies between the rows `first` and `end`.
    pub(super) fn beside(
        place: NotePlace,
        (y, height): (i16, i16),
        (first, end): (i16, i16),
        most: i16,
        look: Look,
    ) -> Self {
        const DISTANCE: i16 = 6;
        let below = Self {
            top: (end - most).max(y + height + DISTANCE),
            end,
            place,
            look,
        };
        let above = Self {
            top: first,
            end: (first + most).min(y - DISTANCE),
            place,
            look,
        };
        if below.end - below.top >= above.end - above.top {
            below
        } else {
            above
        }
    }

    /// Returns whether the panel hides everything else on the canvas.
    pub(super) fn hides(self, canvas: &Canvas<'_>) -> bool {
        let (top, end) = (canvas.top(), canvas.top() + Canvas::HEIGHT);
        self.top - MARGIN <= top && end <= self.end + MARGIN
    }

    /// Draws the note and its neighbours at the times at which they play. The white line is
    /// the step of the note, and the yellow dot is where the note begins.
    pub(super) fn draw(self, canvas: &mut Canvas<'_>, session: &Session) {
        let (place, look) = (self.place, self.look);
        let height = self.end - self.top;
        let outside = Area::new(0, self.top - MARGIN, 240, height + 2 * MARGIN);
        if canvas.is_full() || !canvas.touches(outside) {
            return;
        }
        spend_search(canvas, session, place.clip);
        let Some((held, neighbours)) = find(session, place) else {
            return;
        };
        canvas.fill(outside, theme::BACKGROUND);
        canvas.rounded(Area::new(4, self.top, 232, height), 11, theme::PANEL);
        let window = Window::around(held);
        let (top, end) = (self.top + 21, self.end - 9);
        let cells = Area::new(LEFT, top, WIDTH, end - top);
        window.cells(canvas, cells);

        let kind = Session::kind(place.clip.track());
        let body = Area::new(0, top + 4, 0, end - top - 8);
        for note in neighbours.into_iter().flatten() {
            window.body(canvas, (note, kind), body, look.hue(note));
        }
        let (left, right) = window.columns(held);
        let around = Area::new(left - 3, top + 1, right - left + 6, end - top - 2);
        canvas.fill(around, theme::BACKGROUND);
        canvas.frame(around, 3, 2, look.frame());
        window.body(canvas, (held, kind), body, look.hue(held));

        let step = window.column(i32::from(notes::start(held)));
        let begin = window.column(start(held));
        canvas.fill(Area::new(step - 1, self.top + 6, 2, 12), theme::TEXT);
        canvas.fill(Area::new(step - 1, end, 2, 5), theme::TEXT);
        let shift = Area::new(step.min(begin), self.top + 11, (begin - step).abs(), 3);
        if shift.width > 0 {
            canvas.fill(shift, theme::SELECTED);
        }
        let dot = Area::new(begin - 4, self.top + 8, 8, 9);
        canvas.rounded(dot, 3, theme::SELECTED);
        spend_search(canvas, session, place.clip);
    }
}

/// Returns the note at a place, with the last one before it and the first one after its end
/// that have the same number.
fn find(session: &Session, place: NotePlace) -> Option<(Note, [Option<Note>; 2])> {
    let mut steps = [None; CLIP_STEPS];
    for note in of_same_number(session, place) {
        if let Some(entry) = steps.get_mut(usize::from(note.step().number())) {
            *entry = Some(note);
        }
    }
    let held = usize::from(place.step.number());
    let note = (*steps.get(held)?)?;
    let after = usize::from(notes::end(note).div_ceil(STEP_PULSES));
    let before = steps.iter().take(held).rev().flatten().next();
    let after = steps.iter().skip(after).flatten().next();
    Some((note, [before.copied(), after.copied()]))
}

/// Returns the pulse at which a note plays, with its shift.
fn start(note: Note) -> i32 {
    i32::from(notes::start(note)) + notes::shift(note)
}

/// The time that the panel shows, in pulses.
#[derive(Clone, Copy, Debug)]
struct Window {
    begin: i32,
    length: i32,
}

impl Window {
    /// Returns the time of a note with half a step before and after it.
    fn around(note: Note) -> Self {
        Self {
            begin: i32::from(notes::start(note)) - STEP / 2,
            length: i32::from(note.length().number()) + STEP,
        }
    }

    /// Returns the column of a time, or the nearest one of the panel.
    fn column(self, time: i32) -> i16 {
        let since = (time - self.begin) * i32::from(WIDTH);
        let column = (since + self.length / 2).div_euclid(self.length);
        LEFT + i16::try_from(column).unwrap_or(WIDTH).clamp(0, WIDTH)
    }

    /// Returns the first column of a note and the one after its last.
    fn columns(self, note: Note) -> (i16, i16) {
        let start = start(note);
        let left = self.column(start);
        let right = self.column(start + i32::from(note.length().number()));
        (left, (right - 2).max(left))
    }

    /// Draws a cell for each step, or for each quarter in a long window.
    fn cells(self, canvas: &mut Canvas<'_>, area: Area) {
        const QUARTER: i32 = 4 * STEP;
        let is_long = self.length / STEP + 2 > MOST_CELLS.into();
        let cell = if is_long { QUARTER } else { STEP };
        let mut stripes = [(LEFT + WIDTH, theme::RAISED); 2 * MOST_CELLS as usize];
        let (cells, _) = stripes.as_chunks_mut::<2>();
        let first = self.begin.div_euclid(cell) + 1;
        let mut used = 0;
        for ([light, gap], number) in cells.iter_mut().zip(first..) {
            let end = self.column(number * cell);
            let is_last = end >= LEFT + WIDTH;
            *light = (
                if is_last { end } else { (end - 3).max(LEFT) },
                theme::RAISED,
            );
            *gap = (end, theme::PANEL);
            used += 2;
            if is_last {
                break;
            }
        }
        canvas.stripes(area, stripes.get(..used).unwrap_or_default());
    }

    /// Draws a note in the rows of `area`. A single drum hit is dim after its first step,
    /// because the length of its note does not end its sound.
    fn body(
        self,
        canvas: &mut Canvas<'_>,
        (note, kind): (Note, TrackKind),
        area: Area,
        hue: Colour,
    ) {
        let (left, right) = self.columns(note);
        if right <= left {
            return;
        }
        let area = Area {
            x: left,
            width: right - left,
            ..area
        };
        let length = note.length().number();
        if note.repeats().count() > 1 {
            let begin = start(note);
            let column = |since: u16| self.column(begin + i32::from(since)).min(right);
            let shown = (length, 0..length);
            note::slices(canvas, area, (note, note.repeats()), shown, hue, column);
        } else {
            let shade = theme::shade(hue, note.level());
            let is_hit = kind == TrackKind::Drums && length > STEP_PULSES;
            let loud = if is_hit {
                self.column(start(note) + STEP).min(right)
            } else {
                right
            };
            canvas.stripes(area, &[(loud, shade), (right, theme::quiet_shade(hue))]);
        }
        if note.chance().number() < 100 && right - left > 6 {
            canvas.icon(&CORNER, (right - 6, area.y), theme::BACKGROUND);
        }
        if right - left >= STEP_WIDTH {
            passes::dots(canvas, note, (left, area.y + area.height));
        }
    }
}
