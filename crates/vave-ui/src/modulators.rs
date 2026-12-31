//! The modulators and the macros of the tracks and what they move, and the pages that show them.

use vave_engine::{
    SAMPLER_CYCLE, SAMPLER_LENGTH, SAMPLER_LEVEL, SAMPLER_PAN, SAMPLER_PITCH, chops::ChopSettings,
};
use vave_mod::{
    Access, Amount, CONNECTIONS, Connection as PatchConnection, ConnectionIndex, Curve, Descriptor,
    InsertIndex, MACROS, MacroIndex, ModulatorKind, Norm, Patch, Place, Polarity, SLOT_PARAMETERS,
    SLOTS, STEPS, SlotIndex, Source,
    modulator_numbers::{envelope, lfo, random, steps},
};
use vave_seq::{OTHER_BYTES, TRACKS, TrackIndex};

use crate::{MixerRow, Session, TrackKind, chop::ChopValue};

const KINDS: usize = ModulatorKind::ALL.len();

/// The amount that a detent adds to a connection, and to a bipolar step.
const ASSIGNED: i16 = Amount::ONE.steps() / 100;
const STEP: i16 = Amount::ONE.steps() / 20;

type Values = [Norm; SLOT_PARAMETERS];

/// One of the four modulators of a track.
///
/// Each kind keeps its own values, so that a change of the kind loses nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModulatorSettings {
    kind: ModulatorKind,
    values: [Values; KINDS],
    steps: [Amount; STEPS],
}

impl ModulatorSettings {
    const START: Self = Self {
        kind: ModulatorKind::Lfo,
        values: {
            let mut values = [[Norm::ZERO; SLOT_PARAMETERS]; KINDS];
            let mut kind = 0;
            while kind < KINDS {
                let parameters = ModulatorKind::ALL[kind].descriptor().parameters();
                let mut place = 0;
                while place < parameters.len() {
                    values[kind][place] = parameters[place].default_value();
                    place += 1;
                }
                kind += 1;
            }
            values
        },
        steps: [Amount::ZERO; STEPS],
    };

    /// Returns the kind of the modulator.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn kind(&self) -> ModulatorKind {
        self.kind
    }

    /// Returns the values of the parameters of its kind, in the order of their table.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn values(&self) -> &[Norm; SLOT_PARAMETERS] {
        const NONE: &Values = &[Norm::ZERO; SLOT_PARAMETERS];
        self.values.get(self.kind as usize).unwrap_or(NONE)
    }

    /// Returns the values of the steps, which only the steps modulator plays.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn steps(&self) -> &[Amount; STEPS] {
        &self.steps
    }

    /// Returns the entry of a list that a setting selects, or 0 if the kind does not have it.
    pub(crate) fn choice(&self, setting: Setting) -> u8 {
        parameter(self.kind, setting).map_or(0, |descriptor| match descriptor.curve() {
            Curve::Choices(names) => {
                let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
                self.value(descriptor).choice(count)
            }
            _ => 0,
        })
    }

    /// Returns the lowest and the highest output.
    fn outputs(&self) -> (f32, f32) {
        let most =
            parameter(self.kind, Setting::Range).map_or(1.0, |range| self.value(range).to_f32());
        let least = match self.polarity() {
            Polarity::Bipolar => -most,
            Polarity::Unipolar => 0.0,
        };
        (least, most)
    }

    pub(crate) fn polarity(&self) -> Polarity {
        if self.choice(Setting::Polarity) == 1 {
            Polarity::Unipolar
        } else {
            Polarity::Bipolar
        }
    }

    pub(crate) fn value(&self, parameter: &Descriptor) -> Norm {
        let value = self.values().get(usize::from(parameter.number()));
        value.copied().unwrap_or_default()
    }
}

/// A parameter in the patch of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Destination {
    pub(crate) place: Place,
    /// The number of the parameter in the table of its module.
    pub(crate) number: u8,
}

impl Destination {
    pub(crate) const fn of_instrument(number: u8) -> Self {
        Self {
            place: Place::Instrument,
            number,
        }
    }

    pub(crate) const fn of_channel(row: MixerRow) -> Self {
        Self {
            place: Place::Channel,
            number: row.number(),
        }
    }

    /// Returns the parameter that a modulator moves on the card of a value in the sound of a
    /// track. For the pitch, the level, the pan, the cycle, and the length of a chop, it is the one
    /// of the sampler, which moves all chops. The other values of a chop have none.
    pub(crate) fn of_value(track: TrackIndex, number: u8) -> Option<Self> {
        if Session::kind(track) != TrackKind::Sampler {
            return Some(Self::of_instrument(number));
        }
        let setting = ChopValue::from_number(number).setting;
        let mut parameters = OF_ALL_CHOPS.iter();
        let (_, number) = parameters.find(|(of_chop, _)| *of_chop == setting)?;
        Some(Self::of_instrument(*number))
    }

