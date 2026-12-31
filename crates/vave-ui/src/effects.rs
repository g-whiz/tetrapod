//! The insert effects of the tracks, and the settings of the delay and the reverb.

use vave_engine::{COMPRESSOR, DISTORTION, EQ, FILTER, GATE, MIXER, RING_MODULATOR};
use vave_mod::{
    Curve, Descriptor, INSERT_PARAMETERS, INSERTS, InsertIndex, ModuleDescriptor, Norm, Patch,
    Place,
};
use vave_seq::{OTHER_BYTES, TRACKS, TrackIndex};

use crate::{pages::Knobs, sound};

/// The number of the parameter that switches an insert effect.
pub(crate) const ON: u8 = 0;

/// The number of values that the delay and the reverb have together.
pub(crate) const SEND_VALUES: usize = 6;

/// The values that a step of the undo keeps together.
const PART: usize = OTHER_BYTES / 2;
pub(crate) const PARTS: u8 = 3;
const _: () = assert!(
    PART * PARTS as usize >= INSERT_PARAMETERS && PART == SEND_VALUES,
    "the undo keeps every value of an effect"
);

/// The pages of the delay and of the reverb.
pub(crate) const SEND_PAGES: [Knobs; 2] = [
    [Some(0), Some(1), Some(2), Some(3)],
    [Some(4), Some(5), None, None],
];

/// A kind of insert effect.
#[expect(
    clippy::exhaustive_enums,
    reason = "a player of the effects has to know every kind"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectKind {
    /// A filter.
    Filter,
    /// A distortion.
    Distortion,
    /// An equalizer with four bands.
    Eq,
    /// A compressor.
    Compressor,
    /// A gate.
    Gate,
    /// A ring modulator.
    RingModulator,
}

impl EffectKind {
    pub(crate) const ALL: [Self; 6] = [
        Self::Filter,
        Self::Distortion,
        Self::Eq,
        Self::Compressor,
        Self::Gate,
        Self::RingModulator,
    ];

    /// Returns the module of the engine that describes the parameters.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn module(self) -> &'static ModuleDescriptor {
        match self {
            Self::Filter => &FILTER,
            Self::Distortion => &DISTORTION,
            Self::Eq => &EQ,
            Self::Compressor => &COMPRESSOR,
            Self::Gate => &GATE,
            Self::RingModulator => &RING_MODULATOR,
        }
    }

    /// Returns the number of the share of the changed sound in the output.
    pub(crate) const fn mix(self) -> u8 {
        match self {
            Self::RingModulator => ring_modulator::MIX,
            Self::Filter => filter::MIX,
            Self::Distortion => distortion::MIX,
            Self::Gate => gate::MIX,
            Self::Compressor => compressor::MIX,
            Self::Eq => eq::MIX,
        }
    }

    /// Returns the numbers of the values that change the picture of the effect.
    pub(crate) const fn drawn(self) -> &'static [u8] {
        match self {
            Self::Filter => &[filter::CUTOFF, filter::RESONANCE],
            Self::Distortion => &[distortion::DRIVE, distortion::BIAS, distortion::MIX],
            Self::Eq => &[
                eq::LOW_FREQUENCY,
                eq::LOW_GAIN,
                eq::FIRST_FREQUENCY,
                eq::FIRST_GAIN,
                eq::FIRST_WIDTH,
                eq::SECOND_FREQUENCY,
                eq::SECOND_GAIN,
                eq::SECOND_WIDTH,
                eq::HIGH_FREQUENCY,
                eq::HIGH_GAIN,
            ],
            Self::Compressor => &[
                compressor::THRESHOLD,
                compressor::RATIO,
                compressor::KNEE,
                compressor::MAKEUP,
            ],
            Self::Gate => &[
                gate::THRESHOLD,
                gate::FLOOR,
                gate::ATTACK,
                gate::HOLD,
                gate::RELEASE,
            ],
            Self::RingModulator => &[ring_modulator::FREQUENCY, ring_modulator::MIX],
        }
    }

    /// Returns the pages, each with the numbers of the values for knobs 1 to 4.
    pub(crate) const fn pages(self) -> &'static [Knobs] {
        match self {
            Self::Filter => &[
                [Some(1), Some(2), Some(3), Some(4)],
                [None, None, None, Some(5)],
            ],
            Self::Distortion => &[
                [Some(2), Some(3), Some(4), Some(5)],
                [Some(6), None, None, None],
            ],
            Self::RingModulator => &[[Some(1), Some(2), None, None]],
            Self::Eq => &[
                [Some(2), Some(4), Some(7), Some(10)],
                [Some(1), Some(3), Some(6), Some(9)],
                [None, Some(5), Some(8), Some(11)],
                [Some(12), Some(13), Some(14), Some(15)],
            ],
            Self::Compressor => &[
                [Some(1), Some(2), Some(3), Some(6)],
                [Some(4), Some(5), None, Some(7)],
            ],
            Self::Gate => &[
                [Some(1), Some(3), Some(4), Some(5)],
                [Some(2), None, None, Some(6)],
            ],
        }
    }
}

