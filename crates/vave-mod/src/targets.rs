use core::ops::Range;

use crate::{
    CONNECTIONS, Connection, Descriptor, LANES, MACROS, MacroIndex, PARAMETERS, ParameterIndex,
    Patch, Place, SLOT_PARAMETERS, SLOTS, Scope, Segment, SlotIndex, Sum, VOICES,
    counts::{TARGETS, VOICE_TARGETS},
    curve::PreparedCurve,
    place::{macro_number, macro_parameter},
    source::{SourceIndex, Sources, VoiceSources},
    voice::Voices,
};

/// An optional position in a table of fewer than 255 items, in one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry(u8);

impl Entry {
    pub(crate) const NONE: Self = Self(u8::MAX);

    pub(crate) fn new(position: usize) -> Self {
        u8::try_from(position).map_or(Self::NONE, Self)
    }

    #[inline]
    pub(crate) fn position(self) -> Option<usize> {
        (self != Self::NONE).then_some(usize::from(self.0))
    }
}

/// A set of parameters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ParameterSet([u32; PARAMETERS.div_ceil(32)]);

impl ParameterSet {
    const EMPTY: Self = Self([0; PARAMETERS.div_ceil(32)]);

    fn insert(&mut self, parameter: ParameterIndex) {
        let position = parameter.position();
        if let Some(word) = self.0.get_mut(position / 32) {
            *word |= 1 << (position % 32);
        }
    }

    fn without(mut self, other: &Self) -> Self {
        for (word, other) in self.0.iter_mut().zip(other.0) {
            *word &= !other;
        }
        self
    }

    /// Removes the first parameter and returns it.
    #[inline(never)]
    pub(crate) fn take_first(&mut self) -> Option<ParameterIndex> {
        let (place, word) = (0..).zip(&mut self.0).find(|(_, word)| **word != 0)?;
        let bit = u16::try_from(word.trailing_zeros()).ok()?;
        *word &= word.wrapping_sub(1);
        ParameterIndex::new(32 * place + bit).ok()
    }
}

/// Positions in a table of at most 255 items.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    start: u8,
    end: u8,
}

impl Span {
    const EMPTY: Self = Self { start: 0, end: 0 };

    #[inline]
    pub(crate) const fn is_empty(self) -> bool {
        self.start == self.end
    }

    #[inline]
    pub(crate) fn range(self) -> Range<usize> {
        usize::from(self.start)..usize::from(self.end)
    }
}

/// A connection whose sources are resolved.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Link {
    amount: f32,
    source: SourceIndex,
    scaling: SourceIndex,
}

impl Link {
    const UNUSED: Self = Self {
        amount: 0.0,
        source: SourceIndex::ONE,
        scaling: SourceIndex::ONE,
    };

    /// Adds a value of a note as it is.
    const fn of_note(value: SourceIndex) -> Self {
        Self {
            amount: 1.0,
            source: value,
            scaling: SourceIndex::ONE,
        }
    }

    fn new(connection: Connection) -> Self {
        Self {
            amount: connection.amount().to_f32(),
            source: SourceIndex::of(connection.source()),
            scaling: connection
                .scaling()
                .map_or(SourceIndex::ONE, SourceIndex::of),
        }
    }

    /// Adds what the link carries to `sum`.
    #[inline]
    fn add(self, sum: Sum, sources: &Sources) -> Sum {
        let scaling = sources.read(self.scaling);
        sum.connection(self.amount, sources.read(self.source), Some(scaling))
    }

    /// Adds what the link carries for each voice to the sum in its column.
    #[inline]
    fn add_each(self, sums: &mut [Sum], sources: &VoiceSources) {
        let columns = sums.iter_mut().zip(sources.of(self.source));
        if self.scaling == SourceIndex::ONE {
            for (sum, source) in columns {
                *sum = sum.connection(self.amount, *source, None);
            }
        } else {
            for ((sum, source), scaling) in columns.zip(sources.of(self.scaling)) {
                *sum = sum.connection(self.amount, *source, Some(*scaling));
            }
        }
    }
}

