use vave_dsp::{exp2, square_root};

use crate::canvas::{Area, Canvas, Layer, POINTS, Rows};

/// The estimated cycles to join the places of a curve.
const JOIN_CYCLES: u32 = 8_000;
/// The estimated cycles to compute the height of a place. A curve that falls takes up to 750,
/// so two curves with many places do not share a step.
pub(super) const PLACE_CYCLES: u32 = 450;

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
    dear_curve(canvas, area, (step, PLACE_CYCLES), layers, height);
}

/// Draws a [`curve`] whose places take another number of cycles.
#[expect(clippy::cast_precision_loss, reason = "a plot has few columns")]
pub(super) fn dear_curve(
    canvas: &mut Canvas<'_>,
    area: Area,
    (step, place_cycles): (usize, u32),
    layers: &[Layer],
    height: impl FnMut(f32) -> f32,
) {
    let columns = usize::from(area.width.unsigned_abs()).min(POINTS - 2);
    let places = u32::try_from(columns / step).unwrap_or_default();
    let cycles = JOIN_CYCLES + place_cycles * places;
    canvas.curve(area, layers, cycles, |rows| {
        #[cfg(test)]
        tests::COMPUTED.set(tests::COMPUTED.get() + 1);
        let mut places = Places {
            area,
            columns,
            share: 1.0 / columns as f32,
            step,
            next: Some(0),
        };
        let mut height = height;
        while let Some((column, place)) = places.next() {
            places.set(rows, column, height(place));
        }
        join(rows, (columns, step));
    });
}

/// The places at which a curve is computed.
///
/// The flash holds this code and that of [`join`] once for all pictures.
struct Places {
    area: Area,
    columns: usize,
    /// The part of the width that a column takes.
    share: f32,
    step: usize,
    next: Option<usize>,
}

impl Places {
    /// Returns the next column, and its place from 0 to 1.
    #[expect(clippy::cast_precision_loss, reason = "a plot has few columns")]
    #[inline(never)]
    fn next(&mut self) -> Option<(usize, f32)> {
        let column = self.next?;
        self.next = (column < self.columns).then(|| (column + self.step).min(self.columns));
        Some((column, column as f32 * self.share))
    }

    /// Sets the row in a column from its height. The first entry belongs to the column before
    /// the area.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a height is limited to that of the display"
    )]
    #[inline(never)]
    fn set(&self, rows: &mut Rows, column: usize, height: f32) {
        let bottom = f32::from(self.area.y + self.area.height) * 16.0;
        let full = f32::from(self.area.height) * 16.0;
        if let Some(row) = rows.get_mut(column + 1) {
            *row = (bottom - height.clamp(0.0, 1.0) * full) as i16;
        }
    }
}

/// Joins the computed places with straight lines.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "a plot has few columns, and a row between two others fits"
)]
#[inline(never)]
fn join(rows: &mut Rows, (columns, step): (usize, usize)) {
    let mut column = 0;
    while column < columns {
        let count = step.min(columns - column);
        let ends = rows.get(column + 1).zip(rows.get(column + count + 1));
        let Some((&first, &end)) = ends else {
            break;
        };
        let slope = i32::from(end - first) * 0x1_0000 / count as i32;
        let mut way = 0;
        for row in rows.iter_mut().skip(column + 1).take(count) {
            *row = first + (way >> 16) as i16;
            way += slope;
        }
        column += count;
    }
    rows[0] = rows[1];
}

/// Returns how far a value that falls has still to go, from 1 to 0, after a part of its way
/// from 0 to 1. It falls fast at first.
pub(crate) fn fall(part: f32) -> f32 {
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

#[cfg(test)]
mod tests {
    extern crate std;

    use core::cell::Cell;

    use crate::{
        Button, Control, Event, Interface, Knob, Picture, Screen, Session, Time, fill_with_demo,
    };

    std::thread_local! {
        /// The number of curves that this thread has computed.
        pub(super) static COMPUTED: Cell<usize> = const { Cell::new(0) };
    }

    /// Returns how many curves a whole picture computes.
    fn computed(interface: &Interface, session: &Session) -> usize {
        let now = Time::from_millis(0);
        let mut picture = Picture::new();
        COMPUTED.set(0);
        let mut is_complete = false;
        while !is_complete {
            is_complete = picture.draw_next(
                interface.shown(session, now),
                |canvas| interface.draw(canvas, session, now),
                |_| {},
            );
        }
        COMPUTED.get()
    }

    #[test]
    fn a_whole_picture_computes_each_curve_once() {
        let now = Time::from_millis(0);
        let mut session = Session::new();
        fill_with_demo(&mut session).unwrap();
        let mut interface = Interface::new();
        let mut handle = |event| interface.handle(event, &mut session, now);
        handle(Event::Turn(Knob::Select, 3));
        handle(Event::Press(Control::Button(Button::Edit)));
        handle(Event::Release(Control::Button(Button::Edit)));
        assert_eq!(interface.screen(), Screen::Track);
        let cards = 1 + 1 + 1 + 4;
        assert_eq!(computed(&interface, &session), cards, "the pads");

        interface.handle(Event::Turn(Knob::Algorithm, 1), &mut session, now);
        assert_eq!(interface.screen(), Screen::Engines);
        let engines = 1 + 1 + 4 + 3;
        assert_eq!(computed(&interface, &session), engines, "the engines");
    }
}
