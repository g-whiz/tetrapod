use core::f64::consts::{PI, TAU};

use vave_dsp::{
    TICK_FRAMES,
    oscillator::{Oscillator, Shape, Width},
};

use crate::support::{SAMPLE_RATE, decibels, spectrum::Spectrum};

use super::{Step, assert_follows, frequency, to_f32, width};

const TICK: usize = TICK_FRAMES as usize;

/// The fastest LFO of a track, in hertz.
const FASTEST: f64 = 40.0;

const SHAPES: [fn(Width) -> Shape; 3] = [Shape::Sine, Shape::Saw, Shape::Pulse];

fn hertz_of(key: u8) -> f64 {
    440.0 * ((f64::from(key) - 69.0) / 12.0).exp2()
}

fn to_f64(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap())
}

/// A tone that repeats after a number of cycles, because its width does.
///
/// Its own frequencies are the multiples of `spacing`. The sample rate is no multiple of it, so
/// an alias lies between two of them, also at a low key with many harmonics.
#[derive(Clone, Copy, Debug)]
struct Tone {
    hertz: f64,
    cycles: f64,
    spacing: f64,
}

impl Tone {
    /// Creates the tone next to `key` whose width repeats after a number of cycles.
    fn new(key: u8, cycles: f64) -> Self {
        let samples = (cycles * SAMPLE_RATE / hertz_of(key)).round() + 0.31;
        let spacing = SAMPLE_RATE / samples;
        Self {
            hertz: cycles * spacing,
            cycles,
            spacing,
        }
    }

    /// Returns the tone of `key` with the fastest whole number of cycles that repeats no more
    /// often than `rate` times in a second. Three cycles are the fewest with several widths.
    fn at_rate(key: u8, rate: f64) -> Self {
        Self::new(key, (hertz_of(key) / rate).ceil().max(3.0))
    }

    /// Plays the tone with a shape for each `step` of frames, which depends on the number of
    /// cycles since the start.
    fn spectrum(self, step: usize, shape: impl Fn(f64) -> Shape) -> Spectrum {
        const START: usize = 128;
        let mut length = 1 << 14;
        while SAMPLE_RATE / to_f64(length) > self.spacing / 32.0 {
            length *= 2;
        }
        let mut signal = vec![0.0; START + length];
        let mut oscillator = Oscillator::new(frequency(to_f32(self.hertz)));
        for (number, output) in signal.chunks_mut(step).enumerate() {
            let cycles = to_f64(number * step) * self.hertz / SAMPLE_RATE;
            oscillator.render(shape(cycles), output);
        }
        Spectrum::new(&signal[START..])
    }

    /// Checks the aliases relative to a sine of full scale.
    ///
    /// The n-th harmonic of a square has the amplitude 4 / (pi n), and no wave of the oscillator
    /// has a louder one of a high number. The correction averages over a triangle of two samples,
    /// which takes the square of a sinc from it. The loudest alias below a frequency comes
    /// from as far below the sample rate. The half decibel is for those from further up.
    ///
    /// No limit is below -90 dB, which is that of the measure itself.
    fn assert_aliases_are_low(self, spectrum: &Spectrum, shape: Shape) {
        for (from, to, most) in [(20.0, 5000.0, -49.0), (5000.0, 10_000.0, 0.0)] {
            let source = SAMPLE_RATE - to;
            let turn = PI * source / SAMPLE_RATE;
            let left = 4.0 * self.hertz / (PI * source) * (turn.sin() / turn).powi(2);
            let limit = match shape {
                Shape::Sine(_) => -90.0,
                _ => (decibels(left) + 0.5).clamp(-90.0, most),
            };
            let alias = decibels(spectrum.peak_between_multiples(from..to, self.spacing));
            assert!(
                alias < limit,
                "{alias} dB between {from} and {to} Hz for {shape:?} and {self:?}, limit {limit}"
            );
        }
    }
}

#[test]
fn the_aliases_of_low_keys_are_low_for_every_shape_and_width() {
    for key in (0..=46).step_by(9).chain([46]) {
        let tone = Tone::new(key, 1.0);
        for shape in SHAPES {
            for value in [0.0, 0.02, 0.3, 0.5, 0.95, 1.0] {
                let shape = shape(width(value));
                let spectrum = tone.spectrum(1 << 20, |_| shape);
                tone.assert_aliases_are_low(&spectrum, shape);
            }
        }
    }
}

