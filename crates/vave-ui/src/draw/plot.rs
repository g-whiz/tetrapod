use vave_dsp::{exp2, noise::square_root};

use crate::canvas::{Area, Canvas, Layer, POINTS, Rows};

/// The estimated cycles to join the places of a curve.
const JOIN_CYCLES: u32 = 8_000;
/// The estimated cycles to compute the height of a place.
const PLACE_CYCLES: u32 = 300;

/// Half of the width of a line, in sixteenths of a pixel.
pub(super) const LINE: i16 = 20;
pub(super) const THIN_LINE: i16 = 12;

/// Draws a curve as a part of its own, from its height at each place, both from 0 to 1.
///
/// The places are `step` columns apart and come in ascending order, and straight lines join
/// them. The steps of a picture share the curve.
pub(super) fn curve(
    canvas: &mut Canvas<'_>,
    area: Area,
    step: usize,
    layers: &[Layer],
    height: impl FnMut(f32) -> f32,
) {
    let columns = usize::from(area.width.unsigned_abs()).clamp(1, POINTS - 2);
    let places = u32::try_from(columns / step).unwrap_or_default();
    let cycles = JOIN_CYCLES + PLACE_CYCLES * places;
    canvas.curve(area, layers, cycles, |rows| {
        compute(rows, area, (columns, step), height);
    });
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    reason = "a height is limited to that of the display, and a plot has few columns"
)]
fn compute(
    rows: &mut Rows,
    area: Area,
    (columns, step): (usize, usize),
    mut height: impl FnMut(f32) -> f32,
) {
    let share = 1.0 / columns as f32;
    let bottom = f32::from(area.y + area.height) * 16.0;
    let full = f32::from(area.height) * 16.0;
    let mut row = |column: usize| {
        let height = height(column as f32 * share).clamp(0.0, 1.0);
        (bottom - height * full) as i16
    };
    let mut last = row(0);
    let mut column = 0;
    while column < columns {
        let end_column = (column + step).min(columns);
        let end = row(end_column);
        let count = end_column - column;
        let slope = i32::from(end - last) * 0x1_0000 / count as i32;
        let mut way = 0;
        for row in rows.iter_mut().skip(column + 1).take(count) {
            *row = last + (way >> 16) as i16;
            way += slope;
        }
        (column, last) = (end_column, end);
    }
    if let Some(row) = rows.get_mut(column + 1) {
        *row = last;
    }
    rows[0] = rows[1];
}

/// Returns how far a value that falls has still to go, from 1 to 0, after a part of its way
/// from 0 to 1. It falls fast at first.
pub(super) fn fall(part: f32) -> f32 {
    /// What an exponential fall leaves at the end.
    const REST: f32 = 0.018;
    const SCALE: f32 = 1.0 / (1.0 - REST);
    if part >= 1.0 {
        return 0.0;
    }
    (exp2(-5.8 * part.max(0.0)) - REST) * SCALE
}

/// Returns the square root of a number that is not negative.
pub(super) fn root(number: f32) -> f32 {
    if number <= 0.0 {
        0.0
    } else {
        square_root(number)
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
