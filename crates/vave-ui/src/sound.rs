//! The values that shape the sounds of the tracks, and how a knob moves them.

use vave_dsp::oscillator::{Shape, Width};
use vave_engine::{
    KIT, SAMPLER, SYNTHESIZER, SYNTHESIZER_VOICES,
    kit::{HitEngine, HitType, choice_of, entry_of, model_descriptor},
};
use vave_mod::{Curve, Descriptor, ModuleDescriptor, Norm, Patch, Place, Unit};
use vave_seq::{MELODIC_EFFECTS, TRACKS, TrackIndex};

use crate::{Session, TrackKind};

const PARAMETERS: usize = SYNTHESIZER.parameters().len();
/// The number of the parameter `Retrigger`, which the screens show as its opposite.
pub(crate) const LEGATO: u8 = 15;
/// The numbers of the parameters `Mode` and `Unison`.
pub(crate) const MODE: u8 = 14;
pub(crate) const UNISON: u8 = 21;
/// The most voices that play one note.
const UNISON_COUNTS: u8 = match SYNTHESIZER.parameters()[UNISON as usize].curve() {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a list has at most 128 entries"
    )]
    Curve::Choices(names) => names.len() as u8,
    _ => panic!("the number of voices comes from a list"),
};
#[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
const VOICES: u8 = SYNTHESIZER_VOICES as u8;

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
/// The number of entries in the list of the shapes of an oscillator.
pub(crate) const SHAPES: u8 = 4;

const _: () = {
    let list = SYNTHESIZER.parameters()[0].curve();
    assert!(
        matches!(list, Curve::Choices(names) if names.len() == SHAPES as usize),
        "a synthesizer offers each shape"
    );
    assert!(
        Shape::ALL.len() == SHAPES as usize,
        "each entry has its shape"
    );
};

/// The share of a value that a detent moves, in percent.
const PERCENT_STEP: f32 = 0.02;

/// The parameter `Retrigger` with the names of its opposite: its first entry starts the
/// envelope again for each note.
const LEGATO_VALUE: Descriptor = Descriptor::new(
    LEGATO,
    "Legato",
    Unit::None,
    Curve::Choices(&["Off", "On"]),
    Norm::ZERO,
);

/// The sound of a synthesizer, with the parameters of [`SYNTHESIZER`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynthesizerSound([Norm; PARAMETERS]);

impl SynthesizerSound {
    /// Returns the numbers and the values of the parameters of the instrument.
    ///
    /// The function is safe to call in the audio path.
    pub fn parameters(&self) -> impl Iterator<Item = (u8, Norm)> {
        (0..).zip(self.0)
    }

    /// Returns the value of the parameter with this number as a patch keeps it, or 0 if the
    /// instrument has no such parameter.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn stored(&self, number: u8) -> Norm {
        self.0.get(usize::from(number)).copied().unwrap_or_default()
    }

    pub(crate) fn set(&mut self, number: u8, value: Norm) {
        if let Some(place) = self.0.get_mut(usize::from(number)) {
            *place = value;
        }
    }

    /// Returns a parameter of the instrument in its unit.
    pub(crate) fn value(&self, number: u8) -> f32 {
        let parameter = SYNTHESIZER.parameters().get(usize::from(number));
        parameter.map_or(0.0, |parameter| {
            applied(parameter.curve(), self.stored(number))
        })
    }

    /// Returns whether one note sounds at a time.
    pub(crate) fn is_mono(&self) -> bool {
        self.stored(MODE).choice(2) == 0
    }

    /// Returns the number of voices that play one note.
    pub(crate) fn unison(&self) -> u8 {
        self.stored(UNISON).choice(UNISON_COUNTS) + 1
    }

    /// Returns the number of notes that can sound at once.
    pub(crate) fn notes(&self) -> u8 {
        if self.is_mono() {
            1
        } else {
            VOICES / self.unison()
        }
    }

    pub(crate) fn is_on(&self, number: u8) -> bool {
        self.stored(number).choice(2) == 1
    }

    /// Returns the shape of an oscillator, whose number is `number`, at its width.
    pub(crate) fn shape(&self, number: u8) -> Shape {
        let shape = Shape::ALL.get(usize::from(self.stored(number).choice(SHAPES)));
        let width = Width::limited(self.value(number + 1));
        shape.map_or(Shape::Saw(width), |shape| shape.with_width(width))
    }

    const fn new(changes: &[(u8, Norm)]) -> Self {
        let mut values = [Norm::ZERO; PARAMETERS];
        let mut place = 0;
        while place < PARAMETERS {
            values[place] = SYNTHESIZER.parameters()[place].default_value();
            place += 1;
        }
        let mut change = 0;
        while change < changes.len() {
            values[changes[change].0 as usize] = changes[change].1;
            change += 1;
        }
        Self(values)
    }

    const fn start(
        second: (u8, Norm, u16),
        [cutoff, resonance]: [u16; 2],
        [attack, decay, sustain, release]: [u16; 4],
        mode: u8,
        level: u16,
    ) -> Self {
        Self::new(&[
            (2, Norm::for_choice(second.0, SHAPES)),
            (3, second.1),
            (4, Norm::saturating(second.2)),
            (8, Norm::saturating(cutoff)),
            (9, Norm::saturating(resonance)),
            (10, Norm::saturating(attack)),
            (11, Norm::saturating(decay)),
            (12, Norm::saturating(sustain)),
            (13, Norm::saturating(release)),
            (MODE, Norm::for_choice(mode, 2)),
            (19, Norm::saturating(level)),
        ])
    }

    /// A saw with a pulse an octave below, through a filter at 700 Hz.
    const BASS: Self = Self::start(
        (2, Norm::HALF, 8192),
        [16_866, 8217],
        [463, 6130, 19_661, 2538],
        0,
        28_399,
    );
    /// Two saws that are slightly apart, with a slow attack, through a filter at 1,800 Hz.
    const PADS: Self = Self::start(
        (1, Norm::ONE, 16_439),
        [21_345, 2516],
        [5181, 10_362, 26_214, 9268],
        1,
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
    /// A tone with frequency modulation, and noise.
    Fm,
    /// Noise.
    Noise,
}