    /// Returns the setting of a chop that stands for a parameter of the sampler.
    pub(crate) fn setting_of_chop(self) -> Option<u8> {
        let mut parameters = OF_ALL_CHOPS.iter();
        let (setting, _) = parameters.find(|(_, number)| *number == self.number)?;
        Some(*setting)
    }
}

/// The settings of a chop that a modulator moves, each with the parameter of the sampler that moves
/// it for all chops.
const OF_ALL_CHOPS: [(u8, u8); 5] = [
    (ChopSettings::LEVEL, SAMPLER_LEVEL),
    (ChopSettings::PITCH, SAMPLER_PITCH),
    (ChopSettings::PAN, SAMPLER_PAN),
    (ChopSettings::CYCLE, SAMPLER_CYCLE),
    (ChopSettings::LENGTH, SAMPLER_LENGTH),
];

/// Returns whether a modulator can move a parameter.
pub(crate) fn is_movable(parameter: &Descriptor) -> bool {
    parameter.access() == Access::Modulated && !matches!(parameter.curve(), Curve::Choices(_))
}

/// Returns what the user can assign on a track, in the order in which a knob passes it: the
/// modulators, the macros, and the key tracking.
///
/// Only a synthesizer has key tracking, because the number of a note on the other tracks chooses a
/// hit or a chop and is no pitch.
pub(crate) fn sources(kind: TrackKind) -> impl Iterator<Item = Source> + Clone {
    let of_note = (kind == TrackKind::Synthesizer).then_some(Source::KeyTracking);
    let macros = MacroIndex::all().map(Source::Macro);
    SlotIndex::all()
        .map(Source::Slot)
        .chain(macros)
        .chain(of_note)
}

/// The movement of a parameter by a modulator, a macro, or the key tracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assignment {
    source: Source,
    destination: Destination,
    amount: Amount,
}

impl Assignment {
    /// Returns what moves the parameter.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn source(self) -> Source {
        self.source
    }

    /// Returns the place of the module whose parameter moves, and the number of the parameter.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn target(self) -> (Place, u8) {
        (self.destination.place, self.destination.number)
    }

    /// Returns how far the parameter moves, as a part of its range.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn amount(self) -> Amount {
        self.amount
    }

    /// Returns what a connection in the patch of a track does, or `None` for one that no screen
    /// shows.
    fn read(connection: PatchConnection, kind: TrackKind, patch: &Patch) -> Option<Self> {
        let source = sources(kind).find(|source| *source == connection.source())?;
        let target = connection.target();
        let destination = Destination {
            place: Place::of(target),
            number: patch.descriptor(target)?.number(),
        };
        connection.scaling().is_none().then_some(Self {
            source,
            destination,
            amount: connection.amount(),
        })
    }

    pub(crate) fn to_bytes(self) -> [u8; OTHER_BYTES] {
        let [low, high] = self.amount.steps().to_le_bytes();
        let mut bytes = [0; OTHER_BYTES];
        [bytes[0], bytes[1], bytes[2]] = [1, code_of(self.source), code(self.destination.place)];
        [bytes[3], bytes[4], bytes[5]] = [self.destination.number, low, high];
        bytes
    }

    fn from_bytes(bytes: [u8; OTHER_BYTES]) -> Option<Self> {
        let [1, source, place, number, low, high, ..] = bytes else {
            return None;
        };
        Some(Self {
            source: source_of(source)?,
            destination: Destination {
                place: place_of(place)?,
                number,
            },
            amount: Amount::new(i16::from_le_bytes([low, high])).ok()?,
        })
    }
}

const FIRST_MACRO: u8 = 4;
const KEY_TRACKING: u8 = 8;
const NOTE_LEVEL: u8 = 9;
const NOTE_RANDOM: u8 = 10;

const fn code_of(source: Source) -> u8 {
    match source {
        Source::Slot(slot) => slot.number(),
        Source::Macro(number) => FIRST_MACRO + number.number(),
        Source::KeyTracking => KEY_TRACKING,
        Source::NoteLevel => NOTE_LEVEL,
        Source::NoteRandom => NOTE_RANDOM,
    }
}

