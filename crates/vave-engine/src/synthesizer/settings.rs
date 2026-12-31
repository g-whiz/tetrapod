use vave_dsp::{
    SAMPLE_RATE,
    envelope::{Attack, Decay, Release, Sustain},
    exp2,
    filter::{Cutoff, Resonance, Response},
    oscillator::{Shape, Width},
};
use vave_mod::{TrackModulation, VoiceIndex, VoiceRow};

use super::Table;
use crate::context::chosen;

/// The numbers of the parameters.
pub(crate) mod number {
    pub(crate) const MODE: u8 = 14;
    pub(crate) const SHAPES: [u8; 2] = [0, 2];
    pub(crate) const WIDTHS: [u8; 2] = [FIRST_WIDTH, SECOND_WIDTH];
    pub(super) const FIRST_WIDTH: u8 = 1;
    pub(super) const SECOND_WIDTH: u8 = 3;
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
    pub(crate) const UNISON: u8 = 21;
    pub(super) const RETRIGGER: u8 = 15;
    pub(super) const GLIDE_TIME: u8 = 16;
    pub(super) const GLIDE_CURVE: u8 = 17;
    pub(super) const GLIDE_WHEN: u8 = 18;
    pub(super) const LEVEL: u8 = 19;
    pub(super) const PAN: u8 = 20;
    pub(super) const DETUNE: u8 = 22;
    pub(super) const SPREAD: u8 = 23;
    pub(super) const KEY_TRACK: u8 = 24;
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
    pitch: f32,
    interval: f32,
    pub(super) mix: f32,
    cutoff: Cutoff,
    /// The octaves by which the cutoff rises with each octave of the pitch.
    key_track: f32,
    pub(super) resonance: Resonance,
    pub(super) level: f32,
    pub(super) pan: f32,
}

impl Values {
    const NUMBERS: [u8; 10] = [
        number::FIRST_WIDTH,
        number::SECOND_WIDTH,
        number::PITCH,
        number::INTERVAL,
        number::MIX,
        number::CUTOFF,
        number::KEY_TRACK,
        number::RESONANCE,
        number::LEVEL,
        number::PAN,
    ];

    /// Returns the distances of the oscillators from the pitch of the note, in semitones.
    pub(super) fn intervals(&self) -> [f32; 2] {
        [self.pitch, self.pitch + self.interval]
    }

    /// Returns the cutoff for a note with this pitch, as a note number with a fraction.
    #[inline]
    pub(super) fn cutoff_at(&self, pitch: f32) -> Cutoff {
        /// The pitch at which the key tracking changes nothing, which is C2.
        const CENTRE: f32 = 36.0;
        if self.key_track > 0.0 {
            let octaves = self.key_track * (pitch - CENTRE) * (1.0 / 12.0);
            Cutoff::limited(self.cutoff.hertz() * exp2(octaves))
        } else {
            self.cutoff
        }
    }

    #[inline]
    fn set(&mut self, number: u8, value: f32) {
        let [first_width, second_width] = &mut self.widths;
        match number {
            number::FIRST_WIDTH => *first_width = Width::limited(value),
            number::SECOND_WIDTH => *second_width = Width::limited(value),
            number::PITCH => self.pitch = value,
            number::INTERVAL => self.interval = value,
            number::MIX => self.mix = value,
            number::CUTOFF => self.cutoff = Cutoff::limited(value),
            number::KEY_TRACK => self.key_track = value,
            number::RESONANCE => self.resonance = Resonance::limited(value),
            number::LEVEL => self.level = value,
            number::PAN => self.pan = value,
            _ => {}
        }
    }
}

/// The parameters of all voices in a tick.
#[derive(Debug)]
pub(super) struct VoiceValues<'a> {
    /// The parameters of the voice that was read last.
    values: Values,
    /// The numbers and the values of the parameters that differ between voices. They fill the
    /// first places.
    rows: [Option<(u8, VoiceRow<'a>)>; Values::NUMBERS.len()],
}

impl<'a> VoiceValues<'a> {
    /// Creates values that are all 0 or at their limit. A constant in place of the function would
    /// be copied as a whole.
    #[inline]
    pub(super) const fn new() -> Self {
        Self {
            values: Values {
                widths: [Width::MAX; 2],
                pitch: 0.0,
                interval: 0.0,
                mix: 0.0,
                cutoff: Cutoff::MIN,
                key_track: 0.0,
                resonance: Resonance::MIN,
                level: 0.0,
                pan: 0.0,
            },
            rows: [None; Values::NUMBERS.len()],
        }
    }

    /// Reads the parameters of the track once, and finds those that differ between voices. No
    /// parameter does so before.
    ///
    /// The function stays a call, so that they lie in memory and not in the registers that the
    /// loop over the voices needs.
    #[inline(never)]
    pub(super) fn read(&mut self, table: &Table, modulation: &'a TrackModulation) {
        let value = |number| table.track_value(modulation, number);
        self.values = Values {
            widths: number::WIDTHS.map(|number| Width::limited(value(number))),
            pitch: value(number::PITCH),
            interval: value(number::INTERVAL),
            mix: value(number::MIX),
            cutoff: Cutoff::limited(value(number::CUTOFF)),
            key_track: value(number::KEY_TRACK),
            resonance: Resonance::limited(value(number::RESONANCE)),
            level: value(number::LEVEL),
            pan: value(number::PAN),
        };
        let mut free = self.rows.iter_mut();
        for number in Values::NUMBERS {
            if let Some(row) = table.voice_row(modulation, number)
                && let Some(free) = free.next()
            {
                *free = Some((number, row));
            }
        }
    }

    /// Returns the parameters of a voice. Only those that differ between voices are read again.
    pub(super) fn of(&mut self, voice: VoiceIndex) -> &Values {
        for (number, row) in self.rows.iter().map_while(Option::as_ref) {
            self.values.set(*number, row.of(voice));
        }
        &self.values
    }
}
