use vave_dsp::{exp2, log2};

use crate::canvas::{Area, Canvas, Colour};

/// The widest plot in columns, with one more on each side.
const POINTS: usize = 214;
/// What a curve takes of the cycles of a step. It is all of them, so that a step computes
/// one curve.
pub(super) const CURVE_CYCLES: u32 = 80_000;

/// Half of the width of a line, in sixteenths of a pixel.
pub(super) const LINE: i16 = 20;
pub(super) const THIN_LINE: i16 = 12;

/// A curve in an area of the display, with a row for each column.
pub(super) struct Plot {
    area: Area,
    /// The rows in sixteenths of a pixel, from the column before the area to the one after
    /// it.
    rows: [i16; POINTS],
}

impl Plot {
    /// Computes a curve from its height at each place, both from 0 to 1. The places come in
    /// ascending order, every `step` columns, and straight lines join them.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "a height is limited to that of the display, and a plot has few columns"
    )]
    pub(super) fn new(area: Area, step: usize, mut height: impl FnMut(f32) -> f32) -> Self {
        let columns = usize::from(area.width.unsigned_abs()).min(POINTS - 2);
        let (bottom, full) = (f32::from(area.y + area.height), f32::from(area.height));
        let mut row = |column: usize| {
            let height = height(column as f32 / columns as f32).clamp(0.0, 1.0);
            ((bottom - height * full) * 16.0) as i16
        };
        let mut rows = [0; POINTS];
        let mut last = row(0);
        let mut first_column = 0;
        while first_column < columns {
            let end_column = (first_column + step).min(columns);
            let end = row(end_column);
            let count = end_column - first_column;
            let part = rows.iter_mut().skip(first_column + 1).take(count + 1);
            for (place, row) in part.enumerate() {
                let way = f32::from(end - last) * place as f32 / count as f32;
                *row = last + way as i16;
            }
            (first_column, last) = (end_column, end);
        }
        rows[0] = rows[1];
        Self { area, rows }
    }

    fn columns(&self) -> &[i16] {
        let end = usize::from(self.area.width.unsigned_abs()) + 2;
        self.rows.get(..end).unwrap_or(&self.rows)
    }

    /// Draws the curve as a line. `half` is half of its width in sixteenths of a pixel.
    pub(super) fn stroke(&self, canvas: &mut Canvas<'_>, half: i16, colour: Colour) {
        let lines = self.columns().windows(3).map(|near| {
            let upper = near.iter().copied().min().unwrap_or_default();
            let lower = near.iter().copied().max().unwrap_or_default();
            (upper - half, lower + half)
        });
        canvas.lines(self.area.x, lines, colour);
    }

    /// Fills what lies between the curve and the lower edge of its area.
    pub(super) fn fill(&self, canvas: &mut Canvas<'_>, colour: Colour) {
        let bottom = (self.area.y + self.area.height) * 16;
        let rows = self.columns().iter().skip(1);
        canvas.lines(self.area.x, rows.map(|row| (*row, bottom)), colour);
    }

    /// Fills what lies between the curve and its reflection at the lower edge.
    pub(super) fn fill_both_sides(&self, canvas: &mut Canvas<'_>, colour: Colour) {
        let middle = (self.area.y + self.area.height) * 16;
        let rows = self.columns().iter().skip(1);
        let lines = rows.map(|row| (*row, 2 * middle - row));
        canvas.lines(self.area.x, lines, colour);
    }
}

/// Returns how far a value that falls has still to go, from 1 to 0, after a part of its way
/// from 0 to 1. It falls fast at first.
pub(super) fn fall(part: f32) -> f32 {
    /// What an exponential fall leaves at the end.
    const REST: f32 = 0.018;
    if part >= 1.0 {
        return 0.0;
    }
    (exp2(-5.8 * part.max(0.0)) - REST) / (1.0 - REST)
}

/// Returns the square root of a number that is not negative.
pub(super) fn root(number: f32) -> f32 {
    if number <= 0.0 {
        0.0
    } else {
        exp2(log2(number) * 0.5)
    }
}

/// Returns the part of a positive number behind its decimal point.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a picture shows fewer than 100 periods"
)]
pub(super) fn fraction(number: f32) -> f32 {
    number - (number as u32) as f32
}

/// Returns the sine of a number of turns, which is not negative.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a part of a turn is below 1"
)]
pub(super) fn sine_of(turns: f32) -> f32 {
    vave_dsp::sine((fraction(turns) * 4_294_967_296.0) as u32)
}