/// The links of a target, in the order of the patch.
///
/// Most targets have one link, so the first one needs no other table.
#[derive(Clone, Copy, Debug)]
struct Links {
    /// Carries nothing if the target has no link.
    first: Link,
    others: Span,
    count: u8,
}

impl Links {
    const NONE: Self = Self {
        first: Link::UNUSED,
        others: Span::EMPTY,
        count: 0,
    };

    const fn is_empty(self) -> bool {
        self.count == 0
    }

    /// Empties the links and gives the counted ones after the first their places
    /// from `next` on, which passes them.
    fn reserve(&mut self, next: &mut u8) {
        let others = Span {
            start: *next,
            end: *next,
        };
        *next += self.count.saturating_sub(1);
        *self = Self {
            others,
            ..Self::NONE
        };
    }

    /// Adds a link, which goes into the table of the others unless it is the first
    /// one.
    fn push(&mut self, link: Link, table: &mut [Link; CONNECTIONS]) {
        if self.is_empty() {
            self.first = link;
        } else if let Some(entry) = table.get_mut(usize::from(self.others.end)) {
            *entry = link;
            self.others.end += 1;
        }
        self.count += 1;
    }

    /// Returns the links after the first one.
    #[inline]
    fn others(self, table: &[Link; CONNECTIONS]) -> &[Link] {
        if self.others.is_empty() {
            &[]
        } else {
            table.get(self.others.range()).unwrap_or_default()
        }
    }

    /// Adds what the links carry for the whole track to `sum`.
    #[inline]
    fn add(self, table: &[Link; CONNECTIONS], sum: Sum, sources: &Sources) -> Sum {
        let sum = self.first.add(sum, sources);
        self.others(table)
            .iter()
            .fold(sum, |sum, link| link.add(sum, sources))
    }
}

/// A parameter that a connection or a note moves, and what moves it for the whole
/// track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    curve: PreparedCurve,
    /// The base value, or the value of the lane while one moves the parameter.
    start: Sum,
    parameter: ParameterIndex,
    links: Links,
    /// The position among the targets that differ between voices.
    pub(crate) voice_row: Entry,
}

impl Target {
    const UNUSED: Self = Self {
        curve: PreparedCurve::ZERO,
        start: Sum::new(0.0),
        parameter: ParameterIndex::FIRST,
        links: Links::NONE,
        voice_row: Entry::NONE,
    };
}

/// What moves a target for each voice, after everything that moves it for the
/// track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VoiceTarget {
    curve: PreparedCurve,
    /// The sum of everything that moves it for the track.
    start: Sum,
    pub(crate) parameter: ParameterIndex,
    links: Links,
    /// The sources that the links read, as in [`Targets`], but without the values that a note
    /// adds.
    sources: u16,
}

impl VoiceTarget {
    const UNUSED: Self = Self {
        curve: PreparedCurve::ZERO,
        start: Sum::new(0.0),
        parameter: ParameterIndex::FIRST,
        links: Links::NONE,
        sources: SourceIndex::NEW_START,
    };

    #[inline]
    const fn set_start(&mut self, start: Sum) {
        self.start = start;
        self.sources |= SourceIndex::NEW_START;
    }

    /// Writes the value for each voice that sounds over `values`, which has a place
    /// for each of them.
    #[inline]
    fn evaluate(&self, table: &[Link; CONNECTIONS], sources: &VoiceSources, values: &mut [f32]) {
        let first = self.links.first;
        if self.links.others.is_empty() && first.scaling == SourceIndex::ONE {
            let sums = sources.of(first.source).iter();
            let sums = sums.map(|source| self.start.connection(first.amount, *source, None));
            self.curve.apply_each(sums, values);
            return;
        }
        let mut sums = [self.start; VOICES];
        let sums = sums.get_mut(..values.len()).unwrap_or_default();
        first.add_each(sums, sources);
        for link in self.links.others(table) {
            link.add_each(sums, sources);
        }
        self.curve.apply_each(sums.iter().copied(), values);
    }
}

/// Sets where the sum of the target at `index` starts for the whole track, and marks it in the
/// list of the sources.
#[inline]
fn set_start(list: &mut [Target], list_sources: &mut [u16], index: usize, start: Sum) {
    if let Some((target, sources)) = list.get_mut(index).zip(list_sources.get_mut(index)) {
        target.start = start;
        *sources |= SourceIndex::NEW_START;
    }
}