/// The numbers of the parameters of the effects, each kind in a module of its own.
pub(crate) mod filter {
    pub(crate) const TYPE: u8 = 1;
    pub(crate) const CUTOFF: u8 = 2;
    pub(crate) const RESONANCE: u8 = 3;
    pub(crate) const SLOPE: u8 = 4;
    pub(crate) const MIX: u8 = 5;
}

pub(crate) mod distortion {
    pub(crate) const TYPE: u8 = 1;
    pub(crate) const DRIVE: u8 = 2;
    pub(crate) const BIAS: u8 = 3;
    pub(crate) const TONE: u8 = 4;
    pub(crate) const MIX: u8 = 5;
    pub(crate) const LEVEL: u8 = 6;
}

/// The lowest and the highest band have a frequency and a gain, and the two between them a width
/// too. Every band has a type.
pub(crate) mod eq {
    pub(crate) const LOW_FREQUENCY: u8 = 1;
    pub(crate) const LOW_GAIN: u8 = 2;
    pub(crate) const FIRST_FREQUENCY: u8 = 3;
    pub(crate) const FIRST_GAIN: u8 = 4;
    pub(crate) const FIRST_WIDTH: u8 = 5;
    pub(crate) const SECOND_FREQUENCY: u8 = 6;
    pub(crate) const SECOND_GAIN: u8 = 7;
    pub(crate) const SECOND_WIDTH: u8 = 8;
    pub(crate) const HIGH_FREQUENCY: u8 = 9;
    pub(crate) const HIGH_GAIN: u8 = 10;
    pub(crate) const MIX: u8 = 11;
    pub(crate) const LOW_TYPE: u8 = 12;
    pub(crate) const FIRST_TYPE: u8 = 13;
    pub(crate) const SECOND_TYPE: u8 = 14;
    pub(crate) const HIGH_TYPE: u8 = 15;
}

pub(crate) mod compressor {
    pub(crate) const THRESHOLD: u8 = 1;
    pub(crate) const RATIO: u8 = 2;
    pub(crate) const KNEE: u8 = 3;
    pub(crate) const ATTACK: u8 = 4;
    pub(crate) const RELEASE: u8 = 5;
    pub(crate) const MAKEUP: u8 = 6;
    pub(crate) const MIX: u8 = 7;
}

pub(crate) mod gate {
    pub(crate) const THRESHOLD: u8 = 1;
    pub(crate) const FLOOR: u8 = 2;
    pub(crate) const ATTACK: u8 = 3;
    pub(crate) const HOLD: u8 = 4;
    pub(crate) const RELEASE: u8 = 5;
    pub(crate) const MIX: u8 = 6;
}

pub(crate) mod ring_modulator {
    pub(crate) const FREQUENCY: u8 = 1;
    pub(crate) const MIX: u8 = 2;
}

/// The insert effect in a slot of a track, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    kind: Option<EffectKind>,
    /// The values at the places of their numbers. Those without a parameter are 0.
    values: [Norm; INSERT_PARAMETERS],
}

