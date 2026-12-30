//! The modulators of the tracks and what they move, and the pages that show them.

use vave_engine::{
    SAMPLER_CYCLE, SAMPLER_LENGTH, SAMPLER_LEVEL, SAMPLER_PAN, SAMPLER_PITCH, chops::ChopSettings,
};
use vave_mod::{
    Access, Amount, CONNECTIONS, Connection as PatchConnection, ConnectionIndex, Curve, Descriptor,
    InsertIndex, MACRO_PARAMETERS, ModulatorKind, Norm, Patch, Place, SLOT_PARAMETERS, SLOTS,
    STEPS, Scope, SlotIndex, Source, VOICE_CONNECTIONS,
};
use vave_seq::{OTHER_BYTES, TRACKS, TrackIndex};

use crate::{MixerRow, Session, TrackKind, chop::ChopValue};

const KINDS: usize = ModulatorKind::ALL.len();

/// The amount that a detent adds to a connection, and to a step.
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

    /// Returns whether the modulator runs for each voice, which only an envelope does.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        scope(self.kind)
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

    /// Returns the entry of a list that the parameter with this name selects, or 0.
    pub(crate) fn choice(&self, name: &str) -> u8 {
        parameter(self.kind, name).map_or(0, |descriptor| match descriptor.curve() {
            Curve::Choices(names) => {
                let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
                self.value(descriptor).choice(count)
            }
            _ => 0,
        })
    }

    /// Returns the lowest and the highest output.
    fn outputs(&self) -> (f32, f32) {
        let most = parameter(self.kind, "Range").map_or(1.0, |range| self.value(range).to_f32());
        let is_unipolar = self.kind == ModulatorKind::Envelope || self.choice("Polarity") == 1;
        (if is_unipolar { 0.0 } else { -most }, most)
    }

    pub(crate) fn value(&self, parameter: &Descriptor) -> Norm {
        let value = self.values().get(usize::from(parameter.number()));
        value.copied().unwrap_or_default()
    }
}

const fn scope(kind: ModulatorKind) -> Scope {
    match kind {
        ModulatorKind::Envelope => Scope::Voice,
        ModulatorKind::Lfo | ModulatorKind::Steps | ModulatorKind::Random => Scope::Track,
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

    /// Returns whether an envelope moves the parameter for each voice. An effect and the channel
    /// play all voices together, and there it follows the last note.
    fn is_per_voice(self) -> bool {
        self.place == Place::Instrument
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

/// The movement of a parameter by a modulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assignment {
    slot: SlotIndex,
    destination: Destination,
    amount: Amount,
}

impl Assignment {
    /// Returns the modulator.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn slot(self) -> SlotIndex {
        self.slot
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

    /// Returns what a connection of a patch does, or `None` for one that no screen shows.
    fn read(connection: PatchConnection, patch: &Patch) -> Option<Self> {
        let Source::Slot(slot) = connection.source() else {
            return None;
        };
        let target = connection.target();
        let destination = Destination {
            place: Place::of(target),
            number: patch.descriptor(target)?.number(),
        };
        connection.scaling().is_none().then_some(Self {
            slot,
            destination,
            amount: connection.amount(),
        })
    }

    pub(crate) fn to_bytes(self) -> [u8; OTHER_BYTES] {
        let [low, high] = self.amount.steps().to_le_bytes();
        let mut bytes = [0; OTHER_BYTES];
        [bytes[0], bytes[1], bytes[2]] = [1, self.slot.number(), code(self.destination.place)];
        [bytes[3], bytes[4], bytes[5]] = [self.destination.number, low, high];
        bytes
    }

    fn from_bytes(bytes: [u8; OTHER_BYTES]) -> Option<Self> {
        let [1, slot, place, number, low, high, ..] = bytes else {
            return None;
        };
        Some(Self {
            slot: SlotIndex::new(slot).ok()?,
            destination: Destination {
                place: place_of(place)?,
                number,
            },
            amount: Amount::new(i16::from_le_bytes([low, high])).ok()?,
        })
    }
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

/// A connection in the list of a modulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Connection {
    /// The place among the assignments of the track.
    pub(crate) index: u8,
    pub(crate) destination: Destination,
    pub(crate) amount: Amount,
}

/// The connection that the list of a modulator selects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SelectedConnection {
    /// The place among the assignments of the track. If the modulator has no connection there, the
    /// next one is selected.
    pub(crate) index: u8,
    /// What the connection moved before a turn to 0 removed it. It stays in the list, so that a
    /// turn that goes on changes no other one.
    pub(crate) removed: Option<Destination>,
}

/// The connections that a change of a modulator has no room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Limit {
    /// Those that run for each voice.
    OfVoices,
    /// Those of the whole track.
    OfTrack,
}