/// Each cycle has a width of its own, up to those of the fastest LFO through the whole range.
#[test]
fn a_width_that_moves_from_cycle_to_cycle_adds_no_alias() {
    for key in (0..=127).step_by(14).chain([127]) {
        let tone = Tone::at_rate(key, FASTEST);
        for shape in SHAPES {
            let moving = |cycles: f64| {
                let turn = (cycles + 0.5).floor() / tone.cycles + 0.1;
                shape(width(to_f32(0.5 - 0.5 * (TAU * turn).cos())))
            };
            let spectrum = tone.spectrum(1, moving);
            tone.assert_aliases_are_low(&spectrum, shape(Width::MIN));
        }
    }
}

/// The engine sets a width once for each tick. If a cycle got the one of its tick and not that of
/// its place, the staircase would add false tones, 30 dB below full scale at this speed.
///
/// The limit is that for the aliases of most keys.
#[test]
fn a_width_that_moves_from_tick_to_tick_adds_no_loud_tone() {
    for key in [0, 9, 33, 57, 81, 105, 127] {
        let tone = Tone::at_rate(key, FASTEST);
        for shape in SHAPES {
            for reach in [0.05, 0.3, 0.5] {
                let moving = |cycles: f64| {
                    let turn = cycles / tone.cycles;
                    shape(width(to_f32(0.5 - reach * (TAU * turn).cos())))
                };
                let peak = tone
                    .spectrum(TICK, moving)
                    .peak_between_multiples(20.0..5000.0, tone.spacing);
                let level = decibels(peak);
                assert!(level < -60.0, "{level} dB for {:?}, {tone:?}", moving(0.0));
            }
        }
    }
}

/// An error of 0.02 in one sample has at most -70 dB of the energy of a full saw in the measure
/// of a click, which are 2,048 frames and the band from 500 Hz to 2 kHz. A fade counts as free
/// of clicks at -60 dB.
#[test]
fn a_width_that_moves_at_the_fastest_speed_does_not_click() {
    for key in [0, 13, 33, 58, 80, 105, 127] {
        let hertz = hertz_of(key);
        let frames = if key < 24 { 16_384_u32 } else { 4096 };
        for shape in SHAPES {
            if hertz > 1000.0 && matches!(shape(Width::MIN), Shape::Sine(_)) {
                continue;
            }
            let steps: Vec<Step> = (0..frames)
                .map(|frame| {
                    let time = f64::from(frame) / SAMPLE_RATE;
                    let value = 0.5 - 0.5 * (TAU * (FASTEST * time + 0.1)).cos();
                    Step {
                        hertz: to_f32(hertz),
                        shape: shape(width(to_f32(value))),
                    }
                })
                .collect();
            assert_follows(&steps, 0.02);
        }
    }
}

/// A noise has no harmonics that could fold back, so only a click is left to find. All widths
/// have the same level, so the first step after a jump of the width is as large as all others of
/// the new noise. 4,000 jumps give this size to within 0.1 dB, and the limit leaves ten times as
/// much.
#[test]
fn a_noise_whose_width_jumps_in_each_tick_does_not_click() {
    const JUMPS: usize = 4000;
    for (dark, bright) in [(0.0, 1.0), (0.0, 0.3), (0.5, 0.8)] {
        let shapes = [dark, bright].map(|value| Shape::Noise(width(value)));
        let mut oscillator = Oscillator::new(frequency(440.0));
        let mut signal = vec![0.0; 2 * JUMPS * TICK + 1];
        for (number, output) in signal.chunks_mut(TICK).enumerate() {
            oscillator.render(shapes[number % 2], output);
        }
        let steps: Vec<f64> = signal
            .windows(2)
            .map(|pair| f64::from(pair[1] - pair[0]).powi(2))
            .collect();
        for (number, shape) in shapes.iter().enumerate() {
            let ticks = || steps.chunks(TICK).skip(number).step_by(2);
            let first: f64 = ticks().map(|tick| tick[0]).sum();
            let others: f64 = ticks().flat_map(|tick| &tick[1..]).sum();
            let size = decibels((first / others * to_f64(TICK - 1)).sqrt());
            assert!(size < 1.0, "{size} dB at the start of {shape:?}");
        }
    }
}