impl Effect {
    const NONE: Self = Self {
        kind: None,
        values: [Norm::ZERO; INSERT_PARAMETERS],
    };

    /// Returns an effect with the defaults of the engine.
    pub(crate) fn new(kind: Option<EffectKind>) -> Self {
        let mut effect = Self { kind, ..Self::NONE };
        let parameters = kind.map_or(&[][..], |kind| kind.module().parameters());
        for (value, parameter) in effect.values.iter_mut().zip(parameters) {
            *value = parameter.default_value();
        }
        effect
    }

    /// Returns the kind of the effect, or `None` for an empty slot.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn kind(&self) -> Option<EffectKind> {
        self.kind
    }

    /// Returns the numbers and the values of the parameters, the switch included. An empty slot
    /// has none.
    ///
    /// The function is safe to call in the audio path.
    pub fn parameters(&self) -> impl Iterator<Item = (u8, Norm)> {
        let parameters = self.kind.map_or(&[][..], |kind| kind.module().parameters());
        let numbers = parameters.iter().map(Descriptor::number);
        numbers.zip(self.values)
    }

    /// Returns whether the slot has an effect that is on.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.kind.is_some() && self.stored(ON).choice(2) == 0
    }

    /// Returns the number of the mix, if the slot has an effect that is on.
    pub(crate) fn mix(&self) -> Option<u8> {
        self.kind.filter(|_| self.is_on()).map(EffectKind::mix)
    }

    pub(crate) fn stored(&self, number: u8) -> Norm {
        let value = self.values.get(usize::from(number));
        value.copied().unwrap_or_default()
    }

    /// Returns the entry of a list that the parameter with this number selects, or 0.
    pub(crate) fn choice(&self, number: u8) -> u8 {
        match self.get(number) {
            Some((parameter, stored)) => match parameter.curve() {
                Curve::Choices(names) => {
                    stored.choice(u8::try_from(names.len()).unwrap_or(u8::MAX))
                }
                _ => 0,
            },
            None => 0,
        }
    }

    /// Returns a value in its unit, or 0 for one that the kind does not have.
    pub(crate) fn value(&self, number: u8) -> f32 {
        self.get(number).map_or(0.0, |(parameter, stored)| {
            sound::applied(parameter.curve(), stored)
        })
    }

    /// Returns the value with this number, and what describes it.
    pub(crate) fn get(&self, number: u8) -> Option<(&'static Descriptor, Norm)> {
        let parameters = self.kind?.module().parameters();
        let descriptor = parameters.get(usize::from(number))?;
        Some((descriptor, self.stored(number)))
    }

    /// Returns the same effect with another value.
    pub(crate) fn with(mut self, number: u8, value: Norm) -> Self {
        self.set(number, value);
        self
    }

    pub(crate) fn set(&mut self, number: u8, value: Norm) {
        if let Some(place) = self.values.get_mut(usize::from(number)) {
            *place = value;
        }
    }
}

/// A part of the effects that the undo keeps as one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectPart {
    Kind(TrackIndex, InsertIndex),
    Values(TrackIndex, InsertIndex, Third),
    /// The values of the delay and the reverb.
    Sends,
}

/// The three parts of the values of an insert effect. The last one is not full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Third {
    First,
    Second,
    Last,
}

impl EffectPart {
    /// Returns the parts of a slot, which together hold all of it.
    pub(crate) fn of_slot(track: TrackIndex, slot: InsertIndex) -> [Self; 1 + PARTS as usize] {
        [
            Self::Kind(track, slot),
            Self::Values(track, slot, Third::First),
            Self::Values(track, slot, Third::Second),
            Self::Values(track, slot, Third::Last),
        ]
    }
}

/// The insert effects of every track, with the settings of the delay and the reverb that all
/// tracks share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effects {
    slots: [[Effect; INSERTS]; TRACKS],
    sends: [Norm; SEND_VALUES],
}

impl Default for Effects {
    /// Returns the effects of a new session.
    fn default() -> Self {
        Self::START
    }
}

