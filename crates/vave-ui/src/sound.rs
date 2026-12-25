//! The values that shape the sounds of the tracks, and how a knob moves them.

use vave_engine::{KIT, SYNTHESIZER, kit::model_descriptor};
use vave_mod::{Amount, Curve, Descriptor, ModulatorKind, Norm, Unit};
use vave_seq::{TRACKS, TrackIndex};

use crate::{Session, TrackKind};

const PARAMETERS: usize = 24;
const ENVELOPE_PARAMETERS: usize = 6;
/// The place of the first value of the filter envelope in a [`SynthesizerSound`].
pub(crate) const ENVELOPE: u8 = 24;
/// The place of the way that the filter envelope moves the cutoff.
pub(crate) const OPENING: u8 = 30;
const SYNTHESIZER_VALUES: usize = PARAMETERS + ENVELOPE_PARAMETERS + 1;

/// The number of hits in a kit.
pub(crate) const HITS: u8 = 8;
/// The distance between the numbers of two hits.
pub(crate) const HIT_NUMBERS: u8 = 16;
/// The number of the pitch that all hits share.
pub(crate) const KIT_PITCH: u8 = 15;
const KIT_VALUES: usize = HITS as usize * HIT_NUMBERS as usize;
/// The number of entries in the list of what a hit can play.
const SAMPLES: u8 = 81;

/// The share of a value that a detent moves, in percent.
const PERCENT_STEP: f32 = 0.02;

/// How the filter envelope moves the cutoff, as a share of its whole range.
const OPENING_VALUE: Descriptor = Descriptor::new(
    OPENING,
    "Opening",
    Unit::Percent,
    Curve::Linear {
        min: -1.0,
        max: 1.0,
    },
    Norm::HALF,
);

/// The sound of a synthesizer: the parameters of `vave_engine::SYNTHESIZER`, those of a
/// filter envelope, and how far this envelope moves the cutoff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynthesizerSound([Norm; SYNTHESIZER_VALUES]);

impl SynthesizerSound {
    /// Returns the numbers and the values of the parameters of the instrument.
    pub fn parameters(&self) -> impl Iterator<Item = (u8, Norm)> {
        (0..).zip(self.0).take(PARAMETERS)
    }

    /// Returns the numbers and the values of the parameters of the filter envelope.
    pub fn envelope(&self) -> impl Iterator<Item = (u8, Norm)> {
        let values = self.0.into_iter().skip(PARAMETERS);
        (0..).zip(values).take(ENVELOPE_PARAMETERS)
    }

    /// Returns how far the filter envelope moves the cutoff.
    #[must_use]
    pub fn opening(&self) -> Amount {
        let steps = self.stored(OPENING).steps().cast_signed();
        Amount::new(steps.wrapping_sub(Amount::ONE.steps())).unwrap_or(Amount::ZERO)
    }

    pub(crate) fn stored(&self, number: u8) -> Norm {
        self.0.get(usize::from(number)).copied().unwrap_or_default()
    }

    pub(crate) fn is_on(&self, number: u8) -> bool {
        self.stored(number).choice(2) == 1
    }

    const fn new(changes: &[(u8, Norm)]) -> Self {
        let mut values = [Norm::ZERO; SYNTHESIZER_VALUES];
        let tables = [
            SYNTHESIZER.parameters(),
            ModulatorKind::Envelope.descriptor().parameters(),
        ];
        let mut place = 0;
        while place < PARAMETERS + ENVELOPE_PARAMETERS {
            let parameter = if place < PARAMETERS {
                &tables[0][place]
            } else {
                &tables[1][place - PARAMETERS]
            };
            values[place] = parameter.default_value();
            place += 1;
        }
        values[OPENING as usize] = Norm::HALF;
        let mut change = 0;
        while change < changes.len() {
            values[changes[change].0 as usize] = changes[change].1;
            change += 1;
        }
        Self(values)
    }

    const fn start(
        second: (u8, u16),
        [cutoff, resonance]: [u16; 2],
        [attack, decay, sustain, release]: [u16; 4],
        voices: u8,
        level: u16,
    ) -> Self {
        Self::new(&[
            (2, Norm::for_choice(second.0, 2)),
            (4, Norm::saturating(second.1)),
            (8, Norm::saturating(cutoff)),
            (9, Norm::saturating(resonance)),
            (10, Norm::saturating(attack)),
            (11, Norm::saturating(decay)),
            (12, Norm::saturating(sustain)),
            (13, Norm::saturating(release)),
            (14, Norm::for_choice(voices - 1, 4)),
            (19, Norm::saturating(level)),
            (ENVELOPE, Norm::saturating(733)),
            (ENVELOPE + 2, Norm::saturating(7327)),
            (ENVELOPE + 3, Norm::saturating(8192)),
            (ENVELOPE + 4, Norm::saturating(8026)),
        ])
    }