fn source_of(code: u8) -> Option<Source> {
    Some(match code {
        0..FIRST_MACRO => Source::Slot(SlotIndex::new(code).ok()?),
        FIRST_MACRO..KEY_TRACKING => Source::Macro(MacroIndex::new(code - FIRST_MACRO).ok()?),
        KEY_TRACKING => Source::KeyTracking,
        NOTE_LEVEL => Source::NoteLevel,
        NOTE_RANDOM => Source::NoteRandom,
        _ => return None,
    })
}

const FIRST_INSERT: u8 = 3;
const FIRST_SLOT: u8 = 8;

const fn code(place: Place) -> u8 {
    match place {
        Place::Instrument => 0,
        Place::NoteEffects => 1,
        Place::Channel => 2,
        Place::Insert(insert) => FIRST_INSERT + insert.number(),
        Place::Slot(slot) => FIRST_SLOT + slot.number(),
    }
}

fn place_of(code: u8) -> Option<Place> {
    Some(match code {
        0 => Place::Instrument,
        1 => Place::NoteEffects,
        2 => Place::Channel,
        FIRST_INSERT..FIRST_SLOT => Place::Insert(InsertIndex::new(code - FIRST_INSERT).ok()?),
        _ => Place::Slot(SlotIndex::new(code - FIRST_SLOT).ok()?),
    })
}

/// A connection in the list of what a source moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Connection {
    /// The place among the assignments of the track.
    pub(crate) index: u8,
    pub(crate) destination: Destination,
    pub(crate) amount: Amount,
}

/// The connection that the list of what a source moves selects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SelectedConnection {
    /// The place among the assignments of the track. If the source has no connection there, the next
    /// one is selected.
    pub(crate) index: u8,
    /// What the connection moved before a turn to 0 removed it. It stays in the list, so that a
    /// turn that goes on changes no other one.
    pub(crate) removed: Option<Destination>,
}

/// The track has no free connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NoFreeConnection;

/// The four modulators and the four macros of a track, and what they and the notes move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modulators {
    settings: [ModulatorSettings; SLOTS],
    macros: [Norm; MACROS],
    assignments: [Option<Assignment>; CONNECTIONS],
}

impl Modulators {
    const START: Self = Self {
        settings: [ModulatorSettings::START; SLOTS],
        macros: [Norm::ZERO; MACROS],
        assignments: [None; CONNECTIONS],
    };

    /// Returns a modulator.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn get(&self, slot: SlotIndex) -> &ModulatorSettings {
        let settings = self.settings.get(usize::from(slot.number()));
        settings.unwrap_or(&self.settings[0])
    }

    /// Returns the values of the macros.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn macros(&self) -> &[Norm; MACROS] {
        &self.macros
    }

    /// Returns the value of a macro.
    pub(crate) fn macro_value(&self, number: MacroIndex) -> Norm {
        let value = self.macros.get(usize::from(number.number()));
        value.copied().unwrap_or_default()
    }

    /// Returns what moves the parameters, in the order of the connections in a patch.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn assignments(&self) -> &[Option<Assignment>; CONNECTIONS] {
        &self.assignments
    }

    /// Returns the amount by which a source moves a parameter, which is 0 without an
    /// assignment.
    pub(crate) fn amount(&self, source: Source, destination: Destination) -> Amount {
        let found = self.place(source, destination);
        found.map_or(Amount::ZERO, |(_, assignment)| assignment.amount)
    }

    fn place(&self, source: Source, destination: Destination) -> Option<(u8, Assignment)> {
        let mut assignments = (0..).zip(self.assignments);
        assignments.find_map(|(index, assignment)| {
            let assignment = assignment?;
            let is_same = (assignment.source, assignment.destination) == (source, destination);
            is_same.then_some((index, assignment))
        })
    }

    /// Returns the connections of a source for its list, with the selected one also after its
    /// removal.
    pub(crate) fn connections(
        &self,
        source: Source,
        selected: SelectedConnection,
    ) -> impl Iterator<Item = Connection> {
        (0..)
            .zip(self.assignments)
            .filter_map(move |(index, assignment)| {
                let (destination, amount) = match assignment {
                    Some(assignment) if assignment.source == source => {
                        (assignment.destination, assignment.amount)
                    }
                    None if index == selected.index => (selected.removed?, Amount::ZERO),
                    _ => return None,
                };
                Some(Connection {
                    index,
                    destination,
                    amount,
                })
            })
    }

    /// Returns how many parameters a source moves.
    pub(crate) fn count(&self, source: Source) -> usize {
        let assignments = self.assignments.iter().flatten();
        assignments
            .filter(|assignment| assignment.source == source)
            .count()
    }

    /// Returns the lowest and the highest value of a source.
    fn outputs(&self, source: Source) -> (f32, f32) {
        match source {
            Source::Slot(slot) => self.get(slot).outputs(),
            Source::Macro(_) | Source::NoteLevel => (0.0, 1.0),
            Source::KeyTracking | Source::NoteRandom => (-1.0, 1.0),
        }
    }

    /// Returns how far below and above its value all sources together can move a parameter,
    /// or `None` if nothing moves it.
    pub(crate) fn reach(&self, destination: Destination) -> Option<(f32, f32)> {
        let assignments = self.assignments.iter().flatten();
        assignments
            .filter(|assignment| assignment.destination == destination)
            .fold(None, |reach, assignment| {
                let (low, high) = reach.unwrap_or_default();
                let (least, most) = self.outputs(assignment.source);
                let ends = [least, most].map(|output| assignment.amount.to_f32() * output);
                Some((low + ends[0].min(ends[1]), high + ends[0].max(ends[1])))
            })
    }

    /// Returns the assignments to a module, each with its place.
    pub(crate) fn on(&self, place: Place) -> impl Iterator<Item = (u8, Assignment)> + Clone {
        (0..)
            .zip(&self.assignments)
            .filter_map(|(index, assignment)| Some((index, (*assignment)?)))
            .filter(move |(_, assignment)| assignment.destination.place == place)
    }

    /// Returns the place of an assignment and what it holds after a turn, or `None` if nothing
    /// changes. A new one takes the place `wanted` if that is free.
    pub(crate) fn assigned(
        &self,
        source: Source,
        destination: Destination,
        wanted: Option<u8>,
        detents: i8,
    ) -> Result<Option<(u8, Option<Assignment>)>, NoFreeConnection> {
        let found = self.place(source, destination);
        let old = found.map_or(Amount::ZERO, |(_, assignment)| assignment.amount);
        let amount = moved(old, detents, ASSIGNED);
        if amount == old {
            return Ok(None);
        }
        let index = if let Some((index, _)) = found {
            index
        } else {
            let free = (0..).zip(&self.assignments);
            let mut free = free.filter(|(_, other)| other.is_none());
            let first = free.clone().next().ok_or(NoFreeConnection)?;
            free.find(|(index, _)| Some(*index) == wanted)
                .unwrap_or(first)
                .0
        };
        let assignment = Assignment {
            source,
            destination,
            amount,
        };
        Ok(Some((
            index,
            (amount != Amount::ZERO).then_some(assignment),
        )))
    }
}

