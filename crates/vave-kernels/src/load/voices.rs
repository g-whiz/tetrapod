use core::hint::black_box;

use vave_dsp::{
    Frequency, Ramp,
    decoder::{Decoder, Speed},
    filter::{Cutoff, Filter, Output, Resonance},
    fm::{Feedback, FmPair, Index, Ratio},
    oscillator::{Oscillator, Shape, Width},
};

use super::{TICK_FRAMES, busy::Reading};
use crate::dsp::SAMPLES;

/// The values that a control tick gives to each voice.
#[derive(Clone, Copy, Debug)]
pub(super) struct VoiceValues {
    /// Three frequencies from 20 to 20,000 Hz.
    pub(super) frequencies: [f32; 3],
    /// Three values from -1 to 1. The last one is the pan.
    pub(super) positions: [f32; 3],
    /// A gain from 0 to 1.
    pub(super) level: f32,
}

/// One control tick of one channel.
pub(super) type Slice = [f32; TICK_FRAMES];

pub(super) trait Voice {
    /// Starts a note.
    fn start(&mut self);

    fn set(&mut self, values: &VoiceValues);

    /// Writes the next frames over both channels.
    fn render(&mut self, left: &mut Slice, right: &mut Slice);
}

/// A voice with the ramps of its gain in both channels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mixed<V> {
    voice: V,
    gains: [Ramp; 2],
}

impl<V: Voice> Mixed<V> {
    pub(super) const fn new(voice: V) -> Self {
        Self {
            voice,
            gains: [Ramp::new(0.0); 2],
        }
    }

    pub(super) fn start(&mut self) {
        self.voice.start();
    }

    /// Adds the next frames to both channels.
    pub(super) fn add_to(&mut self, values: &VoiceValues, left: &mut [f32], right: &mut [f32]) {
        self.voice.set(values);
        let [_, _, pan] = values.positions;
        for (ramp, share) in self.gains.iter_mut().zip([1.0 - pan, 1.0 + pan]) {
            ramp.set_target(0.5 * values.level * share, 32);
        }
        let (mut voice_left, mut voice_right) = ([0.0; TICK_FRAMES], [0.0; TICK_FRAMES]);
        self.voice.render(&mut voice_left, &mut voice_right);
        for ((output, samples), ramp) in [left, right]
            .into_iter()
            .zip([&voice_left, &voice_right])
            .zip(&mut self.gains)
        {
            for (output, sample) in output.iter_mut().zip(samples) {
                *output += sample * ramp.advance();
            }
        }
    }
}

/// Writes silence for an error, or rather NaN, so that it changes the results.
fn decode(decoder: &mut Decoder, output: &mut Slice) {
    if decoder.render(black_box(&SAMPLES), output).is_err() {
        output.fill(f32::NAN);
    }
}

/// A voice of the break sampler.
#[derive(Clone, Debug)]
pub(super) struct Break {
    decoder: Decoder,
    reading: Reading,
}

impl Break {
    pub(super) fn new(reading: Reading) -> Self {
        Self {
            decoder: Decoder::new(Speed::MAX),
            reading,
        }
    }
}

impl Voice for Break {
    fn start(&mut self) {
        self.decoder.start_at(black_box(self.reading.start));
    }

    fn set(&mut self, values: &VoiceValues) {
        let speed = self.reading.speed + 0.1 * values.positions[0];
        self.decoder.set(Speed::new(speed).unwrap_or(Speed::MAX));
    }

    fn render(&mut self, left: &mut Slice, right: &mut Slice) {
        decode(&mut self.decoder, left);
        *right = *left;
    }
}

/// A hit of the drum kit: a sample at its original speed, and a tone.
#[derive(Clone, Debug)]
pub(super) struct Hit {
    transient: Decoder,
    tone: FmPair,
}

impl Hit {
    pub(super) fn new() -> Self {
        let frequency = Frequency::MIN;
        Self {
            transient: Decoder::new(Speed::MIN),
            tone: FmPair::new(frequency, Ratio::MIN, Index::MIN, Feedback::MIN),
        }
    }
}

impl Voice for Hit {
    fn start(&mut self) {
        self.transient.start_at(black_box(0));
    }

    fn set(&mut self, values: &VoiceValues) {
        let speed = 1.0 + 0.1 * values.positions[0];
        self.transient.set(Speed::new(speed).unwrap_or(Speed::MIN));
        self.tone.set(
            Frequency::new(values.frequencies[0]).unwrap_or(Frequency::MIN),
            Ratio::new(2.0 + values.positions[0]).unwrap_or(Ratio::MIN),
            Index::new(1.0 + values.positions[1]).unwrap_or(Index::MIN),
            Feedback::MIN,
        );
    }

    fn render(&mut self, left: &mut Slice, right: &mut Slice) {
        decode(&mut self.transient, left);
        self.tone.render(right);
        for (left, right) in left.iter_mut().zip(right) {
            let sum = *left + *right;
            (*left, *right) = (sum, sum);
        }
    }
}

/// A voice of the synthesizer: a saw and a pulse into a low-pass.
#[derive(Clone, Debug)]
pub(super) struct Synth {
    oscillators: [Oscillator; 2],
    width: Width,
    filter: Filter,
}

impl Synth {
    pub(super) fn new() -> Self {
        Self {
            oscillators: [Oscillator::new(Frequency::MIN); 2],
            width: Width::MIN,
            filter: Filter::new(Output::Low, Cutoff::MIN, Resonance::MIN),
        }
    }
}

impl Voice for Synth {
    fn start(&mut self) {}

    fn set(&mut self, values: &VoiceValues) {
        let [cutoff, pitches @ ..] = values.frequencies;
        for (oscillator, pitch) in self.oscillators.iter_mut().zip(pitches) {
            oscillator.set(Frequency::new(pitch).unwrap_or(Frequency::MIN));
        }
        self.width = Width::new(0.5 + 0.4 * values.positions[0]).unwrap_or(Width::MIN);
        self.filter.set(
            Output::Low,
            Cutoff::new(cutoff).unwrap_or(Cutoff::MIN),
            Resonance::new(5.0 + 4.0 * values.positions[1]).unwrap_or(Resonance::MIN),
        );
    }

    fn render(&mut self, left: &mut Slice, right: &mut Slice) {
        let [saw, pulse] = &mut self.oscillators;
        saw.render(Shape::Saw, left);
        pulse.render(Shape::Pulse(self.width), right);
        for (left, right) in left.iter_mut().zip(right.iter_mut()) {
            let sum = *left + *right;
            (*left, *right) = (0.5 * sum, 0.5 * sum);
        }
        self.filter.process(left, right);
    }
}
