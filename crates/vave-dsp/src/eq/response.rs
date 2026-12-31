use core::f32::consts::PI;

use super::{Bell, EdgeType, Shelf, fourth_root, warped, widths};
use crate::{SAMPLE_RATE, log2, tan};

/// The level that an [`Eq`](super::Eq) at rest gives to each frequency, for a picture.
///
/// It follows from the numbers with which the equalizer filters.
///
/// # Examples
///
/// ```
/// use vave_dsp::eq::{BandFrequency, Bell, Gain, Quality, Response, Shelf};
///
/// let shelf = |hertz, gain| {
///     Ok::<_, vave_dsp::RangeError>(Shelf::new(BandFrequency::new(hertz)?, Gain::new(gain)?))
/// };
/// let flat = Bell::new(BandFrequency::new(500.0)?, Gain::new(0.0)?, Quality::new(1.0)?);
/// let response = Response::new(shelf(200.0, 6.0)?, flat, flat, shelf(8000.0, 0.0)?);
/// assert!((response.decibels(20.0) - 6.0).abs() < 0.01);
/// assert!(response.decibels(5000.0).abs() < 0.01);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Response {
    /// The inverse of the angle of each band.
    inverses: [f32; 4],
    /// The power beyond the frequency of the lowest and of the highest band.
    edges: [f32; 2],
    /// How often the square of the frequency is squared for the slope of these bands.
    edge_doublings: [Doublings; 2],
    /// The squares of both widths of each band in the middle.
    widths: [[f32; 2]; 2],
    /// Whether each band in the middle has 12 dB per octave.
    are_steep: [bool; 2],
}

/// The powers of the frequency in the response of a Butterworth filter.
#[derive(Clone, Copy, Debug)]
enum Doublings {
    /// The second one, for a filter with a single pole.
    None,
    /// The fourth one.
    One,
    /// The eighth one.
    Two,
}

impl Doublings {
    #[inline]
    fn apply(self, square: f32) -> f32 {
        let fourth = square * square;
        match self {
            Self::None => square,
            Self::One => fourth,
            Self::Two => fourth * fourth,
        }
    }
}

/// Returns the angle, the power, and the slope of the lowest or the highest band. A gain moves the
/// frequency of the filter by its fourth root, up or down as `shift` tells.
fn edge(shelf: Shelf, shift: fn(f32, f32) -> f32) -> (f32, f32, Doublings) {
    let angle = warped(shelf.frequency());
    let doublings = match shelf.edge_type() {
        EdgeType::Shelf => {
            let root = fourth_root(shelf.gain());
            let square = root * root;
            let fourth = square * square;
            return (shift(angle, root), fourth * fourth, Doublings::One);
        }
        EdgeType::Cut6 => Doublings::None,
        EdgeType::Cut12 => Doublings::One,
        EdgeType::Cut24 => Doublings::Two,
    };
    (angle, 0.0, doublings)
}

impl Response {
    /// Creates the response for the settings of [`Eq::new`](super::Eq::new).
    #[must_use]
    pub fn new(low: Shelf, first: Bell, second: Bell, high: Shelf) -> Self {
        let middle = [first, second];
        let (low, low_power, low_doublings) = edge(low, |angle, root| angle / root);
        let (high, high_power, high_doublings) = edge(high, |angle, root| angle * root);
        let [first, second] = middle.map(|bell| warped(bell.frequency()));
        Self {
            inverses: [low, first, second, high].map(|angle| 1.0 / angle),
            edges: [low_power, high_power],
            edge_doublings: [low_doublings, high_doublings],
            widths: middle.map(|bell| widths(bell).map(|width| width * width)),
            are_steep: middle.map(|bell| bell.middle_type().is_steep()),
        }
    }

    /// Returns the level at a frequency from 1 to 21,000 Hz. The level that a cut or a notch
    /// leaves is at least -120 dB.
    #[must_use]
    pub fn decibels(&self, hertz: f32) -> f32 {
        DOUBLED * log2(self.power(angle(hertz)))
    }

    /// Returns the lowest and the highest level of all these responses at a frequency from 1 to
    /// 21,000 Hz, or 0 dB twice if there is none.
    ///
    /// It takes far less time than a call of [`decibels`](Self::decibels) for each of them.
    #[must_use]
    pub fn range(responses: &[Self], hertz: f32) -> (f32, f32) {
        let angle = angle(hertz);
        let powers = responses.iter().map(|response| response.power(angle));
        let ends = powers.fold(None, |ends: Option<(f32, f32)>, power| {
            let (low, high) = ends.unwrap_or((power, power));
            Some((low.min(power), high.max(power)))
        });
        let (low, high) = ends.unwrap_or((1.0, 1.0));
        (DOUBLED * log2(low), DOUBLED * log2(high))
    }

    fn power(&self, angle: f32) -> f32 {
        let [low, first, second, high] = self.inverses.map(|inverse| {
            let ratio = angle * inverse;
            ratio * ratio
        });
        let [low_power, high_power] = self.edges;
        let [low_doublings, high_doublings] = self.edge_doublings;
        let (low, high) = (low_doublings.apply(low), high_doublings.apply(high));
        let mut power = (low_power + low) / (1.0 + low);
        power *= (1.0 + high_power * high) / (1.0 + high);
        let bands = [first, second].into_iter().zip(self.widths);
        for ((square, widths), is_steep) in bands.zip(self.are_steep) {
            let mut distance = (1.0 - square) * (1.0 - square);
            let mut widths = widths.map(|width| square * width);
            if is_steep {
                distance *= distance;
                widths = widths.map(|width| width * width);
            }
            let [boost, cut] = widths;
            power *= (distance + boost) / (distance + cut);
        }
        power.max(LEAST_POWER)
    }
}

/// The logarithm needs a power above 0.
const LEAST_POWER: f32 = 1e-12;

/// The decibels of a power that doubles.
const DOUBLED: f32 = 3.010_3;

fn angle(hertz: f32) -> f32 {
    tan(PI / SAMPLE_RATE * hertz)
}