/// Moves an amount by a number of steps. It stops at 0 on the way through.
pub(crate) fn moved(amount: Amount, detents: i8, step: i16) -> Amount {
    let old = i32::from(amount.steps());
    let limit = i32::from(Amount::ONE.steps());
    let new = (old + i32::from(detents) * i32::from(step)).clamp(-limit, limit);
    let new = if old.signum() * new.signum() < 0 {
        0
    } else {
        new
    };
    let new = if new.abs() < i32::from(step) { 0 } else { new };
    i16::try_from(new).map_or(amount, |steps| Amount::new(steps).unwrap_or(amount))
}

/// Moves a macro by whole percent.
pub(crate) fn moved_macro(value: Norm, detents: i8) -> Norm {
    let percent = i32::from(percent_of(value) + i16::from(detents)).clamp(0, 100);
    let steps = (percent * i32::from(Norm::ONE.steps()) + 50) / 100;
    u16::try_from(steps).map_or(value, Norm::saturating)
}

/// Returns a value in whole percent.
pub(crate) fn percent_of(value: Norm) -> i16 {
    let one = i32::from(Norm::ONE.steps());
    let percent = (i32::from(value.steps()) * 100 + one / 2) / one;
    i16::try_from(percent).unwrap_or(100)
}

/// Moves the value of a step by a twentieth of the largest output for each detent.
pub(crate) fn moved_step(amount: Amount, detents: i8, polarity: Polarity) -> Amount {
    let step = match polarity {
        Polarity::Bipolar => STEP,
        Polarity::Unipolar => 2 * STEP,
    };
    moved(amount, detents, step)
}

/// The modulators and the macros of the four tracks of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modulation([Modulators; TRACKS]);

impl Default for Modulation {
    fn default() -> Self {
        Self::new()
    }
}