/// Returns the effect of a patch in a slot, if a screen shows it.
fn kind_in(patch: &Patch, place: Place) -> Option<EffectKind> {
    let module = patch.module(place)?.kind();
    let mut kinds = EffectKind::ALL.into_iter();
    kinds.find(|kind| kind.module().kind() == module)
}

impl Effects {
    /// Empty slots, and the delay and the reverb with the defaults of the engine.
    pub(crate) const START: Self = {
        let mut sends = [Norm::ZERO; SEND_VALUES];
        let mut place = 0;
        while place < SEND_VALUES {
            let parameter = &MIXER.parameters()[place];
            assert!(
                parameter.number() as usize == place,
                "the settings of the sends come first in the mixer"
            );
            sends[place] = parameter.default_value();
            place += 1;
        }
        Self {
            slots: [[Effect::NONE; INSERTS]; TRACKS],
            sends,
        }
    };

    /// Returns the slots of a track in the order of the sound.
    ///
    /// The function is safe to call in the audio path.
    pub fn slots(&self, track: TrackIndex) -> impl Iterator<Item = (InsertIndex, &Effect)> {
        let slots = self.slots.get(usize::from(track.number()));
        InsertIndex::all().zip(slots.into_iter().flatten())
    }

    /// Returns whether a track has the same effects in `other`.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn is_same_track(&self, other: &Self, track: TrackIndex) -> bool {
        self.slots(track).eq(other.slots(track))
    }

    /// Returns the values of the delay and the reverb with their numbers in the mixer of the
    /// engine.
    ///
    /// The function is safe to call in the audio path.
    pub fn sends(&self) -> impl Iterator<Item = (u8, Norm)> {
        (0..).zip(self.sends)
    }

    pub(crate) fn slot(&self, track: TrackIndex, slot: InsertIndex) -> Effect {
        let slots = self.slots.get(usize::from(track.number()));
        let effect = slots.and_then(|slots| slots.get(usize::from(slot.number())));
        effect.copied().unwrap_or(Effect::NONE)
    }

    fn slot_mut(&mut self, track: TrackIndex, slot: InsertIndex) -> Option<&mut Effect> {
        let slots = self.slots.get_mut(usize::from(track.number()))?;
        slots.get_mut(usize::from(slot.number()))
    }

    pub(crate) fn set_slot(&mut self, track: TrackIndex, slot: InsertIndex, effect: Effect) {
        if let Some(place) = self.slot_mut(track, slot) {
            *place = effect;
        }
    }

    /// Returns whether each insert effect of a patch has a screen.
    pub(crate) fn can_read(patch: &Patch) -> bool {
        InsertIndex::all().all(|slot| {
            let place = Place::Insert(slot);
            patch.module(place).is_none() || kind_in(patch, place).is_some()
        })
    }

    /// Takes the insert effects of a track from its patch.
    pub(crate) fn read(&mut self, track: TrackIndex, patch: &Patch) {
        for slot in InsertIndex::all() {
            let place = Place::Insert(slot);
            let mut effect = Effect::new(kind_in(patch, place));
            for (descriptor, parameter) in patch.parameters(place) {
                effect = effect.with(descriptor.number(), patch.base(parameter));
            }
            self.set_slot(track, slot, effect);
        }
    }

    /// Returns the same effects with another value of the delay or the reverb. A number that
    /// neither of them has changes nothing.
    #[must_use]
    pub fn with_send(mut self, number: u8, value: Norm) -> Self {
        self.set_send(number, value);
        self
    }

    /// Returns the value of the delay or the reverb with this number, and what describes it.
    pub(crate) fn send(&self, number: u8) -> Option<(Descriptor, Norm)> {
        let place = usize::from(number);
        let value = self.sends.get(place)?;
        Some((*MIXER.parameters().get(place)?, *value))
    }

    pub(crate) fn set_send(&mut self, number: u8, value: Norm) {
        if let Some(place) = self.sends.get_mut(usize::from(number)) {
            *place = value;
        }
    }

    /// Returns a part as the undo keeps it.
    pub(crate) fn part(&self, part: EffectPart) -> [u8; OTHER_BYTES] {
        let mut bytes = [0; OTHER_BYTES];
        let effect;
        let values = match part {
            EffectPart::Kind(track, slot) => {
                let kind = self.slot(track, slot).kind;
                bytes[0] = kind.map_or(0, |kind| kind as u8 + 1);
                return bytes;
            }
            EffectPart::Values(track, slot, third) => {
                effect = self.slot(track, slot);
                effect.values.chunks(PART).nth(third as usize)
            }
            EffectPart::Sends => Some(&self.sends[..]),
        };
        let values = values.into_iter().flatten();
        for (pair, value) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(values) {
            *pair = value.steps().to_le_bytes();
        }
        bytes
    }

    /// Puts a part back that [`part`](Self::part) returned, and returns the present one.
    pub(crate) fn exchange(
        &mut self,
        part: EffectPart,
        bytes: [u8; OTHER_BYTES],
    ) -> [u8; OTHER_BYTES] {
        let old = self.part(part);
        let values = match part {
            EffectPart::Kind(track, slot) => {
                if let Some(effect) = self.slot_mut(track, slot) {
                    let kind = usize::from(bytes[0]).checked_sub(1);
                    effect.kind = kind.and_then(|kind| EffectKind::ALL.get(kind)).copied();
                }
                return old;
            }
            EffectPart::Values(track, slot, third) => self
                .slot_mut(track, slot)
                .and_then(|effect| effect.values.chunks_mut(PART).nth(third as usize)),
            EffectPart::Sends => Some(&mut self.sends[..]),
        };
        for (value, pair) in values.into_iter().flatten().zip(bytes.as_chunks::<2>().0) {
            *value = Norm::saturating(u16::from_le_bytes(*pair));
        }
        old
    }
}

