//! The values that shape the sounds of the tracks, and how a knob moves them.

use vave_engine::{KIT, SYNTHESIZER, kit::model_descriptor};
use vave_mod::{Amount, Curve, Descriptor, ModulatorKind, Norm, Unit};
use vave_seq::{TRACKS, TrackIndex};

use crate::{Session, TrackKind};

const PARAMETERS: usize = SYNTHESIZER.parameters().len();
const ENVELOPE_PARAMETERS: usize = ModulatorKind::Envelope.descriptor().parameters().len();
/// The place of the first value of the filter envelope in a [`SynthesizerSound`], which is
/// its attack.
pub(crate) const ENVELOPE: u8 = 24;
pub(crate) const ENVELOPE_DECAY: u8 = ENVELOPE + 2;
pub(crate) const ENVELOPE_SUSTAIN: u8 = ENVELOPE + 3;
pub(crate) const ENVELOPE_RELEASE: u8 = ENVELOPE + 4;
/// The place of the amount by which the filter envelope moves the cutoff.
pub(crate) const ENVELOPE_AMOUNT: u8 = 30;
const _: () = assert!(
    ENVELOPE as usize == PARAMETERS && ENVELOPE_AMOUNT as usize == PARAMETERS + ENVELOPE_PARAMETERS,
    "the values of the envelope follow those of the instrument"
);
const SYNTHESIZER_VALUES: usize = PARAMETERS + ENVELOPE_PARAMETERS + 1;

/// The number of hits in a kit.
pub(crate) const HITS: u8 = 8;

/// One of the eight hits of a drum kit, counted from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HitIndex(u8);

impl HitIndex {
    /// Returns the hit with this number, or `None` if the kit has none.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number < HITS {
            Some(Self(number))
        } else {
            None
        }
    }

    /// Returns every hit, from the first to the last.
    ///
    /// The function is safe to call in the audio path.
    pub fn all() -> impl Iterator<Item = Self> + Clone {
        (0..HITS).map(Self)
    }

    /// Returns the number of the hit, from 0.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }

    /// Returns the hit that a value of the kit belongs to, and the number of the value in it.
    pub(crate) fn of_value(number: u8) -> Option<(Self, u8)> {
        let hit = Self::new(number / HIT_NUMBERS)?;
        Some((hit, number % HIT_NUMBERS))
    }
}

/// The distance between the numbers of two hits.
pub(crate) const HIT_NUMBERS: u8 = 16;
/// The number of the pitch that all hits share.
pub(crate) const KIT_PITCH: u8 = 15;
const KIT_VALUES: usize = HITS as usize * HIT_NUMBERS as usize;
/// The number of entries in the list of what a hit can play.
const SAMPLES: u8 = match KIT.parameters()[0].curve() {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a list has at most 128 entries"
    )]
    Curve::Choices(names) => names.len() as u8,
    _ => panic!("a hit chooses its sound from a list"),
};

/// The share of a value that a detent moves, in percent.
const PERCENT_STEP: f32 = 0.02;

/// The amount of the filter envelope, as a share of the whole range of the cutoff.
const AMOUNT_VALUE: Descriptor = Descriptor::new(
    ENVELOPE_AMOUNT,
    "Envelope amount",
    Unit::Percent,
    Curve::Linear {
        min: -1.0,
        max: 1.0,
    },
    Norm::HALF,
);

/// The sound of a synthesizer: the parameters of [`SYNTHESIZER`], those of a
/// filter envelope, and how far this envelope moves the cutoff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynthesizerSound([Norm; SYNTHESIZER_VALUES]);

impl SynthesizerSound {
    /// Returns the numbers and the values of the parameters of the instrument.
    ///
    /// The function is safe to call in the audio path.
    pub fn parameters(&self) -> impl Iterator<Item = (u8, Norm)> {
        (0..).zip(self.0).take(PARAMETERS)
    }

    /// Returns the numbers and the values of the parameters of the filter envelope.
    ///
    /// The function is safe to call in the audio path.
    pub fn envelope(&self) -> impl Iterator<Item = (u8, Norm)> {
        let values = self.0.into_iter().skip(PARAMETERS);
        (0..).zip(values).take(ENVELOPE_PARAMETERS)
    }