/// Where the value of a lane goes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LaneRole {
    /// Nothing else moves the parameter.
    Alone,
    /// The parameter has this position among the targets that differ between
    /// voices, and nothing else moves it for the whole track.
    Voices(Entry),
    /// Connections add to the value for the whole track.
    Linked(u8),
    Macro(MacroIndex),
    /// As `Alone` or `Voices`, for a parameter of a modulator.
    Slot(SlotIndex, Entry),
}

/// What has changed since the last tick, besides the targets.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moved {
    /// Whether a note has started.
    pub(crate) notes: bool,
    pub(crate) macros: bool,
    /// One bit for each slot whose parameters have moved.
    slots: u8,
}

impl Moved {
    pub(crate) const NOTHING: Self = Self {
        notes: false,
        macros: false,
        slots: 0,
    };

    pub(crate) const EVERYTHING: Self = Self {
        notes: true,
        macros: true,
        slots: u8::MAX,
    };

    pub(crate) fn insert(&mut self, slot: SlotIndex) {
        self.slots |= 1 << slot.number();
    }

    pub(crate) fn contains(self, slot: SlotIndex) -> bool {
        self.slots >> slot.number() & 1 != 0
    }
}

/// A parameter that a lane moves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneTarget {
    pub(crate) curve: PreparedCurve,
    pub(crate) parameter: ParameterIndex,
    pub(crate) role: LaneRole,
}

/// The targets among the parameters of one slot, or among all others.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotTargets {
    /// Those that connections move for the whole track.
    pub(crate) track: Span,
    pub(crate) voice: Span,
}

impl SlotTargets {
    const EMPTY: Self = Self {
        track: Span::EMPTY,
        voice: Span::EMPTY,
    };
}

/// The parameters that a connection or a note moves, with everything that a
/// control tick needs to compute them, and the lanes.
///
/// The patch changes rarely, so the amounts, the sources, and the base values are
/// prepared here. A target keeps a copy of its curve, because the descriptors lie
/// in flash, where a read can take hundreds of cycles.
///
/// The lanes are resolved on their own, because a change of clip replaces them on
/// every track at once. A parameter that no connection moves for the whole track
/// costs nothing there: its value and the start of its sums change only with its
/// base value or its lane.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Targets {
    linked: ParameterSet,
    by_parameter: [Entry; PARAMETERS],
    /// The linked targets in ascending order of their parameters, and then those
    /// that differ only between voices.
    list: [Target; TARGETS],
    /// For each target, the sources that its links read, one bit for each, with
    /// [`SourceIndex::NEW_START`] if the start has changed since the last evaluation.
    list_sources: [u16; TARGETS],
    pub(crate) voice_list: [VoiceTarget; VOICE_TARGETS],
    links: [Link; CONNECTIONS],
    lanes: [Option<LaneTarget>; LANES],
    pub(crate) has_lanes: bool,
    pub(crate) slots: [SlotTargets; SLOTS],
    /// The targets that are no parameters of slots.
    pub(crate) sounds: SlotTargets,
    pub(crate) macros: [Sum; MACROS],
    /// The sources that a connection reads for each voice, one bit for each.
    pub(crate) voice_sources: u16,
}

impl Targets {
    pub(crate) const EMPTY: Self = Self {
        linked: ParameterSet::EMPTY,
        by_parameter: [Entry::NONE; PARAMETERS],
        list: [Target::UNUSED; TARGETS],
        list_sources: [SourceIndex::NEW_START; TARGETS],
        voice_list: [VoiceTarget::UNUSED; VOICE_TARGETS],
        links: [Link::UNUSED; CONNECTIONS],
        lanes: [None; LANES],
        has_lanes: false,
        slots: [SlotTargets::EMPTY; SLOTS],
        sounds: SlotTargets::EMPTY,
        macros: [Sum::new(0.0); MACROS],
        voice_sources: 0,
    };

