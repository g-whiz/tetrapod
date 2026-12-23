//! An oscillator with a saw and a pulse, and its parameters.
//!
//! [`Frequency`] sets the pitch.

use crate::{Frequency, SAMPLE_RATE, parameter::parameter};

const TURN: f32 = 4_294_967_296.0;

parameter! {
    /// The part of a cycle for which a pulse is high, from 0.05 to 0.95.
    ///
    /// A value of 0.5 gives a square.
    Width as value from 0.05 to 0.95
}

/// The waveform of an oscillator.
#[expect(
    clippy::exhaustive_enums,
    reason = "a new shape has to be handled wherever a shape is chosen"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A line that rises from -1 to 1 in each cycle.
    Saw,
    /// A value of 1 for the part [`Width`] of each cycle, and of -1 for the rest.
    Pulse(Width),
}

impl Shape {
    fn value(self, phase: u32) -> f32 {
        match self {
            Self::Saw => saw(phase),
            Self::Pulse(width) => pulse(phase, to_phase(width.value())),
        }
    }
}

/// A source of a saw or a pulse with little aliasing.
///
/// Aliasing is the false tones that appear when a waveform holds frequencies
/// above half the sample rate. A plain step holds many, so the oscillator spreads
/// each step over the sample before and the sample after it with a polynomial
/// (`PolyBLEP`). To correct the sample before a step, the output is one sample
/// late.
///
/// The pitch, the width, and the shape may change before each sample. The phase
/// goes on from where it is, and a jump of the output is spread like any other
/// step.
///
/// # Examples
///
/// ```
/// use vave_dsp::{Frequency, oscillator::{Oscillator, Shape, Width}};
///
/// let mut oscillator = Oscillator::new(Frequency::new(110.0)?);
/// let mut block = [0.0; 128];
/// oscillator.render(Shape::Saw, &mut block);
///
/// oscillator.set(Frequency::new(220.0)?);
/// oscillator.render(Shape::Pulse(Width::new(0.5)?), &mut block);
/// assert!(block.iter().all(|sample| sample.abs() <= 1.0));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Oscillator {
    phase: u32,
    increment: u32,
    held: f32,
    shape: Option<Shape>,
}

impl Oscillator {
    /// Creates an oscillator at the start of a cycle.
    #[must_use]
    pub fn new(frequency: Frequency) -> Self {
        Self {
            phase: 0,
            increment: increment(frequency.hertz()),
            held: 0.0,
            shape: None,
        }
    }

    /// Changes the pitch from the next sample on and keeps the phase.
    ///
    /// The function is safe to call in the audio path, also for each sample.
    pub fn set(&mut self, frequency: Frequency) {
        self.increment = increment(frequency.hertz());
    }

    /// Writes the next samples over `output`.
    ///
    /// The function is safe to call in the audio path.
    pub fn render(&mut self, shape: Shape, output: &mut [f32]) {
        if self.shape != Some(shape) {
            let before = self.shape.map_or(0.0, |old| old.value(self.phase));
            self.held += 0.5 * (shape.value(self.phase) - before);
            self.shape = Some(shape);
        }
        match shape {
            Shape::Saw => self.run(output, saw, [(0, -2.0)]),
            Shape::Pulse(width) => {
                let end = to_phase(width.value());
                self.run(output, |phase| pulse(phase, end), [(0, 2.0), (end, -2.0)]);
            }
        }
    }

    fn run<const STEPS: usize>(
        &mut self,
        output: &mut [f32],
        value: impl Fn(u32) -> f32,
        steps: [(u32, f32); STEPS],
    ) {
        for sample in output {
            self.phase = self.phase.wrapping_add(self.increment);
            let mut next = value(self.phase);
            for (place, height) in steps {
                let past = self.phase.wrapping_sub(place);
                if past < self.increment {
                    let after = to_f32(past) / to_f32(self.increment);
                    let before = 1.0 - after;
                    self.held += 0.5 * height * after * after;
                    next -= 0.5 * height * before * before;
                }
            }
            *sample = self.held;
            self.held = next;
        }
    }
}

/// Returns the part of a turn by which a phase moves in one sample, where 2 to the
/// power of 32 is one turn. `hertz` is at most half the sample rate.
pub(crate) fn increment(hertz: f32) -> u32 {
    to_phase(hertz * (1.0 / SAMPLE_RATE))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "every caller passes a part of a turn from 0 to below 1"
)]
fn to_phase(turns: f32) -> u32 {
    (turns * TURN) as u32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "24 bits place a step far more finely than a sample can show"
)]
fn to_f32(phase: u32) -> f32 {
    phase as f32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a phase rounded to 24 bits is as fine as the output"
)]
fn saw(phase: u32) -> f32 {
    phase.wrapping_sub(1 << 31).cast_signed() as f32 * (2.0 / TURN)
}

fn pulse(phase: u32, end: u32) -> f32 {
    if phase < end { 1.0 } else { -1.0 }
}
