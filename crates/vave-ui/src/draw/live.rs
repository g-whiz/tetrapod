//! Pictures that follow the values as the modulators move them.
//!
//! A value that moves too fast for the display has no place there. Its picture is then the area
//! that the curve crosses, which stands still.

use vave_engine::SHOWN_PARAMETERS;
use vave_mod::{Norm, Place};
use vave_seq::TrackIndex;

use super::plot::{PLACE_CYCLES, THIN_LINE, dear_curve};
use crate::{
    Effect, Session, SynthesizerSound,
    canvas::{Area, Canvas, Colour, Layer},
    live::Moved,
};

/// The values of a picture, each of which a modulator can move.
pub(super) trait Movable: Clone {
    /// Returns the same values with another one, from 0 to 1.
    fn moved(self, number: u8, place: f32) -> Self;
}

impl Movable for Effect {
    fn moved(self, number: u8, place: f32) -> Self {
        self.with(number, stored(place))
    }
}

impl Movable for SynthesizerSound {
    fn moved(self, number: u8, place: f32) -> Self {
        self.with(number, stored(place))
    }
}

/// Returns a place from 0 to 1 as a patch stores it.
pub(super) fn stored(place: f32) -> Norm {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the limited place gives a number that fits"
    )]
    let steps = (place.clamp(0.0, 1.0) * f32::from(Norm::ONE.steps())) as u16;
    Norm::saturating(steps)
}

/// The values of a picture as the modulators have moved them.
pub(super) struct Live<T> {
    values: T,
    /// The numbers of the values that move too fast for the display, each with both ends of its
    /// way.
    ways: [Option<(u8, f32, f32)>; SHOWN_PARAMETERS],
}

/// The curves that stand for the whole way of the values, as parts of this way.
const PARTS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
/// The number of these curves.
pub(super) const CURVES: usize = PARTS.len();

impl<T: Movable> Live<T> {
    /// Moves the values of a module as the screen shows them at present.
    pub(super) fn new(session: &Session, track: TrackIndex, place: Place, values: T) -> Self {
        let mut live = Self {
            values,
            ways: [None; SHOWN_PARAMETERS],
        };
        let modulators = session.modulation().track(track);
        for (way, (destination, moved)) in live.ways.iter_mut().zip(session.live.moves(track)) {
            if destination.place != place {
                continue;
            }
            match moved {
                Moved::At(place) => {
                    live.values = live.values.clone().moved(destination.number, place);
                }
                Moved::Blurred => {
                    let parameter = session.parameter(track, destination);
                    let base = parameter.map_or(0.0, |(_, stored)| stored.to_f32());
                    let (low, high) = modulators.reach(destination).unwrap_or_default();
                    let [low, high] = [low, high].map(|end| (base + end).clamp(0.0, 1.0));
                    *way = Some((destination.number, low, high));
                }
            }
        }
        live
    }

    /// Returns the values with each fast one at the same part of its way, from 0 to 1.
    fn at(&self, part: f32) -> T {
        let ways = self.ways.iter().flatten();
        ways.fold(self.values.clone(), |values, (number, low, high)| {
            values.moved(*number, low + part * (high - low))
        })
    }

    /// Returns the values with each fast one in the middle of its way.
    pub(super) fn middle(&self) -> T {
        self.at(0.5)
    }

    /// Returns the values with each fast one at the lower end of its way.
    pub(super) fn lowest(&self) -> T {
        self.at(0.0)
    }

    /// Returns the values with each fast one at the upper end of its way.
    pub(super) fn highest(&self) -> T {
        self.at(1.0)
    }

    /// Returns the values at places along the whole way of the fast ones.
    pub(super) fn along(&self) -> [T; CURVES] {
        PARTS.map(|part| self.at(part))
    }

    /// Returns whether one of the values with these numbers is too fast for the display.
    pub(super) fn is_fast(&self, numbers: &[u8]) -> bool {
        let mut ways = self.ways.iter().flatten();
        ways.any(|(number, ..)| numbers.contains(number))
    }
}

/// Where and how a curve is drawn.
pub(super) struct Plot<'a> {
    pub(super) area: Area,
    /// The columns from one computed place to the next.
    pub(super) step: usize,
    pub(super) layers: &'a [Layer],
    /// The colour behind the curve, or `None` if the curve lies over other shapes. Only the
    /// edges of what a fast curve crosses are drawn there.
    pub(super) ground: Option<Colour>,
    /// The numbers of the values that change the curve.
    pub(super) numbers: &'a [u8],
}

/// Returns the colour of the area that a fast curve crosses.
pub(super) fn crossed(colour: Colour, back: Colour) -> Colour {
    back.mixed(colour, 150)
}

/// Draws a curve that follows its values. `height` returns the height at each place for some
/// values, both from 0 to 1.
pub(super) fn live_curve<T: Movable, H: FnMut(f32) -> f32>(
    canvas: &mut Canvas<'_>,
    live: &Live<T>,
    plot: &Plot<'_>,
    height: impl Fn(&T) -> H,
) {
    if live.is_fast(plot.numbers) {
        swept(canvas, plot, || {
            let mut heights = live.along().map(|values| height(&values));
            move |place| {
                let heights = heights.iter_mut().map(|height| height(place));
                heights.fold((1.0, 0.0), widened)
            }
        });
        return;
    }
    let mut known = None;
    let height = |place| known.get_or_insert_with(|| height(&live.middle()))(place);
    let effort = (plot.step, PLACE_CYCLES);
    dear_curve(canvas, plot.area, effort, plot.layers, height);
}

/// Returns a range that also holds a height.
pub(super) fn widened((low, high): (f32, f32), height: f32) -> (f32, f32) {
    (height.min(low), height.max(high))
}

/// Draws what a fast curve crosses. `begin` returns the function that gives the lowest and the
/// highest place of the curve. It is only called when a curve is computed.
pub(super) fn swept<R: FnMut(f32) -> (f32, f32)>(
    canvas: &mut Canvas<'_>,
    plot: &Plot<'_>,
    begin: impl Fn() -> R,
) {
    let effort = (plot.step.max(4), 5 * PLACE_CYCLES);
    let mut draw = |layers: &[Layer], is_upper: bool| {
        let mut range = None;
        dear_curve(canvas, plot.area, effort, layers, |place| {
            let (low, high) = range.get_or_insert_with(&begin)(place);
            if is_upper { high } else { low }
        });
    };
    let line = plot.layers.iter().find_map(|layer| match *layer {
        Layer::Line(_, colour) => Some(colour),
        _ => None,
    });
    let area = plot.layers.iter().find_map(|layer| match *layer {
        Layer::Below(colour) | Layer::BothSides(colour) => Some(colour),
        _ => None,
    });
    let has_reflection = plot
        .layers
        .iter()
        .any(|layer| matches!(layer, Layer::BothSides(_)));
    let Some((ground, colour)) = plot.ground.zip(line.or(area)) else {
        draw(plot.layers, true);
        draw(plot.layers, false);
        return;
    };
    let way = crossed(colour, ground);
    if has_reflection {
        draw(&[Layer::BothSides(way)], true);
        draw(&[Layer::BothSides(colour)], false);
        return;
    }
    draw(&[Layer::Below(way)], true);
    match (area, line) {
        (Some(area), _) => draw(&[Layer::Below(ground), Layer::Below(area)], false),
        // The line stays where the values do not move the curve.
        (None, Some(colour)) => {
            let edge = Layer::Line(THIN_LINE, colour);
            draw(&[Layer::Below(ground), edge], false);
            draw(&[edge], true);
        }
        (None, None) => draw(&[Layer::Below(ground)], false),
    }
}
