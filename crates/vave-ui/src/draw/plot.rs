use vave_dsp::{exp2, noise::square_root};

use crate::canvas::{Area, Canvas, Colour, POINTS, Rows};

/// The estimated cycles to join the places of a curve.
const JOIN_CYCLES: u32 = 8_000;
/// The estimated cycles to compute the height of a place.
const PLACE_CYCLES: u32 = 300;

/// Half of the width of a line, in sixteenths of a pixel.
pub(super) const LINE: i16 = 20;
pub(super) const THIN_LINE: i16 = 12;

/// A part of the picture of a curve.
#[derive(Clone, Copy)]
pub(super) enum Layer {
    /// Fills what lies between the curve and the lower edge of its area.
    Below(Colour),
    /// Fills what lies between the curve and its reflection at the lower edge.
    BothSides(Colour),
    /// Draws the curve. The number is half of the width of the line, in sixteenths of a pixel.
    Line(i16, Colour),
}

impl Layer {
    const fn colour(self) -> Colour {
        match self {
            Self::Below(colour) | Self::BothSides(colour) | Self::Line(_, colour) => colour,
        }
    }

    /// Returns the ends of the layer in a column. `near` is the row of the curve there, with
    /// those of its neighbours, and `bottom` that of the lower edge.
    fn ends(self, near: [i16; 3], bottom: i16) -> (i16, i16) {
        let [left, row, right] = near;
        match self {
            Self::Below(_) => (row, bottom),
            Self::BothSides(_) => (row, 2 * bottom - row),
            Self::Line(half, _) => (
                row.min(left).min(right) - half,
                row.max(left).max(right) + half,
            ),
        }
    }
}

/// Draws a curve as a part of its own, from its height at each place, both from 0 to 1.
///
/// The places are `step` columns apart and come in ascending order, and straight lines join
/// them. All layers are drawn at once, and the steps of a picture share the curve.
pub(super) fn curve<const LAYERS: usize>(
    canvas: &mut Canvas<'_>,
    area: Area,
    step: usize,
    layers: [Layer; LAYERS],
    height: impl FnMut(f32) -> f32,
) {
    let columns = usize::from(area.width.unsigned_abs()).clamp(1, POINTS - 2);
    let places = u32::try_from(columns / step).unwrap_or_default();
    let cycles = JOIN_CYCLES + PLACE_CYCLES * places;
    let whole = extent(area, [area.y * 16, (area.y + area.height) * 16], layers);
    let rows = canvas.curve(area, whole, cycles, |rows| {
        compute(rows, area, (columns, step), height);
    });
    if let Some(rows) = rows {
        draw(canvas, area, &rows, layers);
    }
}

/// Returns the area that the layers of a curve between two rows can reach, across its whole
/// width.
fn extent<const LAYERS: usize>(area: Area, rows: [i16; 2], layers: [Layer; LAYERS]) -> Area {
    let bottom = (area.y + area.height) * 16;
    let (mut upper, mut lower) = (i16::MAX, i16::MIN);
    for row in rows {
        for layer in layers {
            let ends = layer.ends([row; 3], bottom);
            (upper, lower) = (upper.min(ends.0), lower.max(ends.1));
        }
    }
    let (upper, lower) = (upper.div_euclid(16), lower.div_euclid(16) + 1);
    Area::new(area.x, upper, area.width, lower - upper)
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

/// Draws the layers of a curve above each other.
fn draw<const LAYERS: usize>(
    canvas: &mut Canvas<'_>,
    area: Area,
    rows: &Rows,
    layers: [Layer; LAYERS],
) {
    let columns = canvas.columns_of(area.x..area.x + area.width);
    let first = usize::from((columns.start - area.x).unsigned_abs());
    let near = rows.get(first..).unwrap_or_default();
    let near = near.get(..columns.len() + 2).unwrap_or(near);
    let ends = near
        .iter()
        .fold([i16::MAX, i16::MIN], |[upper, lower], row| {
            [upper.min(*row), lower.max(*row)]
        });
    let drawn = Area::new(
        columns.start,
        area.y,
        columns.end - columns.start,
        area.height,
    );
    let bottom = (area.y + area.height) * 16;
    let lines = near.windows(3).map(|near| {
        let near = near.first_chunk().copied().unwrap_or([bottom; 3]);
        layers.map(|layer| layer.ends(near, bottom))
    });
    canvas.lines(
        extent(drawn, ends, layers),
        layers.map(Layer::colour),
        lines,
    );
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
