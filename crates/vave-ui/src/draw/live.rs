//! Pictures that follow the values as the modulators move them.
//!
//! A value that moves too fast for the display has no place there. Its picture is then the area
//! that the curve crosses, which stands still.

use core::slice;

use vave_engine::SHOWN_PARAMETERS;
use vave_mod::Place;
use vave_seq::TrackIndex;

use super::plot::{Drawing, Pass, THIN_LINE};
use crate::{
    Effect, Session, SynthesizerSound,
    canvas::{Area, Canvas, Colour, Layer},
    live::{Moved, stored},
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

/// The columns between the computed places of what a detailed curve crosses. Smooth curves
/// have them further apart, because five of them take too long for one step of a picture.
const FAST_STEP: usize = 4;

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
    if !is_fast {
        return Drawing::new(plot.area, plot.step, passes);
    }
    let step = if plot.step == 1 {
        FAST_STEP
    } else {
        FAST_STEP + 2
    };
    Drawing::new(plot.area, step, passes).fast()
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

/// Draws what a fast curve crosses. `range` returns the lowest and the highest place of the
/// curve. It is only called when a curve is computed, and more than once for each place.
pub(super) fn swept(
    canvas: &mut Canvas<'_>,
    plot: &Plot<'_>,
    mut range: impl FnMut(f32) -> (f32, f32),
) {
    let mut drawing = Drawing::new(plot.area, FAST_STEP, passes(plot, true)).fast();
    while drawing.next_pass(canvas) {
        while let Some(place) = drawing.place() {
            drawing.set(range(place));
        }
    }
}

/// Returns what is drawn of a curve, from the back to the front.
///
/// Without a filled layer, the line of a fast curve stays only where the values do not move
/// the curve.
#[inline(never)]
fn passes(plot: &Plot<'_>, is_fast: bool) -> [Option<Pass>; 3] {
    let upper = |layers: &[Layer]| Pass::new(layers, true);
    let lower = |layers: &[Layer]| Pass::new(layers, false);
    if !is_fast {
        return [lower(plot.layers), None, None];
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
        return [upper(front), lower(front), None];
    };
    let way = crossed(colour, ground);
    if has_reflection {
        let edges = [way, colour].map(Layer::BothSides);
        return [upper(&edges[..1]), lower(&edges[1..]), None];
    }
    let way = upper(&[Layer::Below(way)]);
    let ground = Layer::Below(ground);
    let edge = Layer::Line(THIN_LINE, colour);
    match area {
        Some(area) => [way, lower(&[ground, Layer::Below(area)]), None],
        None => [way, lower(&[ground, edge]), upper(&[edge])],
    }
}