/// The number of values in a [`SoundPart`].
pub(crate) const PART_VALUES: usize = 6;

/// One half of the values that the sound of a hit sets, which are all but `Level`, `Pan`, and
/// `Choke`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SoundPart {
    First,
    Second,
}

impl SoundPart {
    pub(crate) const ALL: [Self; 2] = [Self::First, Self::Second];

    /// Returns the numbers of the values, counted from the hit. The first one is what it plays.
    const fn numbers(self) -> [u8; PART_VALUES] {
        match self {
            Self::First => [0, 1, 2, 3, 4, 5],
            Self::Second => [6, 7, 8, 9, 12, 13],
        }
    }

    /// Returns the hit and the part that a value of the kit belongs to, if it is in one.
    pub(crate) fn of_value(number: u8) -> Option<(HitIndex, Self)> {
        let (hit, number) = HitIndex::of_value(number)?;
        let mut parts = Self::ALL.into_iter();
        let part = parts.find(|part| part.numbers().contains(&number))?;
        Some((hit, part))
    }

    /// Returns the number in the kit of the first value that differs.
    pub(crate) fn first_change(
        self,
        hit: HitIndex,
        old: [Norm; PART_VALUES],
        new: [Norm; PART_VALUES],
    ) -> Option<u8> {
        let values = self.numbers().into_iter().zip(old).zip(new);
        let mut changed = values.filter(|((_, old), new)| old != new);
        changed.next().map(|((number, _), _)| place(hit, number))
    }
}

/// Returns the entry of the type that lies `detents` further in the list. It keeps the engine if
/// this has a sound for the type, and otherwise takes the first one that has.
pub(crate) fn with_type((hit, engine): (HitType, HitEngine), detents: i8) -> Option<u8> {
    let place = HitType::ALL.iter().position(|other| *other == hit)?;
    let place = place.saturating_add_signed(detents.into());
    let hit = *HitType::ALL.get(place.min(HitType::ALL.len() - 1))?;
    let mut engines = [engine].into_iter().chain(HitEngine::ALL);
    engines.find_map(|engine| entry_of(hit, engine))
}

/// Returns the entry of the engine that lies `detents` further among those that have a sound for
/// the type.
pub(crate) fn with_engine((hit, engine): (HitType, HitEngine), detents: i8) -> Option<u8> {
    let entries = HitEngine::ALL.map(|engine| entry_of(hit, engine));
    let is_here = |engine: &HitEngine| entry_of(hit, *engine).is_some();
    let before = HitEngine::ALL.iter().take_while(|other| **other != engine);
    let place = before.copied().filter(is_here).count();
    let last = entries.iter().flatten().count().checked_sub(1)?;
    let place = place.saturating_add_signed(detents.into()).min(last);
    entries.into_iter().flatten().nth(place)
}

/// The sound of a drum kit, with the parameters of [`KIT`]. The numbers of a hit
/// are those of its first one, from 0 to 14.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitSound([Norm; KIT_VALUES]);

