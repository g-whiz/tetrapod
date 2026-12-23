use core::{ops::Range, slice::Iter};

use crate::{
    CONNECTIONS, Connection, Curve, Descriptor, LANES, MACROS, MacroIndex, Norm, PARAMETERS,
    ParameterIndex, Patch, SLOT_PARAMETERS, SLOTS, Scope, Segment, Sum,
    counts::{NOTE_VALUES, OFFSETS, TARGETS, VOICE_TARGETS},
    place::{macro_number, macro_parameter},
    source::{SourceIndex, Sources},
};

/// An optional position in a table of fewer than 255 items, in one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry(u8);

impl Entry {
    pub(crate) const NONE: Self = Self(u8::MAX);

    pub(crate) fn new(position: usize) -> Self {
        u8::try_from(position).map_or(Self::NONE, Self)
    }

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

    /// Returns the parameters in ascending order.
    pub(crate) fn iter(self) -> impl Iterator<Item = ParameterIndex> {
        (0..).step_by(32).zip(self.0).flat_map(|(first, mut word)| {
            core::iter::from_fn(move || {
                let bit = u16::try_from(word.trailing_zeros()).ok()?;
                word = word.checked_sub(1)? & word;
                ParameterIndex::new(first + bit).ok()
            })
        })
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

    pub(crate) const fn count(self) -> u8 {
        self.end - self.start
    }

    pub(crate) fn range(self) -> Range<usize> {
        usize::from(self.start)..usize::from(self.end)
    }

    /// Takes one more position and returns it.
    fn push(&mut self) -> usize {
        let position = usize::from(self.end);
        self.end += 1;
        position
    }

    /// Empties the span and moves it to `next`, which passes the positions that
    /// it held.
    const fn reserve(&mut self, next: &mut u8) {
        let count = self.count();
        *self = Self {
            start: *next,
            end: *next,
        };
        *next += count;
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

    fn new(connection: Connection) -> Self {
        Self {
            amount: connection.amount().to_f32(),
            source: SourceIndex::of(connection.source()),
            scaling: connection
                .scaling()
                .map_or(SourceIndex::ONE, SourceIndex::of),
        }
    }

    /// Adds what the next `count` of `links` carry to `sum`.
    pub(crate) fn add(links: &mut Iter<'_, Self>, count: u8, sum: Sum, sources: &Sources) -> Sum {
        links.take(usize::from(count)).fold(sum, |sum, link| {
            let scaling = sources.read(link.scaling);
            sum.connection(link.amount, sources.read(link.source), Some(scaling))
        })
    }
}

/// Where the sum of a parameter starts.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    base: f32,
    lane: Entry,
}

impl Start {
    const ZERO: Self = Self {
        base: 0.0,
        lane: Entry::NONE,
    };

    fn new(base: Norm) -> Self {
        Self {
            base: base.to_f32(),
            ..Self::ZERO
        }
    }

    /// Returns the value of the lane, if one moves the parameter now, and
    /// otherwise the base value.
    pub(crate) fn sum(self, segments: &[Option<Segment>; LANES]) -> Sum {
        let segment = || segments.get(self.lane.position()?)?.as_ref();
        Sum::new(segment().map_or(self.base, Segment::value))
    }
}

/// A parameter that something moves, and what moves it for the whole track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    pub(crate) curve: Curve,
    pub(crate) start: Start,
    pub(crate) parameter: ParameterIndex,
    pub(crate) links: Span,
    /// The position among the targets that differ between voices.
    pub(crate) voice_row: Entry,
}

impl Target {
    const UNUSED: Self = Self {
        curve: Curve::Linear { min: 0.0, max: 0.0 },
        start: Start::ZERO,
        parameter: ParameterIndex::FIRST,
        links: Span::EMPTY,
        voice_row: Entry::NONE,
    };
}

/// What moves a target for each voice, after everything that moves it for the
/// track.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VoiceTarget {
    pub(crate) curve: Curve,
    pub(crate) links: Span,
    /// The place of the value that a note adds.
    pub(crate) offset: u8,
    /// The position among the parameters of a slot, if it is one.
    pub(crate) slot_offset: u8,
}

impl VoiceTarget {
    const NO_OFFSET: u8 = {
        assert!(NOTE_VALUES < OFFSETS && OFFSETS <= 128);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the line above checks the range"
        )]
        {
            (OFFSETS - 1) as u8
        }
    };

    const UNUSED: Self = Self {
        curve: Curve::Linear { min: 0.0, max: 0.0 },
        links: Span::EMPTY,
        offset: Self::NO_OFFSET,
        slot_offset: 0,
    };
}

/// A parameter that a lane moves.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaneTarget {
    pub(crate) curve: Curve,
    pub(crate) parameter: ParameterIndex,
    /// Whether nothing but the lane moves the parameter.
    pub(crate) is_alone: bool,
}

/// The targets among the parameters of one slot, or among all others.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotTargets {
    pub(crate) track: Span,
    pub(crate) voice: Span,
}

impl SlotTargets {
    const EMPTY: Self = Self {
        track: Span::EMPTY,
        voice: Span::EMPTY,
    };
}