/// The four modulators of a track and what they move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modulators {
    settings: [ModulatorSettings; SLOTS],
    assignments: [Option<Assignment>; CONNECTIONS],
}

impl Modulators {
    const START: Self = Self {
        settings: [ModulatorSettings::START; SLOTS],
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

    /// Returns what the modulators move, in the order of the connections in a patch.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn assignments(&self) -> &[Option<Assignment>; CONNECTIONS] {
        &self.assignments
    }

    /// Returns the amount by which a modulator moves a parameter, which is 0 without an
    /// assignment.
    pub(crate) fn amount(&self, slot: SlotIndex, destination: Destination) -> Amount {
        let found = self.place(slot, destination);
        found.map_or(Amount::ZERO, |(_, assignment)| assignment.amount)
    }

    fn place(&self, slot: SlotIndex, destination: Destination) -> Option<(u8, Assignment)> {
        let mut assignments = (0..).zip(self.assignments);
        assignments.find_map(|(index, assignment)| {
            let assignment = assignment?;
            let is_same = (assignment.slot, assignment.destination) == (slot, destination);
            is_same.then_some((index, assignment))
        })
    }

    /// Returns the connections of a modulator for its list, with the selected one also after its
    /// removal.
    pub(crate) fn connections(
        &self,
        slot: SlotIndex,
        selected: SelectedConnection,
    ) -> impl Iterator<Item = Connection> {
        (0..)
            .zip(self.assignments)
            .filter_map(move |(index, assignment)| {
                let (destination, amount) = match assignment {
                    Some(assignment) if assignment.slot == slot => {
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

    /// Returns how many parameters a modulator moves.
    pub(crate) fn count(&self, slot: SlotIndex) -> usize {
        let assignments = self.assignments.iter().flatten();
        assignments
            .filter(|assignment| assignment.slot == slot)
            .count()
    }

    /// Returns how far below and above its value all modulators together can move a parameter,
    /// or `None` if nothing moves it.
    pub(crate) fn reach(&self, destination: Destination) -> Option<(f32, f32)> {
        let assignments = self.assignments.iter().flatten();
        assignments
            .filter(|assignment| assignment.destination == destination)
            .fold(None, |reach, assignment| {
                let (low, high) = reach.unwrap_or_default();
                let (least, most) = self.get(assignment.slot).outputs();
                let ends = [least, most].map(|output| assignment.amount.to_f32() * output);
                Some((low + ends[0].min(ends[1]), high + ends[0].max(ends[1])))
            })
    }

    /// Returns how many parameters of voices a modulator moves.
    fn voice_count(&self, slot: SlotIndex) -> usize {
        let assignments = self.assignments.iter().flatten();
        assignments
            .filter(|assignment| assignment.slot == slot && assignment.destination.is_per_voice())
            .count()
    }

    /// Returns the assignments to a module, each with its place.
    pub(crate) fn on(&self, place: Place) -> impl Iterator<Item = (u8, Assignment)> + Clone {
        (0..)
            .zip(&self.assignments)
            .filter_map(|(index, assignment)| Some((index, (*assignment)?)))
            .filter(move |(_, assignment)| assignment.destination.place == place)
    }

    /// Returns how many assignments run for each voice if the modulator in `slot` has this kind.
    fn voice_assignments(&self, slot: SlotIndex, kind: ModulatorKind) -> usize {
        SlotIndex::all()
            .filter(|other| {
                let kind = if *other == slot {
                    kind
                } else {
                    self.get(*other).kind
                };
                scope(kind) == Scope::Voice
            })
            .map(|other| self.voice_count(other))
            .sum()
    }

    /// Returns whether a modulator uses up connections of this limit. The one in `turned` asked
    /// for more of them.
    pub(crate) fn fills(&self, slot: SlotIndex, limit: Limit, turned: SlotIndex) -> bool {
        match limit {
            Limit::OfVoices => {
                let runs = slot == turned || self.get(slot).scope() == Scope::Voice;
                runs && self.voice_count(slot) > 0
            }
            Limit::OfTrack => self.count(slot) > 0,
        }
    }

    /// Returns the place of an assignment and what it holds after a turn, or `None` if nothing
    /// changes. A new one takes the place `wanted` if that is free.
    pub(crate) fn assigned(
        &self,
        slot: SlotIndex,
        destination: Destination,
        wanted: Option<u8>,
        detents: i8,
    ) -> Result<Option<(u8, Option<Assignment>)>, Limit> {
        let found = self.place(slot, destination);
        let old = found.map_or(Amount::ZERO, |(_, assignment)| assignment.amount);
        let amount = moved(old, detents, ASSIGNED);
        if amount == old {
            return Ok(None);
        }
        let index = if let Some((index, _)) = found {
            index
        } else {
            let kind = self.get(slot).kind;
            if destination.is_per_voice()
                && scope(kind) == Scope::Voice
                && self.voice_assignments(slot, kind) >= VOICE_CONNECTIONS
            {
                return Err(Limit::OfVoices);
            }
            let free = (0..).zip(&self.assignments);
            let mut free = free.filter(|(_, other)| other.is_none());
            let first = free.clone().next().ok_or(Limit::OfTrack)?;
            free.find(|(index, _)| Some(*index) == wanted)
                .unwrap_or(first)
                .0
        };
        let assignment = Assignment {
            slot,
            destination,
            amount,
        };
        Ok(Some((
            index,
            (amount != Amount::ZERO).then_some(assignment),
        )))
    }

    /// Returns the kind after a turn. A kind without room for the assignments is skipped, and
    /// the limit then tells why.
    pub(crate) fn turned_kind(
        &self,
        slot: SlotIndex,
        detents: i8,
    ) -> (ModulatorKind, Option<Limit>) {
        let old = self.get(slot).kind;
        let mut place = (old as usize)
            .saturating_add_signed(detents.into())
            .min(KINDS - 1);
        let mut limit = None;
        while let Some(kind) = ModulatorKind::ALL.get(place).copied() {
            if kind == old || self.voice_assignments(slot, kind) <= VOICE_CONNECTIONS {
                return (kind, limit);
            }
            limit = Some(Limit::OfVoices);
            place = place.wrapping_add_signed(detents.signum().into());
        }
        (old, limit)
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

pub(crate) fn moved_step(amount: Amount, detents: i8) -> Amount {
    moved(amount, detents, STEP)
}

/// The modulators of the four tracks of a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modulation([Modulators; TRACKS]);

impl Default for Modulation {
    fn default() -> Self {
        Self::new()
    }
}

impl Modulation {
    /// Creates four LFOs for each track, which move nothing.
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

    /// Returns whether the screens show every modulator of a patch, and all that they move.
    ///
    /// No screen has the macros yet, so a patch with the value of one is refused.
    pub(crate) fn can_read(patch: &Patch) -> bool {
        let has_macros = MACRO_PARAMETERS.iter().any(|descriptor| {
            let parameter = patch.parameter(Place::Channel, descriptor.number());
            parameter.is_some_and(|parameter| patch.base(parameter) != Norm::ZERO)
        });
        !has_macros
            && SlotIndex::all().all(|slot| {
                let modulator = patch.slot(slot);
                modulator.is_some_and(|modulator| modulator.scope() == scope(modulator.kind()))
            })
            && ConnectionIndex::all().all(|index| {
                let connection = patch.connection(index);
                connection.is_none_or(|connection| Assignment::read(connection, patch).is_some())
            })
    }

    /// Takes the modulators of a track from its patch, and what they move. The kinds that are
    /// not in use get their defaults.
    pub(crate) fn read(&mut self, track: TrackIndex, patch: &Patch) {
        let Some(modulators) = self.0.get_mut(usize::from(track.number())) else {
            return;
        };
        modulators.clone_from(const { &Modulators::START });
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
        for (index, entry) in ConnectionIndex::all().zip(&mut modulators.assignments) {
            let connection = patch.connection(index);
            *entry = connection.and_then(|connection| Assignment::read(connection, patch));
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
        let mut bytes = [0; OTHER_BYTES];
        [bytes[0], bytes[1]] = old;
        Some(bytes)
    }
}

/// A part of the modulators of a track that changes as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The assignment at this place.
    Assignment(u8),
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

    pub(crate) const fn to_bytes(self) -> [u8; 2] {
        match self {
            Self::Assignment(index) => [SLOTS as u8, index],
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
            return Some(Self::Assignment(item));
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

/// What a knob changes on the page of a modulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    /// The parameter with this name.
    Parameter(&'static str),
    /// The selected step.
    Step,
}

pub(crate) type Fields = [Option<Field>; 4];

/// Returns the pages of a modulator, with a field for each of knobs 1 to 4.
pub(crate) const fn pages(kind: ModulatorKind) -> &'static [Fields] {
    const LFO: &[Fields] = &[
        [
            Some(Field::Parameter("Shape")),
            Some(Field::Parameter("Rate")),
            Some(Field::Parameter("Phase")),
            Some(Field::Parameter("Skew")),
        ],
        [
            Some(Field::Parameter("Restart")),
            Some(Field::Parameter("Polarity")),
            Some(Field::Parameter("Division")),
            None,
        ],
    ];
    const ENVELOPE: &[Fields] = &[
        [
            Some(Field::Parameter("Attack")),
            Some(Field::Parameter("Decay")),
            Some(Field::Parameter("Sustain")),
            Some(Field::Parameter("Release")),
        ],
        [
            Some(Field::Parameter("Hold")),
            Some(Field::Parameter("Bend")),
            None,
            None,
        ],
    ];
    const STEPS: &[Fields] = &[
        [
            Some(Field::Step),
            Some(Field::Parameter("Length")),
            Some(Field::Parameter("Rate")),
            Some(Field::Parameter("Slew")),
        ],
        [
            Some(Field::Parameter("Restart")),
            None,
            Some(Field::Parameter("Division")),
            None,
        ],
    ];
    const RANDOM: &[Fields] = &[
        [
            Some(Field::Parameter("Rate")),
            Some(Field::Parameter("Smoothness")),
            Some(Field::Parameter("Range")),
            Some(Field::Parameter("Step")),
        ],
        [
            Some(Field::Parameter("Restart")),
            Some(Field::Parameter("Polarity")),
            Some(Field::Parameter("Division")),
            Some(Field::Parameter("Repeat")),
        ],
    ];
    match kind {
        ModulatorKind::Lfo => LFO,
        ModulatorKind::Envelope => ENVELOPE,
        ModulatorKind::Steps => STEPS,
        ModulatorKind::Random => RANDOM,
    }
}

/// Finds a parameter of a modulator by its name.
pub(crate) fn parameter(kind: ModulatorKind, name: &str) -> Option<&'static Descriptor> {
    let mut parameters = kind.descriptor().parameters().iter();
    parameters.find(|descriptor| descriptor.name() == name)
}

#[cfg(test)]
mod tests {
    use vave_mod::{Amount, ModulatorKind, Norm, SlotIndex};

    use super::{
        Assignment, Destination, Field, Item, ModulatorSettings, Modulators, Part, code, moved,
        pages, parameter, place_of,
    };

    #[test]
    fn the_pages_show_every_parameter() {
        for kind in ModulatorKind::ALL {
            let fields = pages(kind).iter().flatten().flatten();
            let names = fields.filter_map(|field| match field {
                Field::Parameter(name) => Some(*name),
                Field::Step => None,
            });
            assert!(names.clone().all(|name| parameter(kind, name).is_some()));
            for descriptor in kind.descriptor().parameters() {
                let is_shown = names.clone().any(|name| name == descriptor.name());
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
        let mut reach_of = |kind: ModulatorKind, changes: &[(&str, Norm)], amount| {
            let settings = &mut modulators.settings[0];
            *settings = ModulatorSettings::START;
            settings.kind = kind;
            for (name, value) in changes {
                let number = parameter(kind, name).unwrap().number();
                settings.values[kind as usize][usize::from(number)] = *value;
            }
            modulators.assignments[0] = Some(Assignment {
                slot,
                destination,
                amount,
            });
            modulators.reach(destination).unwrap()
        };
        let up = ("Polarity", Norm::ONE);
        assert_eq!(reach_of(ModulatorKind::Lfo, &[], half), (-0.5, 0.5));
        assert_eq!(reach_of(ModulatorKind::Lfo, &[up], half), (0.0, 0.5));
        assert_eq!(reach_of(ModulatorKind::Envelope, &[], half), (0.0, 0.5));
        let changes = [("Range", Norm::HALF)];
        assert_eq!(
            reach_of(ModulatorKind::Random, &changes, half),
            (-0.25, 0.25)
        );
        let down = Amount::new(-half.steps()).unwrap();
        let changes = [("Range", Norm::HALF), up];
        assert_eq!(
            reach_of(ModulatorKind::Random, &changes, down),
            (-0.25, 0.0)
        );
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
    fn the_codes_of_parts_and_places_lead_back() {
        for slot in SlotIndex::all() {
            let items = (0..4).flat_map(|kind| (0..8).map(move |number| Item::Value(kind, number)));
            let items = items.chain((0..16).map(Item::Step)).chain([Item::Kind]);
            for part in items.map(|item| Part::Item(slot, item)) {
                assert_eq!(Part::from_bytes(part.to_bytes()), Some(part));
            }
        }
        let part = Part::Assignment(31);
        assert_eq!(Part::from_bytes(part.to_bytes()), Some(part));
        let places = (0..12).filter_map(|number| Some((number, place_of(number)?)));
        let mut count = 0;
        for (number, place) in places {
            assert_eq!(code(place), number);
            count += 1;
        }
        assert_eq!(count, 10);
    }
}