impl Modulation {
    /// Creates four LFOs and four macros at 0 for each track, which move nothing.
    ///
    /// A constant or a static holds the result without a temporary copy on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self([Modulators::START; TRACKS])
    }

    /// Takes the modulators of `other`, one track after the other, so that no copy of all of
    /// them lies on the stack.
    pub(crate) fn copy_from(&mut self, other: &Self) {
        self.0.clone_from(&other.0);
    }

    /// Returns the modulators of a track.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn track(&self, track: TrackIndex) -> &Modulators {
        self.0
            .get(usize::from(track.number()))
            .unwrap_or(&self.0[0])
    }

    /// Returns whether the screens show every modulator in the patch of a track, and all that
    /// the modulators, the macros, and the notes move.
    pub(crate) fn can_read(track: TrackIndex, patch: &Patch) -> bool {
        let kind = Session::kind(track);
        let mut connections = ConnectionIndex::all().filter_map(|index| patch.connection(index));
        SlotIndex::all().all(|slot| patch.slot(slot).is_some())
            && connections.all(|connection| Assignment::read(connection, kind, patch).is_some())
    }

    /// Takes the modulators and the macros of a track from its patch, and what moves its
    /// parameters. The kinds of modulators that are not in use get their defaults.
    pub(crate) fn read(&mut self, track: TrackIndex, patch: &Patch) {
        let Some(modulators) = self.0.get_mut(usize::from(track.number())) else {
            return;
        };
        modulators.clone_from(const { &Modulators::START });
        for (number, value) in (0..).zip(&mut modulators.macros) {
            if let Some(parameter) = patch.parameter(Place::Channel, number) {
                *value = patch.base(parameter);
            }
        }
        for (slot, settings) in SlotIndex::all().zip(&mut modulators.settings) {
            if let Some(modulator) = patch.slot(slot) {
                settings.kind = modulator.kind();
            }
            let values = settings.values.get_mut(settings.kind as usize);
            for (number, value) in (0..).zip(values.into_iter().flatten()) {
                if let Some(parameter) = patch.parameter(Place::Slot(slot), number) {
                    *value = patch.base(parameter);
                }
            }
            if settings.kind == ModulatorKind::Steps {
                settings.steps = *patch.steps(slot);
            }
        }
        let kind = Session::kind(track);
        for (index, entry) in ConnectionIndex::all().zip(&mut modulators.assignments) {
            let connection = patch.connection(index);
            *entry = connection.and_then(|connection| Assignment::read(connection, kind, patch));
        }
    }

    /// Removes every assignment to a module of a track.
    pub(crate) fn remove(&mut self, track: TrackIndex, place: Place) {
        if let Some(track) = self.0.get_mut(usize::from(track.number())) {
            let is_there = |assignment: &mut Assignment| assignment.destination.place == place;
            for assignment in &mut track.assignments {
                assignment.take_if(is_there);
            }
        }
    }

    /// Replaces a part and returns the old one, both as bytes. Returns `None` for bytes that
    /// stand for nothing.
    pub(crate) fn exchange(
        &mut self,
        (track, part): (TrackIndex, Part),
        value: [u8; OTHER_BYTES],
    ) -> Option<[u8; OTHER_BYTES]> {
        let track = self.0.get_mut(usize::from(track.number()))?;
        let number = u16::from_le_bytes([value[0], value[1]]);
        let (slot, item) = match part {
            Part::Assignment(index) => {
                let entry = track.assignments.get_mut(usize::from(index))?;
                let old = core::mem::replace(entry, Assignment::from_bytes(value));
                return Some(old.map_or([0; OTHER_BYTES], Assignment::to_bytes));
            }
            Part::Macro(index) => {
                let entry = track.macros.get_mut(usize::from(index.number()))?;
                let old = core::mem::replace(entry, Norm::saturating(number));
                return Some(bytes_of(old.steps().to_le_bytes()));
            }
            Part::Item(slot, item) => (slot, item),
        };
        let settings = track.settings.get_mut(usize::from(slot.number()))?;
        let old = match item {
            Item::Kind => {
                let kind = *ModulatorKind::ALL.get(usize::from(number))?;
                [core::mem::replace(&mut settings.kind, kind) as u8, 0]
            }
            Item::Value(kind, number_of_value) => {
                let values = settings.values.get_mut(usize::from(kind))?;
                let entry = values.get_mut(usize::from(number_of_value))?;
                let old = core::mem::replace(entry, Norm::saturating(number));
                old.steps().to_le_bytes()
            }
            Item::Step(step) => {
                let entry = settings.steps.get_mut(usize::from(step))?;
                let new = Amount::new(number.cast_signed()).ok()?;
                core::mem::replace(entry, new).steps().to_le_bytes()
            }
        };
        Some(bytes_of(old))
    }
}

/// Returns the bytes of an entry of the undo that needs only two of them.
pub(crate) fn bytes_of(value: [u8; 2]) -> [u8; OTHER_BYTES] {
    let mut bytes = [0; OTHER_BYTES];
    [bytes[0], bytes[1]] = value;
    bytes
}

