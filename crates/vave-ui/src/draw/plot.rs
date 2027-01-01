use vave_dsp::{exp2, square_root};

use crate::canvas::{Area, Canvas, Layer, POINTS, Rows};

/// The estimated cycles to join the places of a curve.
const JOIN_CYCLES: u32 = 8_000;
/// The estimated cycles to compute the height of a place. A curve that falls takes up to 750,
/// so two curves with many places do not share a step.
const PLACE_CYCLES: u32 = 450;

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
    let passes = [Pass::new(layers, false), None];
    let mut drawing = Drawing::new(area, step, passes, PLAIN);
    let mut height = height;
    while drawing.next_pass(canvas) {
        while let Some(place) = drawing.place() {
            let height = height(place);
            drawing.set((height, height));
        }
    }
}

/// The layers of one edge of the area that a curve crosses.
pub(super) struct Pass {
    layers: [Layer; 2],
    /// Whether the second layer counts.
    has_second: bool,
    is_upper: bool,
}

impl Pass {
    /// Takes one or two layers, or returns `None` for none.
    pub(super) fn new(layers: &[Layer], is_upper: bool) -> Option<Self> {
        let [first, others @ ..] = layers else {
            return None;
        };
        let second = others.first();
        Some(Self {
            layers: [*first, *second.unwrap_or(first)],
            has_second: second.is_some(),
            is_upper,
        })
    }

    fn layers(&self) -> &[Layer] {
        if self.has_second {
            &self.layers
        } else {
            &self.layers[..1]
        }
    }
}

/// The work on the curves of a picture, one after the other.
///
/// Each picture has a loop of its own that computes the heights. Everything that the pictures
/// have in common is here, so that the flash holds it once.
pub(super) struct Drawing {
    area: Area,
    passes: [Option<Pass>; 2],
    pass: usize,
    effort: Effort,
    columns: usize,
    /// The part of the width that a column takes.
    share: f32,
    step: usize,
    column: Option<usize>,
    /// The rows of the pass that is computed, if one is.
    rows: Rows,
    is_computing: bool,
}

/// The estimated cycles of a place, and those that a pass takes beside its layers, for a search and
/// for a drawing.
pub(super) type Effort = (u32, (u32, u32));

/// A curve on a ground of its own.
pub(super) const PLAIN: Effort = (PLACE_CYCLES, (0, 0));
/// Steep lines in several layers take longer than the canvas estimates.
pub(super) const STEEP: Effort = (PLACE_CYCLES, (10_000, 10_000));
/// A strip with the line of an equalizer also draws bars over its whole width, and fills a step.
pub(super) const OVER_BARS: Effort = (PLACE_CYCLES, (0, 40_000));
/// The edge of what a fast curve crosses is steep too, and its places take longer.
pub(super) const FAST: Effort = (5 * PLACE_CYCLES, (10_000, 10_000));

impl Drawing {
    /// Begins to draw one curve in some passes. Its places are `step` columns apart.
    #[expect(clippy::cast_precision_loss, reason = "a plot has few columns")]
    #[inline(never)]
    pub(super) fn new(area: Area, step: usize, passes: [Option<Pass>; 2], effort: Effort) -> Self {
        let columns = usize::from(area.width.unsigned_abs()).min(POINTS - 2);
        Self {
            area,
            passes,
            pass: 0,
            effort,
            columns,
            share: 1.0 / columns as f32,
            step,
            column: None,
            rows: [0; POINTS],
            is_computing: false,
        }
    }

    /// Ends the pass that was computed, and returns whether the places of another one are to be
    /// computed.
    #[inline(never)]
    pub(super) fn next_pass(&mut self, canvas: &mut Canvas<'_>) -> bool {
        let places = u32::try_from(self.columns / self.step).unwrap_or_default();
        let (of_place, extra) = self.effort;
        let cycles = JOIN_CYCLES + of_place * places;
        self.column = Some(0);
        if self.is_computing {
            join(&mut self.rows, (self.columns, self.step));
            if let Some(pass) = self.pass() {
                canvas.end_curve(self.area, &self.rows, pass.layers(), cycles);
                canvas.spend_either(extra);
            }
            self.pass += 1;
            self.is_computing = false;
        }
        while let Some(pass) = self.pass() {
            let left = canvas.cycles_left();
            if canvas.begin_curve(self.area, pass.layers(), cycles) {
                #[cfg(test)]
                tests::COMPUTED.set(tests::COMPUTED.get() + 1);
                self.is_computing = true;
                return true;
            }
            if canvas.cycles_left() < left {
                canvas.spend_either(extra);
            }
            self.pass += 1;
        }
        false
    }

    fn pass(&self) -> Option<&Pass> {
        self.passes.get(self.pass)?.as_ref()
    }

    /// Returns the place whose height comes next, from 0 to 1.
    #[expect(clippy::cast_precision_loss, reason = "a plot has few columns")]
    #[inline(never)]
    pub(super) fn place(&self) -> Option<f32> {
        self.column.map(|column| column as f32 * self.share)
    }

    /// Takes the lowest and the highest height at the [`place`](Self::place), and goes on to
    /// the next one.
    ///
    /// The first entry of the rows belongs to the column before the area.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a height is limited to that of the display"
    )]
    #[inline(never)]
    pub(super) fn set(&mut self, (low, high): (f32, f32)) {
        let Some(column) = self.column else {
            return;
        };
        self.column = (column < self.columns).then(|| (column + self.step).min(self.columns));
        let bottom = f32::from(self.area.y + self.area.height) * 16.0;
        let full = f32::from(self.area.height) * 16.0;
        let is_upper = self.pass().is_some_and(|pass| pass.is_upper);
        let height = if is_upper { high } else { low };
        if let Some(row) = self.rows.get_mut(column + 1) {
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
    extern crate alloc;
    extern crate std;

    use core::cell::Cell;

    use crate::{
        Button, Control, Event, Interface, Knob, Picture, Screen, Session, Time, fill_with_demo,
        live::Moved,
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

    #[test]
    fn a_whole_picture_with_fast_values_computes_each_edge_once() {
        let mut session = Session::new();
        fill_with_demo(&mut session).unwrap();
        let mut interface = Interface::new();
        let edit = Control::Button(Button::Edit);
        let lfo = Control::Button(Button::Lfo);
        let mut events = alloc::vec![
            Event::Turn(Knob::Select, 3),
            Event::Press(edit),
            Event::Release(edit),
            Event::Press(lfo),
        ];
        let knobs = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
        events.extend(knobs.map(|knob| Event::Turn(knob, 30)));
        events.push(Event::Release(lfo));
        for event in events {
            interface.handle(event, &mut session, Time::from_millis(0));
        }
        interface.advance(&mut session, Time::from_millis(0));
        let track = interface.track();
        for block in 0..200_u16 {
            session.live.next_block();
            let value = if block / 10 % 2 == 0 { 0.02 } else { 2_000.0 };
            session.set_shown_values(track, [Some(value); 4]);
        }
        session.sample_values();
        let moves: alloc::vec::Vec<_> = session.live.moves(track).collect();
        assert_eq!(moves.len(), 4);
        assert!(moves.iter().all(|(_, moved)| *moved == Moved::Blurred));
        let voices = 4;
        let edges = 2 + 2 + 2 + voices;
        assert_eq!(computed(&interface, &session), edges);
    }
}
