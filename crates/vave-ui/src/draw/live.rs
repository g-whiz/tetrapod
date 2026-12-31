//! Pictures that follow the values as the modulators move them.
//!
//! A value that moves too fast for the display has no place there. Its picture is then the area
//! that the curve crosses, which stands still.

use core::slice;

use vave_engine::SHOWN_PARAMETERS;
use vave_mod::Place;
use vave_seq::TrackIndex;

use super::plot::{Drawing, FAST, PLAIN, Pass, STEEP, THIN_LINE};
use crate::{
    Effect, Session, SynthesizerSound,
    canvas::{Area, Canvas, Colour, Layer},
    live::Moved,
    sound::norm,
};

/// The values of a picture, each of which a modulator can move.
pub(super) trait Movable: Clone {
    /// Moves a value to a place from 0 to 1.
    fn move_to(&mut self, number: u8, place: f32);
}

impl Movable for Effect {
    fn move_to(&mut self, number: u8, place: f32) {
        self.set(number, norm(place));
    }
}

impl Movable for SynthesizerSound {
    fn move_to(&mut self, number: u8, place: f32) {
        self.set(number, norm(place));
    }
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
        for (way, (destination, moved)) in live.ways.iter_mut().zip(session.live.moves(track)) {
            if destination.place != place {
                continue;
            }
            match moved {
                Moved::At(place) => {
                    live.values.move_to(destination.number, place);
                }
                Moved::Blurred => {
                    let ends = session.way(track, destination);
                    *way = ends.map(|(low, high)| (destination.number, low, high));
                }
            }
        }
        live
    }

    /// Returns the values with each fast one at the same part of its way, from 0 to 1.
    fn at(&self, part: f32) -> T {
        let mut values = self.values.clone();
        for (number, low, high) in self.ways.iter().flatten() {
            values.move_to(*number, low + part * (high - low));
        }
        values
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

/// The columns between the computed places of what a detailed curve crosses. Smooth curves
/// have them further apart, because five of them take too long for one step of a picture.
pub(super) const FAST_STEP: usize = 4;

/// Where and how a curve is drawn.
#[derive(Clone, Copy)]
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
    let is_fast = live.is_fast(plot.numbers);
    let mut drawing = begin(plot, is_fast);
    while drawing.next_pass(canvas) {
        let mut heights = begun(&height, live, is_fast);
        while let Some(place) = drawing.place() {
            drawing.set(range_at(&mut heights, place));
        }
    }
}

#[inline(never)]
fn begin(plot: &Plot<'_>, is_fast: bool) -> Drawing {
    let passes = passes(plot, is_fast);
    let (step, effort) = match (is_fast, plot.ground) {
        (false, Some(_)) => (plot.step, PLAIN),
        (false, None) => (plot.step, STEEP),
        (true, _) if plot.step == 1 => (FAST_STEP, FAST),
        (true, _) => (FAST_STEP + 2, FAST),
    };
    Drawing::new(plot.area, step, passes, effort)
}

/// Begins the curves along the way of the values, or one in the middle of it. The code of each
/// picture is large, and this function and the next one keep it to a single copy.
#[inline(never)]
fn begun<T: Movable, H>(
    height: &impl Fn(&T) -> H,
    live: &Live<T>,
    is_fast: bool,
) -> [Option<H>; CURVES] {
    let parts = if is_fast {
        PARTS.map(Some)
    } else {
        [Some(0.5), None, None, None, None]
    };
    parts.map(|part| part.map(|part| height(&live.at(part))))
}

/// Returns the lowest and the highest height at a place.
#[inline(never)]
fn range_at(heights: &mut [Option<impl FnMut(f32) -> f32>], place: f32) -> (f32, f32) {
    let heights = heights.iter_mut().flatten().map(|height| height(place));
    heights.fold((1.0, 0.0), widened)
}

/// Returns a range that also holds a height.
pub(super) fn widened((low, high): (f32, f32), height: f32) -> (f32, f32) {
    (height.min(low), height.max(high))
}

/// Draws what a fast curve crosses. `begin` returns the function that gives the lowest and the
/// highest place of the curve. It is only called when a curve is computed.
pub(super) fn swept<R: Fn(f32) -> (f32, f32)>(
    canvas: &mut Canvas<'_>,
    plot: &Plot<'_>,
    begin: impl Fn() -> R,
) {
    let mut drawing = Drawing::new(plot.area, FAST_STEP, passes(plot, true), FAST);
    let mut range = None;
    while drawing.next_pass(canvas) {
        let range = range.get_or_insert_with(&begin);
        while let Some(place) = drawing.place() {
            drawing.set(range(place));
        }
    }
}

/// Returns what is drawn of a curve, from the back to the front.
///
/// Each edge of what a fast curve crosses is computed once for all layers that follow it. The fill
/// up to the lower edge covers nothing of the line at the upper one that the line at the lower
/// one does not draw again.
#[inline(never)]
fn passes(plot: &Plot<'_>, is_fast: bool) -> [Option<Pass>; 2] {
    let upper = |layers: &[Layer]| Pass::new(layers, true);
    let lower = |layers: &[Layer]| Pass::new(layers, false);
    if !is_fast {
        return [lower(plot.layers), None];
    }
    let (mut area, mut line, mut has_reflection) = (None, None, false);
    for layer in plot.layers {
        match *layer {
            Layer::Line(_, colour) => line = Some(colour),
            Layer::Below(colour) => area = Some(colour),
            Layer::BothSides(colour) => {
                area = Some(colour);
                has_reflection = true;
            }
            _ => (),
        }
    }
    let Some((ground, colour)) = plot.ground.zip(line.or(area)) else {
        let front = plot.layers.last().map_or(&[][..], slice::from_ref);
        return [upper(front), lower(front)];
    };
    let way = crossed(colour, ground);
    if has_reflection {
        let edges = [way, colour].map(Layer::BothSides);
        return [upper(&edges[..1]), lower(&edges[1..])];
    }
    let way = Layer::Below(way);
    let ground = Layer::Below(ground);
    let edge = Layer::Line(THIN_LINE, colour);
    match area {
        Some(area) => [upper(&[way]), lower(&[ground, Layer::Below(area)])],
        None => [upper(&[way, edge]), lower(&[ground, edge])],
    }
}
