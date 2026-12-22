use core::ops::Range;

use crate::{
    CONNECTIONS, Connection, Curve, Descriptor, Lane, PARAMETERS, ParameterIndex, Patch,
    SLOT_PARAMETERS, SlotIndex, counts::TARGETS,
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

/// A parameter that something moves, and what moves it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    pub(crate) curve: Curve,
    parameter: ParameterIndex,
    first: u8,
    track_connections: u8,
    voice_connections: u8,
    pub(crate) lane: Entry,
    pub(crate) note_value: Entry,
    pub(crate) voice_row: Entry,
}

impl Target {
    const UNUSED: Self = Self {
        curve: Curve::Linear { min: 0.0, max: 0.0 },
        parameter: ParameterIndex::FIRST,
        first: 0,
        track_connections: 0,
        voice_connections: 0,
        lane: Entry::NONE,
        note_value: Entry::NONE,
        voice_row: Entry::NONE,
    };

    pub(crate) const fn parameter(&self) -> ParameterIndex {
        self.parameter
    }

    /// Returns the places of the connections that run once for the track.
    pub(crate) fn track_range(&self) -> Range<usize> {
        let first = usize::from(self.first);
        first..first + usize::from(self.track_connections)
    }

    /// Returns the places of the connections that run once for each voice.
    pub(crate) fn voice_range(&self) -> Range<usize> {
        let first = self.track_range().end;
        first..first + usize::from(self.voice_connections)
    }
}

/// The parameters that something moves, in ascending order, with the
/// connections in the order of their targets.
///
/// A target keeps a copy of its curve, because the descriptors lie in flash,
/// where a read can take hundreds of cycles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Targets {
    by_parameter: [Entry; PARAMETERS],
    list: [Target; TARGETS],
    count: usize,
    connections: [Entry; CONNECTIONS],
}

impl Targets {
    pub(crate) const EMPTY: Self = Self {
        by_parameter: [Entry::NONE; PARAMETERS],
        list: [Target::UNUSED; TARGETS],
        count: 0,
        connections: [Entry::NONE; CONNECTIONS],
    };

    /// Collects the targets of `patch`.
    pub(crate) fn rebuild(&mut self, patch: &Patch) {
        self.by_parameter.fill(Entry::NONE);
        self.connections.fill(Entry::NONE);
        self.count = 0;
        self.list_parameters(patch);
        for (index, lane) in patch.lanes().iter().enumerate() {
            if let Some(target) = lane.and_then(|lane| self.entry(lane.parameter())) {
                target.lane = Entry::new(index);
            }
        }
        for (index, parameter) in patch.note_targets().iter().enumerate() {
            if let Some(target) = parameter.and_then(|parameter| self.entry(parameter)) {
                target.note_value = Entry::new(index);
            }
        }
        self.sort_connections(patch);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Target> {
        self.list.iter().take(self.count)
    }

    pub(crate) fn get(&self, index: usize) -> Option<Target> {
        self.list.get(index).copied().filter(|_| index < self.count)
    }

    /// Returns the target of a parameter, if something moves it.
    pub(crate) fn of(&self, parameter: ParameterIndex) -> Option<&Target> {
        let index = self.by_parameter.get(parameter.position())?.position()?;
        self.list.get(index)
    }

    /// Returns the index of the first target from `start` on that is no
    /// parameter of a slot up to `slot`.
    pub(crate) fn end_of_slot(&self, slot: SlotIndex, start: usize) -> usize {
        let end = (slot.position() + 1) * SLOT_PARAMETERS;
        let belongs = |target: &&Target| target.parameter.position() < end;
        start + self.iter().skip(start).take_while(belongs).count()
    }

    /// Returns the positions in the patch of the connections in `range`.
    pub(crate) fn connections(&self, range: Range<usize>) -> impl Iterator<Item = usize> {
        self.connections
            .get(range)
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry.position())
    }

    fn entry(&mut self, parameter: ParameterIndex) -> Option<&mut Target> {
        let index = self.by_parameter.get(parameter.position())?.position()?;
        self.list.get_mut(index)
    }

    fn list_parameters(&mut self, patch: &Patch) {
        let connected = patch.connections().iter().flatten().copied();
        let automated = patch.lanes().iter().flatten().copied();
        let moved = connected
            .map(Connection::target)
            .chain(automated.map(Lane::parameter))
            .chain(patch.note_targets().iter().flatten().copied());
        for parameter in moved {
            if let Some(entry) = self.by_parameter.get_mut(parameter.position()) {
                *entry = Entry::new(0);
            }
        }
        for (parameter, entry) in ParameterIndex::all().zip(&mut self.by_parameter) {
            if *entry == Entry::NONE {
                continue;
            }
            *entry = Entry::new(self.count);
            if let Some(target) = self.list.get_mut(self.count) {
                *target = Target {
                    curve: patch
                        .descriptor(parameter)
                        .map_or(Target::UNUSED.curve, Descriptor::curve),
                    parameter,
                    ..Target::UNUSED
                };
                self.count += 1;
            }
        }
    }

    fn sort_connections(&mut self, patch: &Patch) {
        for connection in patch.connections().iter().flatten().copied() {
            let runs_per_voice = patch.runs_per_voice(connection);
            if let Some(target) = self.entry(connection.target()) {
                if runs_per_voice {
                    target.voice_connections += 1;
                } else {
                    target.track_connections += 1;
                }
            }
        }
        let (mut first, mut rows) = (0, 0);
        for target in self.list.iter_mut().take(self.count) {
            target.first = first;
            first += target.track_connections + target.voice_connections;
            if target.voice_connections > 0 || target.note_value != Entry::NONE {
                target.voice_row = Entry::new(rows);
                rows += 1;
            }
        }
        let mut next = [[0; 2]; TARGETS];
        for (next, target) in next.iter_mut().zip(self.iter()) {
            *next = [target.first, target.first + target.track_connections];
        }
        for (index, connection) in patch.connections().iter().enumerate() {
            let Some(connection) = *connection else {
                continue;
            };
            let place = self
                .by_parameter
                .get(connection.target().position())
                .and_then(|entry| next.get_mut(entry.position()?))
                .and_then(|next| next.get_mut(usize::from(patch.runs_per_voice(connection))));
            if let Some(place) = place {
                if let Some(entry) = self.connections.get_mut(usize::from(*place)) {
                    *entry = Entry::new(index);
                }
                *place += 1;
            }
        }
    }
}
