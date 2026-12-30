//! Pictures that follow the values as the modulators move them.
//!
//! A value that moves too fast for the display has no place there. Its picture is then the area
//! that the curve crosses, which stands still.

use core::slice;

use vave_engine::SHOWN_PARAMETERS;
use vave_mod::Place;
use vave_seq::TrackIndex;

use super::plot::{PLACE_CYCLES, THIN_LINE, dear_curve};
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

/// The estimated cycles that a drawn pass of a fast curve takes beside its layers.
const STEEP: u32 = 10_000;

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
    let mut heights = None;
    let step = match (is_fast, plot.step) {
        (false, step) => step,
        (true, 1) => FAST_STEP,
        (true, _) => FAST_STEP + 2,
    };
    draw(canvas, plot, (is_fast, step), |place| {
        let begin = || {
            let parts = if is_fast {
                PARTS.map(Some)
            } else {
                [Some(0.5), None, None, None, None]
            };
            parts.map(|part| part.map(|part| begun(&height, &live.at(part))))
        };
        let heights = heights.get_or_insert_with(begin).iter_mut().flatten();
        let heights = heights.map(|height| height_at(height, place));
        heights.fold((1.0, 0.0), widened)
    });
}

/// Begins the curve for some values. The code of each picture is large, and this function and
/// the next one keep it to a single copy.
#[inline(never)]
fn begun<T, H>(height: &impl Fn(&T) -> H, values: &T) -> H {
    height(values)
}

#[inline(never)]
fn height_at(height: &mut impl FnMut(f32) -> f32, place: f32) -> f32 {
    height(place)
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
    range: impl FnMut(f32) -> (f32, f32),
) {
    draw(canvas, plot, (true, FAST_STEP), range);
}

/// Draws the passes of a curve. A fast one has steep edges in many layers, which take longer
/// than the canvas estimates, so its passes cost [`STEEP`] more.
fn draw(
    canvas: &mut Canvas<'_>,
    plot: &Plot<'_>,
    (is_fast, step): (bool, usize),
    mut range: impl FnMut(f32) -> (f32, f32),
) {
    let cycles = if is_fast {
        5 * PLACE_CYCLES
    } else {
        PLACE_CYCLES
    };
    for pass in passes(plot, is_fast).iter().flatten() {
        let left = canvas.cycles_left();
        dear_curve(canvas, plot.area, (step, cycles), pass.layers(), |place| {
            let (low, high) = range(place);
            if pass.is_upper { high } else { low }
        });
        if is_fast && canvas.cycles_left() < left {
            canvas.spend(STEEP);
        }
    }
}

/// The layers of one edge of the area that a curve crosses.
struct Pass {
    layers: [Layer; 2],
    count: usize,
    is_upper: bool,
}

impl Pass {
    /// Takes one or two layers, or returns `None` for none.
    fn new(layers: &[Layer], is_upper: bool) -> Option<Self> {
        let first = *layers.first()?;
        let second = layers.get(1).copied().unwrap_or(first);
        Some(Self {
            layers: [first, second],
            count: layers.len().min(2),
            is_upper,
        })
    }

    fn layers(&self) -> &[Layer] {
        self.layers.get(..self.count).unwrap_or(&self.layers)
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