/// The parameters that a connection or a note moves, in ascending order, with
/// everything that a control tick needs to compute them, and the lanes.
///
/// The lanes are resolved on their own, because a change of clip replaces them on
/// every track at once. A parameter that only a lane moves reads no source, so it
/// needs no place in the order.
///
/// The patch changes rarely, so the amounts, the sources, and the base values are
/// prepared here. A target keeps a copy of its curve, because the descriptors lie
/// in flash, where a read can take hundreds of cycles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Targets {
    moved: ParameterSet,
    by_parameter: [Entry; PARAMETERS],
    pub(crate) list: [Target; TARGETS],
    pub(crate) voice_list: [VoiceTarget; VOICE_TARGETS],
    links: [Link; CONNECTIONS],
    pub(crate) lanes: [Option<LaneTarget>; LANES],
    pub(crate) slots: [SlotTargets; SLOTS],
    /// The targets that are no parameters of slots.
    pub(crate) sounds: SlotTargets,
    pub(crate) macros: [Start; MACROS],
    /// The sources that a connection reads for each voice, one bit for each.
    pub(crate) voice_sources: u32,
}

impl Targets {
    pub(crate) const EMPTY: Self = Self {
        moved: ParameterSet::EMPTY,
        by_parameter: [Entry::NONE; PARAMETERS],
        list: [Target::UNUSED; TARGETS],
        voice_list: [VoiceTarget::UNUSED; VOICE_TARGETS],
        links: [Link::UNUSED; CONNECTIONS],
        lanes: [None; LANES],
        slots: [SlotTargets::EMPTY; SLOTS],
        sounds: SlotTargets::EMPTY,
        macros: [Start::ZERO; MACROS],
        voice_sources: 0,
    };

    /// Prepares the targets of `patch`, and returns the parameters that no
    /// connection and no note moves any more.
    ///
    /// The lanes have to be resolved afterwards.
    pub(crate) fn rebuild(&mut self, patch: &Patch) -> ParameterSet {
        let before = self.moved;
        let count = self.list_parameters(patch);
        for (number, start) in MacroIndex::all().zip(&mut self.macros) {
            let base = macro_parameter(number).map(|parameter| patch.base(parameter));
            *start = Start::new(base.unwrap_or_default());
        }
        self.list_connections(patch, count);
        self.divide_by_slot(count);
        before.without(&self.moved)
    }

    /// Connects the lanes of `patch` to what they move, and returns the parameters
    /// that nothing moves any more.
    pub(crate) fn resolve_lanes(&mut self, patch: &Patch) -> [Option<ParameterIndex>; LANES] {
        let before = self.lanes.map(|lane| lane.map(|lane| lane.parameter));
        for parameter in before.iter().flatten() {
            self.set_lane(*parameter, Entry::NONE);
        }
        let mut lanes = [None; LANES];
        for ((index, lane), resolved) in patch.lanes().iter().enumerate().zip(&mut lanes) {
            *resolved = lane.map(|lane| {
                let parameter = lane.parameter();
                LaneTarget {
                    curve: patch
                        .descriptor(parameter)
                        .map_or(Target::UNUSED.curve, Descriptor::curve),
                    parameter,
                    is_alone: !self.set_lane(parameter, Entry::new(index)),
                }
            });
        }
        self.lanes = lanes;
        before.map(|parameter| {
            let has_lane = |parameter| {
                let mut lanes = lanes.iter().flatten();
                lanes.any(|lane| lane.parameter == parameter)
            };
            parameter.filter(|parameter| self.of(*parameter).is_none() && !has_lane(*parameter))
        })
    }

    /// Sets the lane of a parameter, and returns whether the parameter is a target.
    fn set_lane(&mut self, parameter: ParameterIndex, lane: Entry) -> bool {
        if let Some(number) = macro_number(parameter)
            && let Some(start) = self.macros.get_mut(number)
        {
            start.lane = lane;
        }
        let target = self.entry(parameter);
        let is_target = target.is_some();
        if let Some(target) = target {
            target.start.lane = lane;
        }
        is_target
    }

