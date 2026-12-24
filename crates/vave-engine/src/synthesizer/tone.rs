use vave_dsp::{
    Frequency, Ramp, StereoGain, TICK_FRAMES,
    envelope::{Envelope, Release},
    exp2,
    filter::Filter,
    oscillator::{Oscillator, Shape},
};
use vave_mod::{Amount, Norm};
use vave_seq::{NoteStart, PreviousNote};

use super::{
    glide::Glide,
    settings::{Settings, Values, limited},
    unison::Part,
};
use crate::{TickBuffer, note::pan_gains, voices::NoteFrames};

const TICK: usize = TICK_FRAMES as usize;

/// The sound of one voice: two oscillators into a filter, with an envelope after it.
#[derive(Clone, Debug)]
pub(super) struct Tone {
    oscillators: [Oscillator; 2],
    shapes: [Shape; 2],
    /// The share of the second oscillator.
    mix: Ramp,
    mix_target: f32,
    filter: Filter,
    envelope: Envelope,
    /// The gains of the level, the pan, and the level of the note.
    gain: StereoGain,
    /// The loudest gain that the envelope can lead to.
    level: f32,
    glide: Glide,
    /// The gain that the level of the note and the number of its voices give.
    note_gain: f32,
    note_pan: Amount,
    part: Part,
    is_held: bool,
    is_leaving: bool,
}

impl Tone {
    /// Adds the next tick of `tone` to both channels, in which the note `next` can start.
    /// What `memory` holds before has no effect.
    pub(super) fn render(
        tone: &mut Option<Self>,
        next: Option<(NoteStart, Part)>,
        frames: NoteFrames,
        settings: &Settings,
        values: &Values,
        [left, right]: [&mut TickBuffer; 2],
        memory: &mut [TickBuffer; 2],
    ) {
        let place = |frame: Option<u16>| frame.map(usize::from);
        let start = place(frames.start()).unwrap_or(0).min(TICK);
        let (left_before, left) = left.split_at_mut(start);
        let (right_before, right) = right.split_at_mut(start);
        let tone = match (tone, next) {
            (Some(tone), None) => {
                tone.set(settings, values, TICK);
                tone
            }
            (Some(tone), Some((note, part))) => {
                let end = place(frames.previous_end()).filter(|end| *end < start);
                tone.add_part(end, left_before, right_before, memory);
                tone.take_over(note, part, settings, values, TICK - start);
                tone
            }
            (tone, Some((note, part))) => {
                tone.insert(Self::new(note, part, settings, values, TICK - start))
            }
            (None, None) => return,
        };
        let end = place(frames.end()).map(|end| end.saturating_sub(start));
        tone.add_part(end, left, right, memory);
    }

    /// Starts `note`, of which the tick holds this number of `frames`.
    fn new(
        note: NoteStart,
        part: Part,
        settings: &Settings,
        values: &Values,
        frames: usize,
    ) -> Self {
        let mut glide = Glide::new(note, None, settings);
        glide.advance(to_f32(frames), settings);
        let note_gain = gain_of(note, part);
        let note_pan = note.pan().into();
        let level = note_gain * values.level;
        let pan = values.pan + part.place() * settings.spread;
        let [left, right] = pan_gains(pan, note_pan).map(|gain| gain * level);
        let [first, second] = frequencies(&glide, settings, values, part);
        let [first_phase, second_phase] = part.phases();
        let mut envelope = Envelope::new(
            settings.attack,
            settings.decay,
            settings.sustain,
            settings.release,
        );
        envelope.start();
        Self {
            oscillators: [
                Oscillator::with_phase(first, first_phase),
                Oscillator::with_phase(second, second_phase),
            ],
            shapes: shapes(settings, values),
            mix: Ramp::new(values.mix),
            mix_target: values.mix,
            filter: Filter::new(settings.output, values.cutoff, values.resonance),
            envelope,
            gain: StereoGain::new(left, right),
            level,
            glide,
            note_gain,
            note_pan,
            part,
            is_held: true,
            is_leaving: false,
        }
    }

    /// Moves to the parameters of a tick, or of the `frames` at its end.
    fn set(&mut self, settings: &Settings, values: &Values, frames: usize) {
        self.glide.advance(to_f32(frames), settings);
        for (oscillator, frequency) in
            self.oscillators
                .iter_mut()
                .zip(frequencies(&self.glide, settings, values, self.part))
        {
            oscillator.set(frequency);
        }
        self.shapes = shapes(settings, values);
        if (values.mix - self.mix_target).abs() > 0.0 {
            self.mix.set_target(values.mix, TICK_FRAMES);
            self.mix_target = values.mix;
        }
        self.filter
            .set(settings.output, values.cutoff, values.resonance);
        self.envelope.set(
            settings.attack,
            settings.decay,
            settings.sustain,
            if self.is_leaving {
                Release::MIN
            } else {
                settings.release
            },
        );
        self.level = self.note_gain * values.level;
        let pan = values.pan + self.part.place() * settings.spread;
        let [left, right] = pan_gains(pan, self.note_pan).map(|gain| gain * self.level);
        self.gain.set(left, right);
    }