    /// A saw with a pulse an octave below, through a filter at 700 Hz.
    const BASS: Self = Self::start(
        (1, 8192),
        [16_866, 8217],
        [463, 6130, 19_661, 2538],
        1,
        28_399,
    );
    /// Two saws that are slightly apart, with a slow attack, through a filter at 1,800 Hz.
    const PADS: Self = Self::start(
        (0, 16_439),
        [21_345, 2516],
        [5181, 10_362, 26_214, 9268],
        4,
        24_030,
    );
}

/// What makes the sound of a hit.
#[expect(
    clippy::exhaustive_enums,
    reason = "a player of the kit has to know every kind"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HitKind {
    /// A bass drum or a tom: a tone that falls, and a click.
    Kick,
    /// A snare or a rim shot: two tones and noise.
    Snare,
    /// A closed or an open hi-hat.
    HiHat,
    /// A cymbal.
    Cymbal,
    /// A cowbell.
    Cowbell,
    /// A clap: a few bursts, and the room behind them.
    Clap,
}

/// The sound of a drum kit, with the parameters of `vave_engine::KIT`. The numbers of a hit
/// are those of its first one, from 0 to 14.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitSound([Norm; KIT_VALUES]);

impl KitSound {
    /// Returns what makes the sound of a hit.
    #[must_use]
    pub fn kind(&self, hit: u8) -> HitKind {
        match self.sample(hit) {
            69..=74 => HitKind::Snare,
            75 | 76 => HitKind::HiHat,
            77 => HitKind::Cymbal,
            78 => HitKind::Cowbell,
            79.. => HitKind::Clap,
            _ => HitKind::Kick,
        }
    }

    /// Returns a value of a hit in its unit, which is a gain factor for a level.
    #[must_use]
    pub fn value(&self, hit: u8, number: u8) -> f32 {
        self.applied(place(hit, number))
    }

    /// Returns the pitch of the whole kit in semitones.
    #[must_use]
    pub fn pitch(&self) -> f32 {
        self.applied(KIT_PITCH)
    }

    /// Returns the choke group of a hit, or `None` if it is in none.
    #[must_use]
    pub fn choke_group(&self, hit: u8) -> Option<u8> {
        self.stored(place(hit, 14)).choice(5).checked_sub(1)
    }

    fn applied(&self, number: u8) -> f32 {
        let curve = self.descriptor(number).map(|value| value.curve());
        curve.map_or(0.0, |curve| applied(curve, self.stored(number)))
    }

    fn sample(&self, hit: u8) -> u8 {
        self.stored(place(hit, 0)).choice(SAMPLES)
    }

    pub(crate) fn stored(&self, number: u8) -> Norm {
        self.0.get(usize::from(number)).copied().unwrap_or_default()
    }

    pub(crate) fn descriptor(&self, number: u8) -> Option<Descriptor> {
        if number == KIT_PITCH {
            return KIT.parameters().last().copied();
        }
        let (hit, of_hit) = (number / HIT_NUMBERS, number % HIT_NUMBERS);
        model_descriptor(self.sample(hit), of_hit).or_else(|| {
            let place = usize::from(hit) * usize::from(HIT_NUMBERS - 1) + usize::from(of_hit);
            KIT.parameters().get(place).copied()
        })
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "both lists have at most 81 entries"
    )]
    const fn new(hits: &[[u16; 15]; HITS as usize]) -> Self {
        let mut values = [Norm::ZERO; KIT_VALUES];
        let mut place = 0;
        while place < KIT_VALUES {
            let (hit, number) = (place / 16, place % 16);
            values[place] = match number {
                0 => Norm::for_choice(hits[hit][0] as u8, SAMPLES),
                14 => Norm::for_choice(hits[hit][14] as u8, 5),
                15 => Norm::HALF,
                _ => Norm::saturating(hits[hit][number]),
            };
            place += 1;
        }
        Self(values)
    }

    /// The kit of the demo, with the numbers 0 to 14 of each hit. The sound and the choke
    /// group are places in their lists.
    #[rustfmt::skip]
    const START: Self = Self::new(&[
        [67, 30_875, 16_384, 32_003, 4922, 21_163, 12_775, 0, 23_888, 10_618, 31_676, 16_384, 2198, 0, 0],
        [71, 28_350, 16_384, 31_130, 13_146, 6827, 9440, 16_782, 0, 6345, 30_037, 16_384, 7508, 0, 0],
        [79, 26_304, 16_384, 32_768, 16_384, 17_538, 0, 0, 0, 6504, 27_853, 16_384, 7142, 0, 0],
        [75, 0, 16_384, 32_768, 16_384, 0, 0, 10_650, 0, 2717, 27_853, 16_384, 0, 0, 1],
        [76, 0, 16_384, 32_768, 16_384, 0, 0, 4194, 0, 7508, 26_214, 16_384, 0, 0, 1],
        [77, 31_076, 16_384, 32_768, 16_384, 0, 0, 17_138, 0, 14_189, 25_122, 16_384, 26_240, 0, 0],
        [68, 30_085, 16_384, 31_090, 9392, 8875, 18_244, 0, 0, 10_100, 28_399, 16_384, 2591, 0, 0],
        [78, 31_076, 16_384, 32_768, 16_384, 0, 0, 42, 0, 6655, 27_307, 16_384, 9939, 0, 0],
    ]);
}