    /// Returns the links of consecutive targets, of which `first` belongs to the
    /// first one.
    pub(crate) fn links_from(&self, first: Span) -> Iter<'_, Link> {
        let start = usize::from(first.start);
        self.links.get(start..).unwrap_or_default().iter()
    }

    /// Returns the target of a parameter, if a connection or a note moves it.
    pub(crate) fn of(&self, parameter: ParameterIndex) -> Option<&Target> {
        let index = self.by_parameter.get(parameter.position())?.position()?;
        self.list.get(index)
    }

    /// Follows a new base value.
    pub(crate) fn set_base(&mut self, parameter: ParameterIndex, base: Norm) {
        if let Some(target) = self.entry(parameter) {
            target.start.base = base.to_f32();
        }
        if let Some(number) = macro_number(parameter)
            && let Some(start) = self.macros.get_mut(number)
        {
            start.base = base.to_f32();
        }
    }

    fn entry(&mut self, parameter: ParameterIndex) -> Option<&mut Target> {
        let index = self.by_parameter.get(parameter.position())?.position()?;
        self.list.get_mut(index)
    }

    /// Lists every parameter that a connection or a note moves, and returns their
    /// number.
    fn list_parameters(&mut self, patch: &Patch) -> usize {
        for parameter in self.moved.iter() {
            if let Some(entry) = self.by_parameter.get_mut(parameter.position()) {
                *entry = Entry::NONE;
            }
        }
        let connected = patch.connections().iter().flatten().copied();
        let moved = connected
            .map(Connection::target)
            .chain(patch.note_targets().iter().flatten().copied());
        self.moved = ParameterSet::EMPTY;
        moved.for_each(|parameter| self.moved.insert(parameter));
        let mut count = 0;
        for (parameter, target) in self.moved.iter().zip(&mut self.list) {
            if let Some(entry) = self.by_parameter.get_mut(parameter.position()) {
                *entry = Entry::new(count);
            }
            count += 1;
            *target = Target {
                curve: patch
                    .descriptor(parameter)
                    .map_or(Target::UNUSED.curve, Descriptor::curve),
                start: Start::new(patch.base(parameter)),
                parameter,
                ..Target::UNUSED
            };
        }
        count
    }

    fn list_connections(&mut self, patch: &Patch, count: usize) {
        let connections = patch.connections();
        let mut scopes = [Scope::Track; CONNECTIONS];
        for (connection, scope) in connections.iter().zip(&mut scopes) {
            if connection.is_some_and(|connection| patch.runs_per_voice(connection)) {
                *scope = Scope::Voice;
            }
        }
        let rows = self.list_voice_targets(patch, count, &scopes);

        let listed = || connections.iter().zip(&scopes);
        for (connection, scope) in listed() {
            if let Some(links) = connection.and_then(|connection| self.span(connection, *scope)) {
                links.push();
            }
        }
        let mut next = 0;
        for target in self.list.iter_mut().take(count) {
            target.links.reserve(&mut next);
        }
        for target in self.voice_list.iter_mut().take(rows) {
            target.links.reserve(&mut next);
        }
        self.voice_sources = 0;
        for (connection, scope) in listed() {
            let Some(connection) = *connection else {
                continue;
            };
            let link = Link::new(connection);
            if *scope == Scope::Voice {
                self.voice_sources |= link.source.bit() | link.scaling.bit();
            }
            let place = self.span(connection, *scope).map(Span::push);
            if let Some(entry) = place.and_then(|place| self.links.get_mut(place)) {
                *entry = link;
            }
        }
    }

    /// Gives a row to each target that a connection or a note moves per voice,
    /// and returns the number of rows.
    fn list_voice_targets(
        &mut self,
        patch: &Patch,
        count: usize,
        scopes: &[Scope; CONNECTIONS],
    ) -> usize {
        let connected = patch
            .connections()
            .iter()
            .zip(scopes)
            .filter(|(_, scope)| **scope == Scope::Voice)
            .filter_map(|(connection, _)| *connection)
            .map(Connection::target);
        for parameter in connected.chain(patch.note_targets().iter().flatten().copied()) {
            if let Some(target) = self.entry(parameter) {
                target.voice_row = Entry::new(0);
            }
        }
        let mut rows = 0;
        let listed = self.list.iter_mut().take(count);
        let moved = listed.filter(|target| target.voice_row != Entry::NONE);
        for (target, row) in moved.zip(&mut self.voice_list) {
            target.voice_row = Entry::new(rows);
            rows += 1;
            *row = VoiceTarget {
                curve: target.curve,
                slot_offset: target.parameter.slot_offset(),
                ..VoiceTarget::UNUSED
            };
        }
        for (offset, parameter) in (0..).zip(patch.note_targets()) {
            let row = parameter.and_then(|parameter| self.of(parameter)?.voice_row.position());
            if let Some(target) = row.and_then(|row| self.voice_list.get_mut(row)) {
                target.offset = offset;
            }
        }
        rows
    }

    fn span(&mut self, connection: Connection, scope: Scope) -> Option<&mut Span> {
        if scope == Scope::Voice {
            let row = self.of(connection.target())?.voice_row.position()?;
            self.voice_list.get_mut(row).map(|target| &mut target.links)
        } else {
            self.entry(connection.target())
                .map(|target| &mut target.links)
        }
    }

    fn divide_by_slot(&mut self, count: usize) {
        let (mut track, mut voice) = (Span::EMPTY, Span::EMPTY);
        let mut targets = self.list.iter().take(count).peekable();
        let mut take = |end: usize| {
            track.start = track.end;
            voice.start = voice.end;
            while let Some(target) = targets.next_if(|target| target.parameter.position() < end) {
                track.end += 1;
                voice.end += u8::from(target.voice_row != Entry::NONE);
            }
            SlotTargets { track, voice }
        };
        for (slot, targets) in (1..).zip(&mut self.slots) {
            *targets = take(slot * SLOT_PARAMETERS);
        }
        self.sounds = take(PARAMETERS);
    }
}