impl KitSound {
    /// Returns the numbers and the values of the parameters of the instrument. It also returns
    /// some numbers for which the instrument has no parameter.
    ///
    /// The function is safe to call in the audio path.
    pub fn parameters(&self) -> impl Iterator<Item = (u8, Norm)> {
        (0..).zip(self.0)
    }

    /// Returns what makes the sound of a hit.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn kind(&self, hit: HitIndex) -> HitKind {
        match self.choice(hit) {
            (_, HitEngine::Fm) => HitKind::Fm,
            (_, HitEngine::Noise) => HitKind::Noise,
            (HitType::Kick, _) | (HitType::Tom, HitEngine::Tr808) => HitKind::Kick,
            (HitType::Snare | HitType::Rim | HitType::Claves | HitType::Tom, _) => HitKind::Snare,
            (HitType::ClosedHat | HitType::OpenHat, _) => HitKind::HiHat,
            (HitType::Cymbal, _) => HitKind::Cymbal,
            (HitType::Cowbell, _) => HitKind::Cowbell,
            (HitType::Clap, _) => HitKind::Clap,
        }
    }

    /// Returns the type and the engine of a hit.
    pub(crate) fn choice(&self, hit: HitIndex) -> (HitType, HitEngine) {
        choice_of(self.sample(hit)).unwrap_or((HitType::Kick, HitEngine::Tr808))
    }

    /// Returns a part of what the sound of a hit sets.
    pub(crate) fn part(&self, (hit, part): (HitIndex, SoundPart)) -> [Norm; PART_VALUES] {
        part.numbers().map(|number| self.stored(place(hit, number)))
    }

    /// Replaces a part of what the sound of a hit sets, and returns the old values.
    pub(crate) fn replace_part(
        &mut self,
        (hit, part): (HitIndex, SoundPart),
        values: [Norm; PART_VALUES],
    ) -> [Norm; PART_VALUES] {
        let old = self.part((hit, part));
        for (number, value) in part.numbers().into_iter().zip(values) {
            if let Some(stored) = self.0.get_mut(usize::from(place(hit, number))) {
                *stored = value;
            }
        }
        old
    }

    /// Returns the values that an entry of the list of sounds starts with. A value that the
    /// entry does not read stays as it is.
    pub(crate) fn start_values(
        &self,
        (hit, part): (HitIndex, SoundPart),
        entry: u8,
    ) -> [Norm; PART_VALUES] {
        part.numbers().map(|number| {
            if number == 0 {
                return Norm::for_choice(entry, SAMPLES);
            }
            model_descriptor(entry, number).map_or_else(
                || self.stored(place(hit, number)),
                |parameter| parameter.default_value(),
            )
        })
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

    fn applied(&self, number: u8) -> f32 {
        self.in_unit(number, self.stored(number))
    }

    /// Returns what a stored value would be in the unit of the parameter with this number.
    pub(crate) fn in_unit(&self, number: u8, stored: Norm) -> f32 {
        let descriptor = self.descriptor(number);
        descriptor.map_or(0.0, |descriptor| applied(descriptor.curve(), stored))
    }

    fn sample(&self, hit: HitIndex) -> u8 {
        self.stored(place(hit, 0)).choice(SAMPLES)
    }

    /// Returns the value of the parameter with this number as a patch keeps it, or 0 if the
    /// instrument has no such parameter.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn stored(&self, number: u8) -> Norm {
        self.0.get(usize::from(number)).copied().unwrap_or_default()
    }

    /// Returns what describes a value for the model that its hit plays.
    pub(crate) fn descriptor(&self, number: u8) -> Option<Descriptor> {
        let of_model = || {
            let (hit, of_hit) = HitIndex::of_value(number).filter(|_| number != KIT_PITCH)?;
            model_descriptor(self.sample(hit), of_hit)
        };
        of_model().or_else(|| Self::parameter(number))
    }

    /// Returns what describes a value in a patch, where it is the same for every model.
    pub(crate) fn parameter(number: u8) -> Option<Descriptor> {
        if number == KIT_PITCH {
            return KIT.parameters().last().copied();
        }
        let (hit, of_hit) = HitIndex::of_value(number)?;
        let place = usize::from(hit.number()) * usize::from(HIT_NUMBERS - 1) + usize::from(of_hit);
        KIT.parameters().get(place).copied()
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "both lists have at most 95 entries"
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

    pub(crate) const fn kit_mut(&mut self) -> &mut KitSound {
        &mut self.kit
    }

    /// Returns the sound of a synthesizer track, or `None` for another track.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn synthesizer(&self, track: TrackIndex) -> Option<&SynthesizerSound> {
        let number = usize::from(track.number()).checked_sub(TRACKS - self.synthesizers.len())?;
        self.synthesizers.get(number)
    }

    /// Returns whether a track has the same sound in `other`. This holds for every sampler.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn is_same_track(&self, other: &Self, track: TrackIndex) -> bool {
        match Session::kind(track) {
            TrackKind::Drums => self.kit == other.kit,
            TrackKind::Sampler => true,
            TrackKind::Synthesizer => self.synthesizer(track) == other.synthesizer(track),
        }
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
                let descriptor = if number == LEGATO {
                    LEGATO_VALUE
                } else {
                    *SYNTHESIZER.parameters().get(usize::from(number))?
                };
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

    /// Returns whether a patch has the instrument of a track, and no value that no screen shows,
    /// which a note effect or a sampler can have.
    pub(crate) fn can_read(track: TrackIndex, patch: &Patch) -> bool {
        let instrument = match Session::kind(track) {
            TrackKind::Drums => &KIT,
            TrackKind::Sampler => &SAMPLER,
            TrackKind::Synthesizer => &SYNTHESIZER,
        };
        let module = patch.module(Place::Instrument);
        let kind = Session::kind(track);
        let effects = patch.module(Place::NoteEffects);
        module.map(ModuleDescriptor::kind) == Some(instrument.kind())
            && (kind != TrackKind::Sampler || has_defaults(patch, Place::Instrument))
            && effects.is_none_or(|effects| {
                kind == TrackKind::Synthesizer && effects.kind() == MELODIC_EFFECTS.kind()
            })
            && has_defaults(patch, Place::NoteEffects)
    }

    /// Takes the sound of a track from its patch.
    pub(crate) fn read(&mut self, track: TrackIndex, patch: &Patch) {
        for (descriptor, parameter) in patch.parameters(Place::Instrument) {
            self.replace(track, descriptor.number(), patch.base(parameter));
        }
    }

    /// Returns whether one of knobs 1 to 4 changes a value. PRESETS and ALGORITHM choose what a
    /// hit plays.
    pub(crate) fn can_turn(track: TrackIndex, number: u8) -> bool {
        Session::kind(track) != TrackKind::Drums || !number.is_multiple_of(HIT_NUMBERS)
    }
}