/// A part of the modulators of a track that changes as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The assignment at this place.
    Assignment(u8),
    Macro(MacroIndex),
    Item(SlotIndex, Item),
}

/// A part of one modulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Kind,
    /// The value of a kind of modulator with this number.
    Value(u8, u8),
    Step(u8),
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a track has 4 modulators with fewer than 64 values each"
)]
impl Part {
    /// The number of different first bytes that [`to_bytes`](Self::to_bytes) gives.
    pub(crate) const CODES: u8 = SLOTS as u8 + 1;

    const FIRST_STEP: u8 = (KINDS * SLOT_PARAMETERS) as u8;
    const KIND: u8 = Self::FIRST_STEP + STEPS as u8;
    const FIRST_MACRO: u8 = CONNECTIONS as u8;

    pub(crate) const fn to_bytes(self) -> [u8; 2] {
        match self {
            Self::Assignment(index) => [SLOTS as u8, index],
            Self::Macro(index) => [SLOTS as u8, Self::FIRST_MACRO + index.number()],
            Self::Item(slot, item) => {
                let item = match item {
                    Item::Value(kind, number) => kind * SLOT_PARAMETERS as u8 + number,
                    Item::Step(step) => Self::FIRST_STEP + step,
                    Item::Kind => Self::KIND,
                };
                [slot.number(), item]
            }
        }
    }

    pub(crate) fn from_bytes([slot, item]: [u8; 2]) -> Option<Self> {
        if usize::from(slot) == SLOTS {
            return Some(match item.checked_sub(Self::FIRST_MACRO) {
                None => Self::Assignment(item),
                Some(index) => Self::Macro(MacroIndex::new(index).ok()?),
            });
        }
        let parameters = SLOT_PARAMETERS as u8;
        let item = match item.checked_sub(Self::FIRST_STEP) {
            None => Item::Value(item / parameters, item % parameters),
            Some(_) if item == Self::KIND => Item::Kind,
            Some(step) => Item::Step(step),
        };
        Some(Self::Item(SlotIndex::new(slot).ok()?, item))
    }
}

/// What a parameter of a modulator does. Several kinds can have the same setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Shape,
    Rate,
    Division,
    Phase,
    Skew,
    Restart,
    Polarity,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
    Bend,
    Length,
    Slew,
    Smoothness,
    Range,
    Step,
    Repeat,
}

impl Setting {
    /// Returns the number of the parameter of a kind, or `None` if the kind does not have the
    /// setting.
    const fn number(self, kind: ModulatorKind) -> Option<u8> {
        Some(match kind {
            ModulatorKind::Lfo => match self {
                Self::Shape => lfo::SHAPE,
                Self::Rate => lfo::RATE,
                Self::Division => lfo::DIVISION,
                Self::Phase => lfo::PHASE,
                Self::Skew => lfo::SKEW,
                Self::Restart => lfo::RESTART,
                Self::Polarity => lfo::POLARITY,
                _ => return None,
            },
            ModulatorKind::Envelope => match self {
                Self::Attack => envelope::ATTACK,
                Self::Hold => envelope::HOLD,
                Self::Decay => envelope::DECAY,
                Self::Sustain => envelope::SUSTAIN,
                Self::Release => envelope::RELEASE,
                Self::Bend => envelope::BEND,
                Self::Polarity => envelope::POLARITY,
                _ => return None,
            },
            ModulatorKind::Steps => match self {
                Self::Length => steps::LENGTH,
                Self::Rate => steps::RATE,
                Self::Division => steps::DIVISION,
                Self::Slew => steps::SLEW,
                Self::Restart => steps::RESTART,
                Self::Polarity => steps::POLARITY,
                _ => return None,
            },
            ModulatorKind::Random => match self {
                Self::Rate => random::RATE,
                Self::Division => random::DIVISION,
                Self::Smoothness => random::SMOOTHNESS,
                Self::Range => random::RANGE,
                Self::Step => random::STEP,
                Self::Restart => random::RESTART,
                Self::Polarity => random::POLARITY,
                Self::Repeat => random::REPEAT,
                _ => return None,
            },
        })
    }
}

/// What a knob changes on the page of a modulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    /// A parameter of the modulator.
    Setting(Setting),
    /// The selected step.
    Step,
}

pub(crate) type Fields = [Option<Field>; 4];