/// Returns the number of a value of a hit in the whole kit. All hits share the pitch.
pub(crate) const fn place(hit: u8, number: u8) -> u8 {
    if number == KIT_PITCH {
        KIT_PITCH
    } else {
        hit * HIT_NUMBERS + number
    }
}

/// The sounds that the screens shape: those of the drum kit and of the two synthesizers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sounds {
    kit: KitSound,
    synthesizers: [SynthesizerSound; 2],
}

impl Default for Sounds {
    fn default() -> Self {
        Self::new()
    }
}

impl Sounds {
    /// Returns the sounds of the demo project.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            kit: KitSound::START,
            synthesizers: [SynthesizerSound::BASS, SynthesizerSound::PADS],
        }
    }

    /// Returns the sound of the drum kit.
    #[must_use]
    pub const fn kit(&self) -> &KitSound {
        &self.kit
    }

    /// Returns the sound of a synthesizer track, or `None` for another track.
    #[must_use]
    pub fn synthesizer(&self, track: TrackIndex) -> Option<&SynthesizerSound> {
        let number = usize::from(track.number()).checked_sub(TRACKS - self.synthesizers.len())?;
        self.synthesizers.get(number)
    }

    /// Returns the value with this number in the sound of a track.
    pub(crate) fn stored(&self, track: TrackIndex, number: u8) -> Norm {
        let synthesizer = self.synthesizer(track);
        synthesizer.map_or_else(|| self.kit.stored(number), |sound| sound.stored(number))
    }

    /// Replaces a value and returns the old one. A sampler has no values here.
    pub(crate) fn replace(&mut self, track: TrackIndex, number: u8, value: Norm) -> Option<Norm> {
        let place = usize::from(number);
        let old = match Session::kind(track) {
            TrackKind::Drums => self.kit.0.get_mut(place)?,
            TrackKind::Sampler => return None,
            TrackKind::Synthesizer => {
                let first = TRACKS - self.synthesizers.len();
                let number = usize::from(track.number()).checked_sub(first)?;
                self.synthesizers.get_mut(number)?.0.get_mut(place)?
            }
        };
        Some(core::mem::replace(old, value))
    }

    /// Returns whether a knob changes a value. No screen lists what a hit can play yet, and
    /// the sounds that a turn would lead to are missing.
    pub(crate) fn can_turn(track: TrackIndex, number: u8) -> bool {
        Session::kind(track) == TrackKind::Synthesizer || !number.is_multiple_of(HIT_NUMBERS)
    }

    pub(crate) fn descriptor(&self, track: TrackIndex, number: u8) -> Option<Descriptor> {
        let envelope = ModulatorKind::Envelope.descriptor().parameters();
        match Session::kind(track) {
            TrackKind::Drums => self.kit.descriptor(number),
            TrackKind::Sampler => None,
            TrackKind::Synthesizer if number == OPENING => Some(OPENING_VALUE),
            TrackKind::Synthesizer => {
                let parameters = SYNTHESIZER.parameters().iter().chain(envelope);
                parameters.copied().nth(number.into())
            }
        }
    }
}

/// Returns the value of a curve in its unit.
pub(crate) fn applied(curve: Curve, value: Norm) -> f32 {
    curve.apply(vave_mod::Sum::new(value.to_f32()))
}

/// Moves a value by a number of detents.
///
/// A detent is an entry of a list, a semitone of a pitch or of a frequency, 2 % of a share,
/// half a decibel, or 1/128 of the range of a time. The first detent of a value that lies
/// between two such places leads to a round number.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a range has fewer than 200 places, and the result is limited"
)]
pub(crate) fn turned(parameter: &Descriptor, value: Norm, detents: i8) -> Norm {
    const SHIFT: i32 = 1024;
    let (count, first) = match parameter.curve() {
        Curve::Choices(names) => {
            let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
            let entry = value.choice(count).saturating_add_signed(detents);
            return Norm::for_choice(entry.min(count.saturating_sub(1)), count);
        }
        Curve::Linear { min, max } => {
            let step = if parameter.unit() == Unit::Semitones {
                1.0
            } else {
                PERCENT_STEP
            };
            ((max - min) / step, min / step)
        }
        Curve::Decibels { min, max } => ((max - min) * 2.0, min * 2.0),
        Curve::Exponential { octaves, .. } => (octaves * 12.0, 0.0),
        _ => (128.0, 0.0),
    };
    let nearest = (value.to_f32() * count + first + SHIFT as f32 + 0.5) as i32;
    let moved = (nearest - SHIFT + i32::from(detents)) as f32;
    let share = ((moved - first) / count).clamp(0.0, 1.0);
    Norm::saturating((share * f32::from(Norm::ONE.steps()) + 0.5) as u16)
}
