//! Filters: one with a choice of seven responses, and two whose response is fixed.

use core::f32::consts::PI;

mod fixed;
mod responses;

use crate::{SAMPLE_RATE, parameter::parameter, tan};

pub use fixed::{BandPass, FixedFilter, HighPass};
pub use responses::{Filter, Response};

parameter! {
    /// The frequency at which a filter starts to act, from 20 to 20,000 Hz.
    Cutoff as hertz from 20.0 to 20_000.0
}

parameter! {
    /// The quality factor Q of a filter, from 0.5 to 40, without a unit.
    ///
    /// At 0.5 the filter does not ring. A high value emphasizes the frequencies
    /// around the cutoff, where the low-pass and the high-pass gain is Q.
    Resonance as value from 0.5 to 40.0
}

struct Coefficients {
    angle: f32,
    damping: f32,
    first: f32,
    second: f32,
}

impl Coefficients {
    fn new([angle, damping]: [f32; 2]) -> Self {
        let first = 1.0 / (1.0 + angle * (angle + damping));
        Self {
            angle,
            damping,
            first,
            second: angle * first,
        }
    }

    /// Filters `samples` of one channel, whose states are those of the band-pass
    /// and of the low-pass. `mix` makes the output from the input, the low-pass, and
    /// the band-pass.
    #[inline]
    fn filter(
        &self,
        samples: &mut [f32],
        states: &mut [f32; 2],
        mut mix: impl FnMut(f32, f32, f32) -> f32,
    ) {
        let (groups, rest) = samples.as_chunks_mut::<4>();
        for [first, second, third, fourth] in groups {
            self.advance(first, states, &mut mix);
            self.advance(second, states, &mut mix);
            self.advance(third, states, &mut mix);
            self.advance(fourth, states, &mut mix);
        }
        for sample in rest {
            self.advance(sample, states, &mut mix);
        }
    }

    #[inline]
    fn advance(
        &self,
        sample: &mut f32,
        states: &mut [f32; 2],
        mut mix: impl FnMut(f32, f32, f32) -> f32,
    ) {
        let [low, band] = self.step(*sample, states);
        *sample = mix(*sample, low, band);
    }

    /// Moves the states by one frame and returns the low-pass and the band-pass.
    #[inline]
    fn step(&self, sample: f32, [band_state, low_state]: &mut [f32; 2]) -> [f32; 2] {
        let band = self.first * *band_state + self.second * (sample - *low_state);
        let low = *low_state + self.angle * band;
        *band_state = 2.0 * band - *band_state;
        *low_state = 2.0 * low - *low_state;
        [low, self.damping * band]
    }
}

fn shape(cutoff: Cutoff, resonance: Resonance) -> [f32; 2] {
    let angle = tan(PI * cutoff.hertz() / SAMPLE_RATE);
    [angle, 1.0 / resonance.value()]
}