    /// Sets every field to that of [`EMPTY`](Self::EMPTY), without a copy of all of them.
    pub(crate) fn start_anew(&mut self) {
        let Self {
            linked,
            by_parameter,
            list,
            list_sources,
            voice_list,
            links,
            lanes,
            has_lanes,
            slots,
            sounds,
            macros,
            voice_sources,
        } = self;
        *linked = ParameterSet::EMPTY;
        by_parameter.fill(Entry::NONE);
        *list = const { [Target::UNUSED; TARGETS] };
        list_sources.fill(SourceIndex::NEW_START);
        *voice_list = const { [VoiceTarget::UNUSED; VOICE_TARGETS] };
        *links = const { [Link::UNUSED; CONNECTIONS] };
        lanes.fill(None);
        *has_lanes = false;
        slots.fill(SlotTargets::EMPTY);
        *sounds = SlotTargets::EMPTY;
        macros.fill(Sum::new(0.0));
        *voice_sources = 0;
    }

    /// Computes targets that connections move for the whole track, and hands the
    /// sums on to the voices. Returns whether it has computed any.
    ///
    /// `changed` has one bit for each source that may have changed since the targets were
    /// computed. The others keep their values.
    #[inline]
    pub(crate) fn evaluate_track(
        &mut self,
        targets: Span,
        changed: u16,
        sources: &Sources,
        values: &mut [f32; PARAMETERS],
    ) -> bool {
        let changed = changed | SourceIndex::NEW_START;
        let mut has_new = false;
        let list = self.list.get(targets.range()).unwrap_or_default();
        let list_sources = self.list_sources.get_mut(targets.range());
        for (target, read) in list.iter().zip(list_sources.unwrap_or_default()) {
            if *read & changed == 0 {
                continue;
            }
            *read &= !SourceIndex::NEW_START;
            has_new = true;
            let sum = target.links.add(&self.links, target.start, sources);
            if let Some(value) = values.get_mut(target.parameter.position()) {
                *value = target.curve.apply(sum);
            }
            let row = target.voice_row.position();
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) {
                target.set_start(sum);
            }
        }
        has_new
    }

    /// Computes targets for each voice that sounds.
    ///
    /// Unless `notes_are_new`, those keep their values whose sources have no bit in
    /// `changed`, as in [`evaluate_track`](Self::evaluate_track).
    #[inline]
    pub(crate) fn evaluate_voices(
        &mut self,
        targets: Span,
        changed: u16,
        notes_are_new: bool,
        voices: &mut Voices,
    ) {
        let count = voices.count();
        if count == 0 {
            return;
        }
        let changed = changed | SourceIndex::NEW_START;
        let rows = voices.values.get_mut(targets.range()).unwrap_or_default();
        let list = self.voice_list.get_mut(targets.range()).unwrap_or_default();
        for (target, values) in list.iter_mut().zip(rows) {
            if target.sources & changed == 0 && !notes_are_new {
                continue;
            }
            target.sources &= !SourceIndex::NEW_START;
            let values = values.get_mut(..count).unwrap_or_default();
            target.evaluate(&self.links, &voices.sources, values);
        }
    }

    /// Leaves every parameter without a target until [`rebuild`](Self::rebuild).
    pub(crate) fn detach(&mut self) {
        self.by_parameter = [Entry::NONE; PARAMETERS];
    }

    /// Prepares the targets of `patch`, and returns the parameters that no
    /// connection moves any more for the whole track.
    ///
    /// The lanes have to be resolved afterwards.
    pub(crate) fn rebuild(&mut self, patch: &Patch) -> ParameterSet {
        let before = self.linked;
        for (number, start) in MacroIndex::all().zip(&mut self.macros) {
            let base = macro_parameter(number).map(|parameter| patch.base(parameter));
            *start = Sum::from(base.unwrap_or_default());
        }
        self.list_targets(patch);
        before.without(&self.linked)
    }

    /// Connects the lanes of `patch` to what they move, and returns the parameters
    /// that no lane moves any more, unless a connection moves them for the whole
    /// track.
    pub(crate) fn resolve_lanes(&mut self, patch: &Patch) -> [Option<ParameterIndex>; LANES] {
        let before = self.lanes.map(|lane| lane.map(|lane| lane.parameter));
        if !self.has_lanes && patch.lanes().iter().all(Option::is_none) {
            return before;
        }
        for parameter in before.into_iter().flatten() {
            self.set_start(parameter, Sum::from(patch.base(parameter)));
        }
        for (index, lane) in patch.lanes().iter().enumerate() {
            let target = lane.map(|lane| self.lane_target(patch, lane.parameter()));
            if let Some(entry) = self.lanes.get_mut(index) {
                *entry = target;
            }
        }
        self.has_lanes = self.lanes.iter().any(Option::is_some);
        before.map(|parameter| parameter.filter(|parameter| self.is_at_rest(*parameter)))
    }

    #[inline(never)]
    fn lane_target(&self, patch: &Patch, parameter: ParameterIndex) -> LaneTarget {
        LaneTarget {
            curve: prepared_curve(patch, parameter),
            parameter,
            role: self.role(parameter),
        }
    }

    /// Returns whether neither a lane nor a connection moves a parameter for the whole track.
    #[inline(never)]
    fn is_at_rest(&self, parameter: ParameterIndex) -> bool {
        let is_linked = self.of(parameter).is_some_and(|it| !it.links.is_empty());
        let mut lanes = self.lanes.iter().flatten();
        !is_linked && !lanes.any(|lane| lane.parameter == parameter)
    }

    fn role(&self, parameter: ParameterIndex) -> LaneRole {
        let index = self.by_parameter.get(parameter.position());
        let index = index.copied().unwrap_or(Entry::NONE);
        let target = index.position().and_then(|index| self.list.get(index));
        if target.is_some_and(|target| !target.links.is_empty()) {
            return LaneRole::Linked(index.0);
        }
        if let Some(number) = macro_number(parameter) {
            return LaneRole::Macro(number);
        }
        let row = target.map_or(Entry::NONE, |target| target.voice_row);
        match Place::of(parameter) {
            Place::Slot(slot) => LaneRole::Slot(slot, row),
            Place::Instrument | Place::Insert(_) | Place::NoteEffects | Place::Channel => row
                .position()
                .map_or(LaneRole::Alone, |_| LaneRole::Voices(row)),
        }
    }

    /// Hands on the value of each lane, or the base value while the lane does not
    /// move, and moves the lane one tick ahead.
    pub(crate) fn evaluate_lanes(
        &mut self,
        patch: &Patch,
        segments: &mut [Option<Segment>; LANES],
        values: &mut [f32; PARAMETERS],
        moved: &mut Moved,
    ) {
        for (lane, segment) in self.lanes.iter().zip(segments) {
            let Some(lane) = lane else {
                continue;
            };
            let value = if let Some(segment) = segment {
                let value = segment.value();
                segment.advance();
                Sum::new(value)
            } else {
                Sum::from(patch.base(lane.parameter))
            };
            if let LaneRole::Linked(index) = lane.role {
                let index = usize::from(index);
                let target = self.list.get(index);
                if target.is_some_and(|target| !target.start.has_bits_of(value)) {
                    set_start(&mut self.list, &mut self.list_sources, index, value);
                }
                continue;
            }
            let mut is_new = false;
            if let Some(entry) = values.get_mut(lane.parameter.position()) {
                let new = lane.curve.apply(value);
                is_new = entry.to_bits() != new.to_bits();
                *entry = new;
            }
            let row = match lane.role {
                LaneRole::Alone | LaneRole::Linked(_) => continue,
                LaneRole::Voices(row) => row,
                LaneRole::Slot(slot, row) => {
                    if is_new {
                        moved.insert(slot);
                    }
                    row
                }
                LaneRole::Macro(number) => {
                    if let Some(entry) = self.macros.get_mut(number.position()) {
                        *entry = value;
                    }
                    moved.macros = true;
                    continue;
                }
            };
            let row = row.position();
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row))
                && !target.start.has_bits_of(value)
            {
                target.set_start(value);
            }
        }
    }

    /// Returns what the connections add to a parameter for the whole track.
    pub(crate) fn modulation(&self, parameter: ParameterIndex, sources: &Sources) -> f32 {
        self.of(parameter).map_or(0.0, |target| {
            let links = target.links;
            links.add(&self.links, Sum::new(0.0), sources).unlimited()
        })
    }

    /// Returns whether a connection with an amount other than 0 moves a parameter for the
    /// whole track and reads one of `sources` or is scaled by one. `sources` has one bit for
    /// each source.
    pub(crate) fn reads(&self, parameter: ParameterIndex, sources: u16) -> bool {
        let reads = |link: &Link| {
            link.amount != 0.0 && (link.source.bit() | link.scaling.bit()) & sources != 0
        };
        self.of(parameter).is_some_and(|target| {
            let links = &target.links;
            reads(&links.first) || links.others(&self.links).iter().any(reads)
        })
    }

    /// Returns the target of a parameter, if a connection or a note moves it.
    #[inline]
    pub(crate) fn of(&self, parameter: ParameterIndex) -> Option<&Target> {
        self.list.get(self.index_of(parameter)?)
    }

    /// Sets where the sum of a parameter starts, for the track and for its voices.
    pub(crate) fn set_start(&mut self, parameter: ParameterIndex, start: Sum) {
        if let Some(index) = self.index_of(parameter) {
            set_start(&mut self.list, &mut self.list_sources, index, start);
            let row = self.list.get(index).map(|target| target.voice_row);
            let row = row.and_then(Entry::position);
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) {
                target.set_start(start);
            }
        }
        let number = macro_number(parameter);
        if let Some(entry) = number.and_then(|number| self.macros.get_mut(number.position())) {
            *entry = start;
        }
    }

    fn entry(&mut self, parameter: ParameterIndex) -> Option<&mut Target> {
        let index = self.index_of(parameter)?;
        self.list.get_mut(index)
    }

    /// Returns the position of the target of a parameter in both lists, if it has one.
    #[inline]
    fn index_of(&self, parameter: ParameterIndex) -> Option<usize> {
        self.by_parameter.get(parameter.position())?.position()
    }

    /// Lists the targets of the patch with their connections, in place of the old ones.
    fn list_targets(&mut self, patch: &Patch) {
        self.detach();
        let connections = patch.connections();
        let mut scopes = [Scope::Track; CONNECTIONS];
        let (mut linked, mut voiced) = (ParameterSet::EMPTY, ParameterSet::EMPTY);
        for (connection, scope) in connections.iter().zip(&mut scopes) {
            let Some(connection) = *connection else {
                continue;
            };
            if patch.runs_per_voice(connection) {
                *scope = Scope::Voice;
                voiced.insert(connection.target());
            } else {
                linked.insert(connection.target());
            }
        }
        for parameter in patch.note_targets().iter().flatten() {
            voiced.insert(*parameter);
        }
        self.linked = linked;

        let linked_count = self.add_targets(patch, linked, 0);
        let count = self.add_targets(patch, voiced.without(&linked), linked_count);
        let rows = self.add_rows(voiced);
        self.list_links(patch, &scopes, count, rows);
        self.divide_by_slot(linked_count, rows);
    }

    /// Adds a target for each parameter behind the first `count` of them, and returns their
    /// new number.
    #[inline(never)]
    fn add_targets(
        &mut self,
        patch: &Patch,
        mut parameters: ParameterSet,
        mut count: usize,
    ) -> usize {
        while let Some(parameter) = parameters.take_first() {
            let Some(target) = self.list.get_mut(count) else {
                break;
            };
            *target = Target {
                curve: prepared_curve(patch, parameter),
                start: Sum::from(patch.base(parameter)),
                parameter,
                ..Target::UNUSED
            };
            if let Some(sources) = self.list_sources.get_mut(count) {
                *sources = SourceIndex::NEW_START;
            }
            if let Some(entry) = self.by_parameter.get_mut(parameter.position()) {
                *entry = Entry::new(count);
            }
            count += 1;
        }
        count
    }

    /// Gives the targets that differ between voices their rows, and returns how many there
    /// are.
    fn add_rows(&mut self, mut voiced: ParameterSet) -> usize {
        let mut rows = 0;
        while let Some(parameter) = voiced.take_first() {
            let Some(row) = self.voice_list.get_mut(rows) else {
                break;
            };
            let index = self.by_parameter.get(parameter.position());
            let index = index.and_then(|index| index.position());
            let Some(target) = index.and_then(|index| self.list.get_mut(index)) else {
                continue;
            };
            target.voice_row = Entry::new(rows);
            *row = VoiceTarget {
                curve: target.curve,
                start: target.start,
                parameter,
                ..VoiceTarget::UNUSED
            };
            rows += 1;
        }
        rows
    }

    /// Lists the links by target, first those of the track and then those of the
    /// voices.
    fn list_links(
        &mut self,
        patch: &Patch,
        scopes: &[Scope; CONNECTIONS],
        count: usize,
        rows: usize,
    ) {
        for (connection, scope) in patch.connections().iter().zip(scopes) {
            if let Some(connection) = connection
                && let Some(links) = self.links_of(*connection, *scope)
            {
                links.count += 1;
            }
        }
        for parameter in patch.note_targets().iter().flatten() {
            if let Some(target) = self.voice_target(*parameter) {
                target.links.count += 1;
            }
        }
        let mut next = 0;
        for target in self.list.iter_mut().take(count) {
            target.links.reserve(&mut next);
        }
        for target in self.voice_list.iter_mut().take(rows) {
            target.links.reserve(&mut next);
        }
        for (parameter, value) in patch.note_targets().iter().zip(SourceIndex::OFFSETS) {
            if let Some(target) = parameter.and_then(|parameter| self.voice_target(parameter)) {
                target.links.first = Link::of_note(value);
                target.links.count = 1;
            }
        }
        self.voice_sources = 0;
        for (connection, scope) in patch.connections().iter().zip(scopes) {
            if let Some(connection) = connection {
                self.add_link(*connection, *scope);
            }
        }
    }

    #[inline(never)]
    fn add_link(&mut self, connection: Connection, scope: Scope) {
        let link = Link::new(connection);
        let sources = (link.source.bit() | link.scaling.bit()) & !SourceIndex::NEW_START;
        let Some(index) = self.index_of(connection.target()) else {
            return;
        };
        let Some((target, list_sources)) = self
            .list
            .get_mut(index)
            .zip(self.list_sources.get_mut(index))
        else {
            return;
        };
        let links = if scope == Scope::Voice {
            let row = target.voice_row.position();
            let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) else {
                return;
            };
            self.voice_sources |= sources;
            target.sources |= sources;
            &mut target.links
        } else {
            *list_sources |= sources;
            &mut target.links
        };
        links.push(link, &mut self.links);
    }

    fn voice_target(&mut self, parameter: ParameterIndex) -> Option<&mut VoiceTarget> {
        let row = self.of(parameter)?.voice_row.position()?;
        self.voice_list.get_mut(row)
    }

    fn links_of(&mut self, connection: Connection, scope: Scope) -> Option<&mut Links> {
        if scope == Scope::Voice {
            self.voice_target(connection.target())
                .map(|target| &mut target.links)
        } else {
            self.entry(connection.target())
                .map(|target| &mut target.links)
        }
    }

    fn divide_by_slot(&mut self, linked: usize, rows: usize) {
        let linked = self.list.iter().take(linked).map(|target| target.parameter);
        let voiced = self.voice_list.iter().take(rows);
        let mut linked = linked.peekable();
        let mut voiced = voiced.map(|target| target.parameter).peekable();
        let (mut track, mut voice) = (Span::EMPTY, Span::EMPTY);
        let mut take = |end: usize| {
            track.start = track.end;
            voice.start = voice.end;
            let is_inside = |parameter: &ParameterIndex| parameter.position() < end;
            while linked.next_if(is_inside).is_some() {
                track.end += 1;
            }
            while voiced.next_if(is_inside).is_some() {
                voice.end += 1;
            }
            SlotTargets { track, voice }
        };
        for (slot, targets) in (1..).zip(&mut self.slots) {
            *targets = take(slot * SLOT_PARAMETERS);
        }
        self.sounds = take(PARAMETERS);
    }
}

fn prepared_curve(patch: &Patch, parameter: ParameterIndex) -> PreparedCurve {
    let descriptor = patch.descriptor(parameter);
    descriptor.map_or(PreparedCurve::ZERO, |descriptor| {
        PreparedCurve::new(Descriptor::curve(descriptor))
    })
}
