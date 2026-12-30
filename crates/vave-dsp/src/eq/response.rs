use core::f32::consts::PI;

use super::{Peak, Shape, Shelf, shape};
use crate::{SAMPLE_RATE, log2, tan};

/// The level that an [`Eq`](super::Eq) at rest gives to each frequency, for a picture.
///
/// It follows from the numbers with which the equalizer filters.
///
/// # Examples
///
/// ```
/// use vave_dsp::eq::{BandFrequency, Gain, Peak, Quality, Response, Shelf};
///
/// let shelf = |hertz, gain| {
///     Ok::<_, vave_dsp::RangeError>(Shelf::new(BandFrequency::new(hertz)?, Gain::new(gain)?))
/// };
/// let flat = Peak::new(BandFrequency::new(500.0)?, Gain::new(0.0)?, Quality::new(1.0)?);
/// let response = Response::new(shelf(200.0, 6.0)?, flat, flat, shelf(8000.0, 0.0)?);
/// assert!((response.decibels(20.0) - 6.0).abs() < 0.01);
/// assert!(response.decibels(5000.0).abs() < 0.01);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Response {
    /// The inverse of the angle of each band.
    inverses: [f32; 4],
    /// The power far from the frequency of the low and of the high shelf.
    shelves: [f32; 2],
    /// The squares of both widths of each peak.
    widths: [[f32; 2]; 2],
}

impl Response {
    /// Creates the response for the settings of [`Eq::new`](super::Eq::new).
    #[must_use]
    pub fn new(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Self {
        let [
            low,
            low_gain,
            first,
            first_boost,
            first_cut,
            second,
            second_boost,
            second_cut,
            high,
            high_gain,
        ]: Shape = shape(low, first, second, high);
        let fourth = |root: f32| root * root * (root * root);
        Self {
            inverses: [low, first, second, high].map(|angle| 1.0 / angle),
            shelves: [low_gain, high_gain].map(fourth),
            widths: [[first_boost, first_cut], [second_boost, second_cut]]
                .map(|widths| widths.map(|width| width * width)),
        }
    }

    /// Returns the level at a frequency from 1 to 21,000 Hz.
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
        let [low_power, high_power] = self.shelves;
        let (low, high) = (low * low, high * high);
        let mut power = (low_power + low) / (1.0 + low);
        power *= (1.0 + high_power * high) / (1.0 + high);
        for (square, [boost, cut]) in [first, second].into_iter().zip(self.widths) {
            let distance = (1.0 - square) * (1.0 - square);
            power *= (distance + square * boost) / (distance + square * cut);
        }
        power
    }
}

/// The decibels of a power that doubles.
const DOUBLED: f32 = 3.010_3;

fn angle(hertz: f32) -> f32 {
    tan(PI / SAMPLE_RATE * hertz)
}
