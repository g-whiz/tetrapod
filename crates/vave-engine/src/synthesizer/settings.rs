use vave_dsp::{
    SAMPLE_RATE,
    envelope::{Attack, Decay, Release, Sustain},
    filter::{Cutoff, Resonance, Response},
    oscillator::{Shape, Width},
};
use vave_mod::{TrackModulation, VOICES, VoiceIndex};

use super::Table;
use crate::context::chosen;

/// The numbers of the parameters.
pub(crate) mod number {
    pub(crate) const VOICES: u8 = 14;
    pub(crate) const SHAPES: [u8; 2] = [0, 2];
    pub(crate) const WIDTHS: [u8; 2] = [1, 3];
    pub(super) const INTERVAL: u8 = 4;
    pub(super) const MIX: u8 = 5;
    pub(super) const PITCH: u8 = 6;
    pub(crate) const FILTER: u8 = 7;
    pub(crate) const CUTOFF: u8 = 8;
    pub(super) const RESONANCE: u8 = 9;
    pub(super) const ATTACK: u8 = 10;
    pub(super) const DECAY: u8 = 11;
    pub(super) const SUSTAIN: u8 = 12;
    pub(super) const RELEASE: u8 = 13;
    pub(in super::super) const UNISON: u8 = 21;
    pub(super) const RETRIGGER: u8 = 15;
    pub(super) const GLIDE_TIME: u8 = 16;
    pub(super) const GLIDE_CURVE: u8 = 17;
    pub(super) const GLIDE_WHEN: u8 = 18;
    pub(super) const LEVEL: u8 = 19;
    pub(super) const PAN: u8 = 20;
    pub(super) const DETUNE: u8 = 22;
    pub(super) const SPREAD: u8 = 23;
}

/// The course of a glide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GlideCurve {
    Even,
    Settling,
}

/// The parameters that all voices share in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Settings {
    /// The shapes of the oscillators, without their widths.
    pub(super) shapes: [Shape; 2],
    /// The seed of the patch.
    pub(super) seed: u32,
    pub(super) response: Response,
    pub(super) attack: Attack,
    pub(super) decay: Decay,
    pub(super) sustain: Sustain,
    pub(super) release: Release,
    pub(super) is_legato: bool,
    /// The part of a glide that passes in a frame, which is infinite for a time of 0.
    pub(super) glide_rate: f32,
    pub(super) glide_curve: GlideCurve,
    pub(super) glides_after_rest: bool,
    /// The distance of the outer voices of a note from its pitch, in semitones.
    pub(super) detune: f32,
    /// The distance of the outer voices of a note from its place, in the unit of the pan.
    pub(super) spread: f32,
}

impl Settings {
    pub(super) fn read(table: &Table, modulation: &TrackModulation) -> Self {
        let value = |number| table.track_value(modulation, number);
        let is_first = |number| value(number) < 0.5;
        Self {
            shapes: number::SHAPES
                .map(|number| chosen(&Shape::ALL, value(number), Shape::Saw(Width::MAX))),
            seed: modulation.patch().seed(),
            response: chosen(&Response::ALL, value(number::FILTER), Response::Low12),
            attack: Attack::limited(value(number::ATTACK)),
            decay: Decay::limited(value(number::DECAY)),
            sustain: Sustain::limited(value(number::SUSTAIN)),
            release: Release::limited(value(number::RELEASE)),
            is_legato: !is_first(number::RETRIGGER),
            glide_rate: 1.0 / (value(number::GLIDE_TIME) * SAMPLE_RATE),
            glide_curve: if is_first(number::GLIDE_CURVE) {
                GlideCurve::Even
            } else {
                GlideCurve::Settling
            },
            glides_after_rest: is_first(number::GLIDE_WHEN),
            detune: value(number::DETUNE),
            spread: value(number::SPREAD),
        }
    }
}

/// The parameters of one voice in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Values {
    pub(super) widths: [Width; 2],
    /// The distances of the oscillators from the pitch of the note, in semitones.
    pub(super) intervals: [f32; 2],
    pub(super) mix: f32,
    pub(super) cutoff: Cutoff,
    pub(super) resonance: Resonance,
    pub(super) level: f32,
    pub(super) pan: f32,
}

/// The parameters of all voices in a tick, before their limits.
#[derive(Clone, Copy, Debug)]
pub(super) struct VoiceValues {
    widths: [[f32; VOICES]; 2],
    pitch: [f32; VOICES],
    interval: [f32; VOICES],
    mix: [f32; VOICES],
    cutoff: [f32; VOICES],
    resonance: [f32; VOICES],
    level: [f32; VOICES],
    pan: [f32; VOICES],
}

impl VoiceValues {
    pub(super) fn read(table: &Table, modulation: &TrackModulation) -> Self {
        let values = |number| table.voice_values(modulation, number);
        Self {
            widths: number::WIDTHS.map(values),
            pitch: values(number::PITCH),
            interval: values(number::INTERVAL),
            mix: values(number::MIX),
            cutoff: values(number::CUTOFF),
            resonance: values(number::RESONANCE),
            level: values(number::LEVEL),
            pan: values(number::PAN),
        }
    }

    pub(super) fn of(&self, voice: VoiceIndex) -> Values {
        let of_voice = |values: &[f32; VOICES]| values[usize::from(voice.number()) % VOICES];
        let pitch = of_voice(&self.pitch);
        let [first, second] = &self.widths;
        Values {
            widths: [first, second].map(|width| Width::limited(of_voice(width))),
            intervals: [pitch, pitch + of_voice(&self.interval)],
            mix: of_voice(&self.mix),
            cutoff: Cutoff::limited(of_voice(&self.cutoff)),
            resonance: Resonance::limited(of_voice(&self.resonance)),
            level: of_voice(&self.level),
            pan: of_voice(&self.pan),
        }
    }
}
