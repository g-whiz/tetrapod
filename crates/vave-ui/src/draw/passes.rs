//! The four passes through a clip in which a note can play, as squares above their knobs.

use vave_seq::{Note, PassSet};

use crate::{
    canvas::{Area, Canvas, Colour},
    notes::{self, ALL_PASSES},
    theme::{self, TrackShades},
};

/// Where the squares are, and how large.
#[derive(Clone, Copy, Debug)]
pub(super) struct Squares {
    /// The column in the middle of the first square.
    middle: i16,
    /// The columns from one square to the next.
    distance: i16,
    /// The upper row.
    top: i16,
    width: i16,
    radius: i16,
    /// The width of the edge of an empty square.
    edge: i16,
    /// The height of the line below the pass that plays, and twice its distance.
    line: i16,
}

impl Squares {
    /// Returns the squares in the line of values of a step editor, around the row `y`.
    pub(super) const fn in_strip(middle: i16, distance: i16, y: i16) -> Self {
        Self {
            middle,
            distance,
            top: y - 6,
            width: 11,
            radius: 3,
            edge: 1,
            line: 2,
        }
    }

    /// Returns the squares on the page of a note, around the row `y`.
    pub(super) const fn on_page(middle: i16, distance: i16, y: i16) -> Self {
        Self {
            middle,
            distance,
            top: y - 22,
            width: 41,
            radius: 8,
            edge: 2,
            line: 4,
        }
    }

    /// Returns the first row of the line and the one after its last.
    pub(super) const fn line_rows(self) -> (i16, i16) {
        let first = self.top + self.width + self.line / 2;
        (first, first + self.line)
    }
}

/// Draws a filled square for each pass in which the note plays, and an empty one for each
/// other pass. A white line lies below the pass that plays now.
///
/// The squares are dim if the note has a condition of another kind, which a turn of a knob
/// replaces.
pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    (note, now): (Note, Option<u8>),
    squares: Squares,
    back: Colour,
    shades: &TrackShades,
) {
    let Squares {
        width,
        radius,
        edge,
        ..
    } = squares;
    let (first, end) = squares.line_rows();
    let passes = notes::passes(note);
    for (number, pass) in (0..).zip(0..PassSet::PASSES) {
        let x = squares.middle + number * squares.distance - width / 2;
        let square = Area::new(x, squares.top, width, width);
        match passes.map(|passes| passes.contains(pass.into())) {
            None => canvas.rounded(square, radius, shades.rest),
            Some(true) => canvas.rounded(square, radius, shades.full),
            Some(false) => {
                canvas.rounded(square, radius, theme::QUIET_TEXT);
                canvas.rounded(square.inset(edge), radius - edge, back);
            }
        }
        if now == Some(pass) {
            canvas.fill(Area::new(x, first, width, end - first), theme::TEXT);
        }
    }
}

/// Draws four dots in reading order into the lower left corner of a note that plays only in
/// some passes. A white dot is a pass in which the note plays.
pub(super) fn dots(canvas: &mut Canvas<'_>, note: Note, (left, end): (i16, i16)) {
    const FIELD: i16 = 9;
    const DOT: i16 = 3;
    let passes = notes::passes(note);
    let Some(passes) = passes.filter(|passes| passes.bits() != ALL_PASSES) else {
        return;
    };
    let top = end - FIELD;
    canvas.fill(Area::new(left, top, FIELD, FIELD), theme::INK);
    for (number, pass) in (0..).zip(0..PassSet::PASSES) {
        let colour = if passes.contains(pass.into()) {
            theme::TEXT
        } else {
            theme::SILENT_PASS
        };
        let (x, y) = (number % 2 * (DOT + 1), number / 2 * (DOT + 1));
        canvas.fill(Area::new(left + 1 + x, top + 1 + y, DOT, DOT), colour);
    }
}
