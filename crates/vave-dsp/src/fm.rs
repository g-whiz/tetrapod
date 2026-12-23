//! An FM pair, in which one sine, the modulator, moves the phase of another, the
//! carrier, and its parameters.
//!
//! [`Frequency`] sets the pitch of the carrier.

use core::f32::consts::TAU;

use crate::{Frequency, oscillator::increment, parameter::parameter, sine};

const RAMP_SAMPLES: u8 = 32;

parameter! {
    /// The frequency of the modulator divided by that of the carrier, from 0.125
    /// to 16.
    ///
    /// A whole number gives a harmonic sound.
    Ratio as value from 0.125 to 16.0
}

parameter! {
    /// The largest phase shift of the carrier, from 0 to 10 radians.
    ///
    /// A higher value gives a brighter sound, and at 0 the carrier is a pure sine.
    Index as radians from 0.0 to 10.0
}

parameter! {
    /// The largest phase shift of the modulator by its own output, from 0 to 1
    /// radian.
    Feedback as radians from 0.0 to 1.0
}

/// The phase shifts in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Depths {
    index: f32,
    feedback: f32,
}

/// A source of two sines, of which only the carrier is heard.
///
/// The modulator adds pairs of tones around the carrier, at distances that are
/// multiples of its own frequency. The feedback gives the modulator overtones and
/// so makes the sound brighter. A tone above half the sample rate comes back as a
/// false one, so a high pitch needs a low [`Index`].
///
/// # Examples
///
/// ```
/// use vave_dsp::{Frequency, fm::{Feedback, FmPair, Index, Ratio}};
///
/// let (pitch, ratio) = (Frequency::new(220.0)?, Ratio::new(2.0)?);
/// let feedback = Feedback::new(0.0)?;
/// let mut pair = FmPair::new(pitch, ratio, Index::new(5.0)?, feedback);
/// let mut block = [0.0; 128];
/// pair.render(&mut block);
///
/// pair.set(pitch, ratio, Index::new(1.0)?, feedback);
/// pair.render(&mut block);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FmPair {
    carrier: u32,
    carrier_increment: u32,
    modulator: u32,
    modulator_increment: u32,
    last: f32,
    depths: Depths,
    target: Depths,
    ramp_left: u8,
}

impl FmPair {
    /// Creates a pair whose sines both start at phase 0.
    ///
    /// The modulator runs at 20,000 Hz at most, also where `frequency` times
    /// `ratio` is higher.
    #[must_use]
    pub fn new(frequency: Frequency, ratio: Ratio, index: Index, feedback: Feedback) -> Self {
        let depths = Depths {
            index: index.radians(),
            feedback: feedback.radians(),
        };
        Self {
            carrier: 0,
            carrier_increment: increment(frequency.hertz()),
            modulator: 0,
            modulator_increment: modulator_increment(frequency, ratio),
            last: 0.0,
            depths,
            target: depths,
            ramp_left: 0,
        }
    }

    /// Changes the parameters from the next sample on and keeps both phases.
    ///
    /// The frequencies change at once. A new `index` or `feedback` is reached in a
    /// straight line over 32 samples, because a sudden phase shift would click.
    /// The function is safe to call in the audio path, also for each sample.
    pub fn set(&mut self, frequency: Frequency, ratio: Ratio, index: Index, feedback: Feedback) {
        self.carrier_increment = increment(frequency.hertz());
        self.modulator_increment = modulator_increment(frequency, ratio);
        let target = Depths {
            index: index.radians(),
            feedback: feedback.radians(),
        };
        if target != self.target {
            self.target = target;
            self.ramp_left = RAMP_SAMPLES;
        }
    }

    /// Writes the next samples over `output`.
    ///
    /// The function is safe to call in the audio path.
    pub fn render(&mut self, output: &mut [f32]) {
        for sample in output {
            self.advance_ramp();
            let shift = to_phase(self.depths.feedback * self.last);
            self.last = sine(self.modulator.wrapping_add(shift));
            let shift = to_phase(self.depths.index * self.last);
            *sample = sine(self.carrier.wrapping_add(shift));
            self.modulator = self.modulator.wrapping_add(self.modulator_increment);
            self.carrier = self.carrier.wrapping_add(self.carrier_increment);
        }
    }

    fn advance_ramp(&mut self) {
        match self.ramp_left {
            0 => return,
            1 => self.depths = self.target,
            left => {
                let part = 1.0 / f32::from(left);
                self.depths.index += (self.target.index - self.depths.index) * part;
                self.depths.feedback += (self.target.feedback - self.depths.feedback) * part;
            }
        }
        self.ramp_left -= 1;
    }
}

fn modulator_increment(frequency: Frequency, ratio: Ratio) -> u32 {
    increment((frequency.hertz() * ratio.value()).min(Frequency::MAX.hertz()))
}

/// Turns an angle of up to 50 radians into a phase, in steps of a turn divided by 2
/// to the power of 28.
#[expect(
    clippy::cast_possible_truncation,
    reason = "50 radians are 8 turns, which stay below 2 to the power of 31"
)]
fn to_phase(radians: f32) -> u32 {
    ((radians * (268_435_456.0 / TAU)) as i32).cast_unsigned() << 4
}