/// Returns the pages of a modulator, with a field for each of knobs 1 to 4.
pub(crate) const fn pages(kind: ModulatorKind) -> &'static [Fields] {
    const LFO: &[Fields] = &[
        [
            Some(Field::Setting(Setting::Shape)),
            Some(Field::Setting(Setting::Rate)),
            Some(Field::Setting(Setting::Phase)),
            Some(Field::Setting(Setting::Skew)),
        ],
        [
            Some(Field::Setting(Setting::Restart)),
            Some(Field::Setting(Setting::Polarity)),
            Some(Field::Setting(Setting::Division)),
            None,
        ],
    ];
    const ENVELOPE: &[Fields] = &[
        [
            Some(Field::Setting(Setting::Attack)),
            Some(Field::Setting(Setting::Decay)),
            Some(Field::Setting(Setting::Sustain)),
            Some(Field::Setting(Setting::Release)),
        ],
        [
            Some(Field::Setting(Setting::Hold)),
            Some(Field::Setting(Setting::Bend)),
            Some(Field::Setting(Setting::Polarity)),
            None,
        ],
    ];
    const STEPS: &[Fields] = &[
        [
            Some(Field::Step),
            Some(Field::Setting(Setting::Length)),
            Some(Field::Setting(Setting::Rate)),
            Some(Field::Setting(Setting::Slew)),
        ],
        [
            Some(Field::Setting(Setting::Restart)),
            Some(Field::Setting(Setting::Polarity)),
            Some(Field::Setting(Setting::Division)),
            None,
        ],
    ];
    const RANDOM: &[Fields] = &[
        [
            Some(Field::Setting(Setting::Rate)),
            Some(Field::Setting(Setting::Smoothness)),
            Some(Field::Setting(Setting::Range)),
            Some(Field::Setting(Setting::Step)),
        ],
        [
            Some(Field::Setting(Setting::Restart)),
            Some(Field::Setting(Setting::Polarity)),
            Some(Field::Setting(Setting::Division)),
            Some(Field::Setting(Setting::Repeat)),
        ],
    ];
    match kind {
        ModulatorKind::Lfo => LFO,
        ModulatorKind::Envelope => ENVELOPE,
        ModulatorKind::Steps => STEPS,
        ModulatorKind::Random => RANDOM,
    }
}

