//! A state-variable filter, which computes a low-pass, a band-pass, and a
//! high-pass output of the second order at once.

use core::{array, f32::consts::PI};

use crate::{SAMPLE_RATE, parameter::parameter, tan};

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

/// The output that a filter gives.
#[expect(
    clippy::exhaustive_enums,
    reason = "the structure of the filter has exactly these outputs"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The frequencies below the cutoff.
    Low,
    /// The frequencies around the cutoff, with a gain of 1 at the cutoff itself.
    Band,
    /// The frequencies above the cutoff.
    High,
}

/// The number of frames over which a filter moves to new parameters.
const RAMP_FRAMES: u8 = 32;

/// A stereo filter of the second order, with 12 dB per octave on each side that
/// it attenuates.
///
/// It integrates with the trapezoidal rule. The gain at the cutoff is therefore
/// exact, and the frequencies above it are pressed together towards half the
/// [sample rate](SAMPLE_RATE), where the low-pass and the band-pass reach zero.
/// The filter stays stable while its parameters move, however fast.
///
/// # Examples
///
/// ```
/// use vave_dsp::filter::{Cutoff, Filter, Output, Resonance};
///
/// let (cutoff, resonance) = (Cutoff::new(1000.0)?, Resonance::new(0.7)?);
/// let mut filter = Filter::new(Output::Low, cutoff, resonance);
/// let (mut left, mut right) = ([1.0; 128], [0.0; 128]);
/// filter.process(&mut left, &mut right);
/// assert!(left[0] < 0.01 && left[127] > 0.95);
/// assert_eq!(right, [0.0; 128]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Filter {
    target: [f32; 4],
    step: [f32; 4],
    states: [[f32; 2]; 2],
    remaining: u8,
}

impl Filter {
    /// Creates a filter at rest.
    #[must_use]
    pub fn new(output: Output, cutoff: Cutoff, resonance: Resonance) -> Self {
        Self {
            target: settings(output, cutoff, resonance),
            step: [0.0; 4],
            states: [[0.0; 2]; 2],
            remaining: 0,
        }
    }

    /// Changes the parameters and keeps the sound that is in the filter.
    ///
    /// The filter moves to them in a straight line over the next 32 frames, so
    /// that the change does not click. A change of the output fades from one to
    /// the other. The function is safe to call in the audio path.
    pub fn set(&mut self, output: Output, cutoff: Cutoff, resonance: Resonance) {
        let current = self.current();
        self.target = settings(output, cutoff, resonance);
        self.step =
            array::from_fn(|place| (self.target[place] - current[place]) / f32::from(RAMP_FRAMES));
        self.remaining = RAMP_FRAMES;
    }

    /// Filters one slice of each channel in place.
    ///
    /// The slices have the same length, and the frames that only one of them has
    /// stay as they are. The samples have to be finite. The function is safe to
    /// call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.iter_mut().zip(right) {
            self.remaining = self.remaining.saturating_sub(1);
            let [angle, damping, low, high] = self.current();
            let first = 1.0 / (1.0 + angle * (angle + damping));
            let second = angle * first;
            let third = angle * second;
            for (sample, [band_state, low_state]) in [left, right].into_iter().zip(&mut self.states)
            {
                let rest = *sample - *low_state;
                let band = first * *band_state + second * rest;
                let below = *low_state + second * *band_state + third * rest;
                *band_state = 2.0 * band - *band_state;
                *low_state = 2.0 * below - *low_state;
                let around = damping * band;
                let above = *sample - around - below;
                *sample = low * below + high * above + (1.0 - low - high) * around;
            }
        }
    }

    fn current(&self) -> [f32; 4] {
        array::from_fn(|place| self.target[place] - self.step[place] * f32::from(self.remaining))
    }
}

/// Returns the tangent of half the angle that the cutoff turns in one sample, the
/// damping 1/Q, and the shares of the low-pass and of the high-pass in the output.
fn settings(output: Output, cutoff: Cutoff, resonance: Resonance) -> [f32; 4] {
    let (low, high) = match output {
        Output::Low => (1.0, 0.0),
        Output::Band => (0.0, 0.0),
        Output::High => (0.0, 1.0),
    };
    let angle = tan(PI * cutoff.hertz() / SAMPLE_RATE);
    [angle, 1.0 / resonance.value(), low, high]
}