    /// Returns how far the filter envelope moves the cutoff.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn envelope_amount(&self) -> Amount {
        let steps = self.stored(ENVELOPE_AMOUNT).steps().cast_signed();
        Amount::new(steps.wrapping_sub(Amount::ONE.steps())).unwrap_or(Amount::ZERO)
    }

    pub(crate) fn stored(&self, number: u8) -> Norm {
        self.0.get(usize::from(number)).copied().unwrap_or_default()
    }

    /// Returns a parameter of the instrument in its unit.
    pub(crate) fn value(&self, number: u8) -> f32 {
        let parameter = SYNTHESIZER.parameters().get(usize::from(number));
        parameter.map_or(0.0, |parameter| {
            applied(parameter.curve(), self.stored(number))
        })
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
        values[ENVELOPE_AMOUNT as usize] = Norm::HALF;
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
            (ENVELOPE_DECAY, Norm::saturating(7327)),
            (ENVELOPE_SUSTAIN, Norm::saturating(8192)),
            (ENVELOPE_RELEASE, Norm::saturating(8026)),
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

/// The sound of a drum kit, with the parameters of [`KIT`]. The numbers of a hit
/// are those of its first one, from 0 to 14.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitSound([Norm; KIT_VALUES]);

impl KitSound {
    /// Returns what makes the sound of a hit.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn kind(&self, hit: HitIndex) -> HitKind {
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
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn value(&self, hit: HitIndex, number: u8) -> f32 {
        self.applied(place(hit, number))
    }

    /// Returns the pitch of the whole kit in semitones.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn pitch(&self) -> f32 {
        self.applied(KIT_PITCH)
    }

    /// Returns the choke group of a hit, or `None` if it is in none.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn choke_group(&self, hit: HitIndex) -> Option<u8> {
        self.stored(place(hit, 14)).choice(5).checked_sub(1)
    }

    /// Returns whether a hit sounds the same in another kit.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn is_same_hit(&self, other: &Self, hit: HitIndex) -> bool {
        let same = |number: u8| self.stored(number) == other.stored(number);
        (0..HIT_NUMBERS).all(|number| same(place(hit, number)))
    }

    fn applied(&self, number: u8) -> f32 {
        let curve = self.descriptor(number).map(|value| value.curve());
        curve.map_or(0.0, |curve| applied(curve, self.stored(number)))
    }

    fn sample(&self, hit: HitIndex) -> u8 {
        self.stored(place(hit, 0)).choice(SAMPLES)
    }

    pub(crate) fn stored(&self, number: u8) -> Norm {
        self.0.get(usize::from(number)).copied().unwrap_or_default()
    }

    pub(crate) fn descriptor(&self, number: u8) -> Option<Descriptor> {
        if number == KIT_PITCH {
            return KIT.parameters().last().copied();
        }
        let (hit, of_hit) = HitIndex::of_value(number)?;
        model_descriptor(self.sample(hit), of_hit).or_else(|| {
            let place =
                usize::from(hit.number()) * usize::from(HIT_NUMBERS - 1) + usize::from(of_hit);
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
pub(crate) const fn place(hit: HitIndex, number: u8) -> u8 {
    if number == KIT_PITCH {
        KIT_PITCH
    } else {
        hit.number() * HIT_NUMBERS + number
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
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn kit(&self) -> &KitSound {
        &self.kit
    }

    /// Returns the sound of a synthesizer track, or `None` for another track.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn synthesizer(&self, track: TrackIndex) -> Option<&SynthesizerSound> {
        let number = usize::from(track.number()).checked_sub(TRACKS - self.synthesizers.len())?;
        self.synthesizers.get(number)
    }

    /// Returns the value with this number in the sound of a track, and what describes it. A
    /// sampler has no values here.
    pub(crate) fn get(&self, track: TrackIndex, number: u8) -> Option<(Descriptor, Norm)> {
        match Session::kind(track) {
            TrackKind::Drums => {
                let descriptor = self.kit.descriptor(number)?;
                Some((descriptor, self.kit.stored(number)))
            }
            TrackKind::Sampler => None,
            TrackKind::Synthesizer => {
                let envelope = ModulatorKind::Envelope.descriptor().parameters();
                let parameters = SYNTHESIZER.parameters().iter().chain(envelope);
                let mut values = parameters.chain([&AMOUNT_VALUE]);
                let descriptor = values.nth(number.into()).copied()?;
                Some((descriptor, self.synthesizer(track)?.stored(number)))
            }
        }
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

#[cfg(test)]
mod tests {
    use vave_engine::{KIT, kit::model_descriptor};
    use vave_mod::{Curve, Norm};

    use super::{HitIndex, HitKind, KitSound, SAMPLES, place};

    #[test]
    fn the_kind_of_a_hit_is_that_of_the_model_that_it_plays() {
        let Curve::Choices(names) = KIT.parameters()[0].curve() else {
            panic!("a hit chooses its sound from a list");
        };
        let mut kit = KitSound::START;
        let hit = HitIndex::default();
        for (sample, name) in (0..SAMPLES).zip(names) {
            kit.0[usize::from(place(hit, 0))] = Norm::for_choice(sample, SAMPLES);
            let first = model_descriptor(sample, 1).map_or("", |value| value.name());
            let kind = match (first, *name) {
                ("Nse level", _) => HitKind::Snare,
                (_, "808 hat cl" | "808 hat op") => HitKind::HiHat,
                (_, "808 cymbal") => HitKind::Cymbal,
                (_, "808 cowbell") => HitKind::Cowbell,
                (_, "808 clap" | "909 clap") => HitKind::Clap,
                _ => HitKind::Kick,
            };
            assert_eq!(kit.kind(hit), kind, "{name}");
        }
    }
}