/// Returns the parameter that a setting of a kind changes, if the kind has it.
pub(crate) fn parameter(kind: ModulatorKind, setting: Setting) -> Option<&'static Descriptor> {
    let number = setting.number(kind)?;
    kind.descriptor().parameters().get(usize::from(number))
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::format;

    use vave_engine::SYNTHESIZER;
    use vave_mod::{
        Amount, MacroIndex, ModulatorKind, Norm, Scope, SlotIndex, Source, VOICE_CONNECTIONS,
    };

    use super::{
        Assignment, Destination, Field, Item, ModulatorSettings, Modulators, Part, Setting, code,
        code_of, is_movable, moved, moved_macro, pages, parameter, percent_of, place_of, source_of,
        sources,
    };
    use crate::TrackKind;

    #[test]
    fn the_pages_show_every_parameter() {
        for kind in ModulatorKind::ALL {
            let fields = pages(kind).iter().flatten().flatten();
            let shown = fields.filter_map(|field| match field {
                Field::Setting(setting) => Some((*setting, parameter(kind, *setting).unwrap())),
                Field::Step => None,
            });
            for (setting, descriptor) in shown.clone() {
                assert_eq!(format!("{setting:?}"), descriptor.name(), "{kind:?}");
            }
            for descriptor in kind.descriptor().parameters() {
                let is_shown = shown.clone().any(|(_, shown)| shown == descriptor);
                assert!(is_shown, "{descriptor:?}");
            }
        }
    }

    #[test]
    fn the_reach_of_a_modulator_follows_its_kind_its_range_and_its_polarity() {
        let mut modulators = Modulators::START;
        let slot = SlotIndex::new(0).unwrap();
        let destination = Destination::of_instrument(8);
        let half = Amount::new(Amount::ONE.steps() / 2).unwrap();
        let mut reach_of = |kind: ModulatorKind, changes: &[(Setting, Norm)], amount| {
            let settings = &mut modulators.settings[0];
            *settings = ModulatorSettings::START;
            settings.kind = kind;
            for (setting, value) in changes {
                let number = parameter(kind, *setting).unwrap().number();
                settings.values[kind as usize][usize::from(number)] = *value;
            }
            modulators.assignments[0] = Some(Assignment {
                source: Source::Slot(slot),
                destination,
                amount,
            });
            modulators.reach(destination).unwrap()
        };
        let up = (Setting::Polarity, Norm::ONE);
        assert_eq!(reach_of(ModulatorKind::Lfo, &[], half), (-0.5, 0.5));
        assert_eq!(reach_of(ModulatorKind::Lfo, &[up], half), (0.0, 0.5));
        assert_eq!(reach_of(ModulatorKind::Envelope, &[], half), (0.0, 0.5));
        let both = (Setting::Polarity, Norm::ZERO);
        assert_eq!(
            reach_of(ModulatorKind::Envelope, &[both], half),
            (-0.5, 0.5)
        );
        assert_eq!(reach_of(ModulatorKind::Steps, &[], half), (-0.5, 0.5));
        assert_eq!(reach_of(ModulatorKind::Steps, &[up], half), (0.0, 0.5));
        let changes = [(Setting::Range, Norm::HALF)];
        assert_eq!(
            reach_of(ModulatorKind::Random, &changes, half),
            (-0.25, 0.25)
        );
        let down = Amount::new(-half.steps()).unwrap();
        let changes = [(Setting::Range, Norm::HALF), up];
        assert_eq!(
            reach_of(ModulatorKind::Random, &changes, down),
            (-0.25, 0.0)
        );
    }

    #[test]
    fn a_macro_reaches_in_one_direction_and_key_tracking_in_both() {
        let mut modulators = Modulators::START;
        let destination = Destination::of_instrument(8);
        let macro_source = Source::Macro(MacroIndex::new(2).unwrap());
        let amount = Amount::new(-Amount::ONE.steps() / 2).unwrap();
        for (source, reach) in [
            (macro_source, (-0.5, 0.0)),
            (Source::KeyTracking, (-0.5, 0.5)),
        ] {
            modulators.assignments[0] = Some(Assignment {
                source,
                destination,
                amount,
            });
            assert_eq!(modulators.reach(destination), Some(reach));
        }
    }

    #[test]
    fn key_tracking_never_needs_more_connections_for_each_voice_than_a_patch_has() {
        let parameters = SYNTHESIZER.parameters().iter();
        let of_voices = parameters
            .filter(|parameter| is_movable(parameter) && parameter.scope() == Scope::Voice);
        assert!((1..=VOICE_CONNECTIONS).contains(&of_voices.count()));
        for kind in [TrackKind::Drums, TrackKind::Sampler] {
            assert!(sources(kind).all(|source| source != Source::KeyTracking));
            assert_eq!(sources(kind).count(), 8);
        }
        assert_eq!(sources(TrackKind::Synthesizer).count(), 9);
    }

    #[test]
    fn an_amount_stops_at_zero_and_at_its_ends() {
        let amount = |steps| Amount::new(steps).unwrap();
        assert_eq!(moved(amount(163), -1, 163), Amount::ZERO);
        assert_eq!(moved(amount(163), -5, 163), Amount::ZERO);
        assert_eq!(moved(Amount::ZERO, -1, 163), amount(-163));
        assert_eq!(moved(amount(16_300), 1, 163), Amount::ONE);
        assert_eq!(moved(amount(-16_300), -9, 163), amount(-16_384));
    }

    #[test]
    fn a_macro_reaches_each_percent_and_both_ends() {
        let mut value = Norm::ZERO;
        for percent in 1..=100 {
            value = moved_macro(value, 1);
            assert_eq!(percent_of(value), percent);
        }
        assert_eq!(value, Norm::ONE);
        assert_eq!(moved_macro(value, 1), Norm::ONE);
        assert_eq!(percent_of(moved_macro(value, -40)), 60);
        assert_eq!(moved_macro(value, -120), Norm::ZERO);
    }

    #[test]
    fn the_codes_of_parts_and_places_lead_back() {
        for slot in SlotIndex::all() {
            let items = (0..4).flat_map(|kind| (0..8).map(move |number| Item::Value(kind, number)));
            let items = items.chain((0..16).map(Item::Step)).chain([Item::Kind]);
            for part in items.map(|item| Part::Item(slot, item)) {
                assert_eq!(Part::from_bytes(part.to_bytes()), Some(part));
            }
        }
        let macros = MacroIndex::all().map(Part::Macro);
        for part in macros.chain([Part::Assignment(0), Part::Assignment(31)]) {
            assert_eq!(Part::from_bytes(part.to_bytes()), Some(part));
        }
        let mut count = 0;
        for (code, source) in (0..32).filter_map(|code| Some((code, source_of(code)?))) {
            assert_eq!(code_of(source), code);
            count += 1;
        }
        assert_eq!(count, 11);
        let places = (0..12).filter_map(|number| Some((number, place_of(number)?)));
        let mut count = 0;
        for (number, place) in places {
            assert_eq!(code(place), number);
            count += 1;
        }
        assert_eq!(count, 10);
    }
}