    /// Goes on with `note` in place of the old one, with the present loudness.
    fn take_over(
        &mut self,
        note: NoteStart,
        part: Part,
        settings: &Settings,
        values: &Values,
        frames: usize,
    ) {
        let is_connected = note
            .glide()
            .is_some_and(|glide| glide.previous() == PreviousNote::Connected);
        let is_legato = settings.is_legato && is_connected && self.is_held;
        let note_gain = gain_of(note, part);
        self.gain.scale(note_gain / self.note_gain);
        self.envelope.scale(self.note_gain / note_gain);
        self.note_gain = note_gain;
        self.part = part;
        self.note_pan = note.pan().into();
        self.glide = Glide::new(note, Some(&self.glide), settings);
        self.is_held = true;
        self.is_leaving = false;
        self.set(settings, values, frames);
        if !is_legato {
            self.envelope.start();
        }
    }

    /// Releases the note at once and as fast as possible.
    pub(super) fn leave(&mut self) {
        self.is_leaving = true;
        self.release();
    }

    fn release(&mut self) {
        self.is_held = false;
        self.envelope.release();
    }

    /// Returns whether the voice stays silent until another note starts.
    pub(super) const fn is_over(&self) -> bool {
        self.envelope.is_finished()
    }

    /// Returns the present gain of the voice. Only released voices are compared by it, so
    /// none of them is in its attack.
    pub(super) fn loudness(&self) -> f32 {
        self.level * self.envelope.level()
    }

    /// Adds the next frames to both channels, of which the note ends at `end`.
    fn add_part(
        &mut self,
        end: Option<usize>,
        left: &mut [f32],
        right: &mut [f32],
        [samples, second]: &mut [TickBuffer; 2],
    ) {
        let frames = left.len().min(TICK);
        let (samples, _) = samples.split_at_mut(frames);
        let (second, _) = second.split_at_mut(frames);
        self.render_oscillators(samples, second);
        self.filter.process_mono(samples);
        if let Some(end) = end {
            let (held, released) = samples.split_at_mut(end.min(samples.len()));
            self.envelope.process(held);
            self.release();
            self.envelope.process(released);
        } else {
            self.envelope.process(samples);
        }
        self.gain.add(samples, left, right);
    }

    fn render_oscillators(&mut self, output: &mut [f32], second: &mut [f32]) {
        for ((oscillator, shape), samples) in self
            .oscillators
            .iter_mut()
            .zip(self.shapes)
            .zip([&mut *output, &mut *second])
        {
            oscillator.render(shape, samples);
        }
        if self.mix.is_ramping() {
            let mix = &mut self.mix;
            blend(output, second, || mix.advance());
        } else {
            let mix = self.mix.value();
            blend(output, second, || mix);
        }
    }
}

/// Moves each sample of `output` towards that of `second` by the share `mix`.
#[inline]
fn blend(output: &mut [f32], second: &[f32], mut mix: impl FnMut() -> f32) {
    for (sample, second) in output.iter_mut().zip(second) {
        *sample += mix() * (second - *sample);
    }
}

fn shapes(settings: &Settings, values: &Values) -> [Shape; 2] {
    let [first, second] = settings.has_pulse;
    let [first_width, second_width] = values.widths;
    [(first, first_width), (second, second_width)].map(|(has_pulse, width)| {
        if has_pulse {
            Shape::Pulse(width)
        } else {
            Shape::Saw
        }
    })
}

fn frequencies(glide: &Glide, settings: &Settings, values: &Values, part: Part) -> [Frequency; 2] {
    let pitch = glide.semitones() + part.place() * settings.detune;
    values.intervals.map(|interval| {
        let octaves = (pitch + interval - 69.0) * (1.0 / 12.0);
        limited!(Frequency, hertz, 440.0 * exp2(octaves))
    })
}

fn gain_of(note: NoteStart, part: Part) -> f32 {
    let level = Norm::from(note.level()).to_f32();
    level * level * part.gain()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a tick has few frames, which an f32 holds exactly"
)]
const fn to_f32(frames: usize) -> f32 {
    frames as f32
}