#[cfg(test)]
mod tests {
    use vave_mod::{InsertIndex, Norm};
    use vave_seq::TrackIndex;

    use super::{Effect, EffectKind, EffectPart, Effects, ON, SEND_PAGES, SEND_VALUES};

    #[test]
    fn every_value_but_the_switch_and_the_type_of_a_distortion_has_one_knob() {
        for kind in EffectKind::ALL {
            let knobs = kind.pages().as_flattened().iter().flatten();
            let mut numbers = [0; super::INSERT_PARAMETERS];
            let mut count = 0;
            for number in knobs {
                numbers[count] = *number;
                count += 1;
            }
            numbers[..count].sort_unstable();
            let declared = kind.module().parameters().iter();
            let declared = declared.map(vave_mod::Descriptor::number);
            let is_type =
                |number| kind == EffectKind::Distortion && number == super::distortion::TYPE;
            assert!(
                declared
                    .filter(|number| *number != ON && !is_type(*number))
                    .eq(numbers[..count].iter().copied()),
                "{kind:?}"
            );
        }
        let sends = SEND_PAGES.as_flattened().iter().flatten().copied();
        assert!(sends.eq(0..u8::try_from(SEND_VALUES).unwrap()));
    }

    #[test]
    fn the_parts_of_a_slot_bring_all_of_it_back() {
        let (track, slot) = (TrackIndex::new(2).unwrap(), InsertIndex::new(1).unwrap());
        let mut effects = Effects::START;
        let last = u8::try_from(super::INSERT_PARAMETERS).unwrap() - 1;
        let eq = Effect::new(Some(EffectKind::Eq)).with(10, Norm::ONE);
        let eq = eq.with(last, Norm::HALF);
        effects.set_slot(track, slot, eq);
        effects.set_send(5, Norm::HALF);
        let before = effects;
        let mut parts = EffectPart::of_slot(track, slot).map(|part| (part, before.part(part)));
        effects.set_slot(track, slot, Effect::NONE);
        let without = effects;
        for expected in [before, without] {
            for (part, bytes) in &mut parts {
                *bytes = effects.exchange(*part, *bytes);
            }
            assert_eq!(effects, expected);
        }
        let sends = effects.exchange(EffectPart::Sends, [0; 12]);
        assert_eq!(effects.send(5).unwrap().1, Norm::ZERO);
        effects.exchange(EffectPart::Sends, sends);
        assert_eq!(effects, without);
    }
}