fn has_defaults(patch: &Patch, place: Place) -> bool {
    let mut parameters = patch.parameters(place);
    parameters.all(|(descriptor, parameter)| patch.base(parameter) == descriptor.default_value())
}

/// Returns the value of a curve in its unit.
pub(crate) fn applied(curve: Curve, value: Norm) -> f32 {
    curve.apply(vave_mod::Sum::new(value.to_f32()))
}

/// Returns whether a value without a unit is a difference or a threshold in decibels, which a
/// share, a side, or an angle never exceeds.
pub(crate) fn is_decibels(parameter: &Descriptor) -> bool {
    parameter.unit() == Unit::None
        && matches!(parameter.curve(), Curve::Linear { min, max } if max - min > 10.0)
}

/// Moves a value by a number of detents.
///
/// A detent is an entry of a list, a semitone of a pitch or of a frequency, 2 % of a share,
/// half a decibel, or 1/128 of the range of a time. The first detent of a value that lies
/// between two such places leads to a round number.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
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
            } else if is_decibels(parameter) {
                0.5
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
    norm((moved - first) / count)
}

/// Returns the stored value that is nearest to a place from 0 to 1.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the product lies between 0 and the largest value"
)]
pub(crate) fn norm(place: f32) -> Norm {
    Norm::saturating((place.clamp(0.0, 1.0) * f32::from(Norm::ONE.steps()) + 0.5) as u16)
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
            let first = model_descriptor(sample, 7).map_or("", |value| value.name());
            let kind = match (first, *name) {
                ("Ratio", _) => HitKind::Snare,
                (_, "808 hat cl" | "808 hat op") => HitKind::HiHat,
                (_, "808 cymbal") => HitKind::Cymbal,
                (_, "808 cowbell") => HitKind::Cowbell,
                (_, "808 clap" | "909 clap") => HitKind::Clap,
                (_, name) if name.starts_with("FM ") => HitKind::Fm,
                (_, name) if name.starts_with("Nse ") => HitKind::Noise,
                _ => HitKind::Kick,
            };
            assert_eq!(kit.kind(hit), kind, "{name}");
        }
    }
}
