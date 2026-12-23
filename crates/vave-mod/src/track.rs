use crate::{
    Curve, LANES, LaneIndex, MacroIndex, Modulator, NoteValues, ParameterIndex, Patch, PatchChange,
    PatchError, Place, SLOT_PARAMETERS, SLOTS, Scope, Segment, SlotIndex, SongPosition, Source,
    Sum, VOICES, VoiceIndex,
    counts::{OFFSETS, PARAMETERS, VOICE_TARGETS},
    cycles::Cycles,
    hash::RandomKey,
    modulator::{Inputs, Restart, Settings, SlotValues, State},
    source::{SourceIndex, Sources},
    targets::{Entry, Link, SlotTargets, Span, Targets},
    voice::Voice,
};

const NOTE_STREAM: u8 = u8::MAX;

/// Evaluates the parameters of a track, its modulators, and its lanes at each
/// control tick.
///
/// The value holds a copy of the [`Patch`], which follows the original through
/// the same changes. All functions allocate nothing, have a bounded cost, and
/// are safe to call in the audio path. The first [`tick`](Self::tick) after a
/// change to modules, slots, or connections also sorts the targets, which takes
/// longer. After a change to lanes only, it takes a little longer.
///
/// # Examples
///
/// ```
/// use vave_mod::{
///     Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, PatchChange, Place, Scope,
///     SlotIndex, SongPosition, Source, TrackModulation,
/// };
///
/// let mut track = TrackModulation::new();
/// let [first, second] = [SlotIndex::new(0)?, SlotIndex::new(1)?];
/// let lfo = Some(Modulator::new(ModulatorKind::Lfo, Scope::Track));
/// track.apply(&PatchChange::Slot(first, lfo))?;
/// track.apply(&PatchChange::Slot(second, lfo))?;
///
/// let rate = track.patch().parameter(Place::Slot(second), 1).ok_or("no rate")?;
/// let vibrato = Connection::new(Source::Slot(first), rate, Amount::ONE);
/// track.apply(&PatchChange::Connection(ConnectionIndex::new(0)?, Some(vibrato)))?;
///
/// let before = track.track_value(rate);
/// track.tick(SongPosition::START);
/// assert!(track.track_value(rate) > before);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct TrackModulation {
    patch: Patch,
    targets: Targets,
    is_sorted: bool,
    has_new_lanes: bool,
    values: [f32; PARAMETERS],
    segments: [Option<Segment>; LANES],
    slot_rows: [Entry; SLOTS],
    states: [State; SLOTS],
    sources: Sources,
    sums: [Sum; VOICE_TARGETS],
    voices: [Voice; VOICES],
    latest: Option<VoiceIndex>,
    latest_note: u32,
    latest_start: Cycles,
    position: Cycles,
    clip_start: Cycles,
}

impl Default for TrackModulation {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackModulation {
    /// Creates the modulation of a track with an empty patch.
    ///
    /// The value takes several KiB. A constant or a static holds the result
    /// without the temporary copies that a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            patch: Patch::new(),
            targets: Targets::EMPTY,
            is_sorted: true,
            has_new_lanes: false,
            values: [0.0; PARAMETERS],
            segments: [None; LANES],
            slot_rows: [Entry::NONE; SLOTS],
            states: [State::new(crate::ModulatorKind::Lfo); SLOTS],
            sources: Sources::INITIAL,
            sums: [Sum::new(0.0); VOICE_TARGETS],
            voices: [Voice::IDLE; VOICES],
            latest: None,
            latest_note: 0,
            latest_start: Cycles::ZERO,
            position: Cycles::ZERO,
            clip_start: Cycles::ZERO,
        }
    }

    /// Returns the patch that the track plays.
    #[must_use]
    pub const fn patch(&self) -> &Patch {
        &self.patch
    }

    /// Applies a change to the patch, which is heard from the next tick on.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which changes nothing. A change that the
    /// original patch has accepted is refused only if an earlier one was lost.
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError> {
        let previous = match *change {
            PatchChange::Slot(slot, _) => self.patch.slot(slot),
            PatchChange::Base(..)
            | PatchChange::Module(..)
            | PatchChange::Step(..)
            | PatchChange::Connection(..)
            | PatchChange::Lane(..)
            | PatchChange::Seed { .. } => None,
        };
        self.patch.apply(change)?;
        match *change {
            PatchChange::Base(parameter, value) => {
                self.rest(parameter);
                self.targets.set_base(parameter, value);
            }
            PatchChange::Module(place, _) => {
                self.rest_all(place);
                self.is_sorted = false;
            }
            PatchChange::Slot(slot, modulator) => {
                self.rest_all(Place::Slot(slot));
                if modulator != previous {
                    self.reset_slot(slot, modulator);
                }
                self.is_sorted = false;
            }
            PatchChange::Lane(lane, _) => {
                self.set_segment(lane, None);
                self.has_new_lanes = true;
            }
            PatchChange::Connection(..) => self.is_sorted = false,
            PatchChange::Step(..) | PatchChange::Seed { .. } => {}
        }
        Ok(())
    }

    /// Moves the song to `position` without any time passing.
    ///
    /// Every jump needs this call: a start, a continuation, or a stop of playback
    /// that changes the position, and a track that joins a song. It comes before
    /// the events of the next tick, because a note starts at the position that the
    /// track knows. A synchronized modulator that restarts with a note or a clip
    /// keeps its phase over the jump. One that never restarts takes its phase from
    /// the new position.
    pub fn set_position(&mut self, position: SongPosition) {
        let previous = core::mem::replace(&mut self.position, position.0);
        let starts = self.voices.iter_mut().map(|voice| &mut voice.start);
        for start in starts.chain([&mut self.latest_start, &mut self.clip_start]) {
            *start = position.0.since(previous.since(*start));
        }
    }

    /// Starts a note on a voice, at the end of the last tick or at the position
    /// that [`set_position`](Self::set_position) has set since.
    ///
    /// Envelopes start from their current level, which is 0 unless the voice was
    /// still sounding.
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues) {
        let (level, key) = note.sources();
        let random = RandomKey {
            seed: self.patch.seed(),
            stream: NOTE_STREAM,
            note: note.count(),
        };
        let sources = [level, key, random.value(0)];
        self.latest = Some(voice);
        self.latest_note = note.count();
        self.latest_start = self.position;
        self.sources.set_note(sources);

        let (was_sounding, mut states) = self
            .voices
            .get(voice.position())
            .map_or((false, Voice::IDLE.states), |voice| {
                (voice.is_sounding, voice.states)
            });
        let slots = SlotIndex::all().zip(&mut self.states).zip(&self.slot_rows);
        for ((slot, state), row) in slots {
            let Some(modulator) = self.patch.slot(slot) else {
                continue;
            };
            let restart = Restart::of(modulator.kind(), slot_values(&self.values, slot));
            if let Some(voice_state) = row.position().and_then(|row| states.get_mut(row)) {
                if !was_sounding {
                    *voice_state = State::new(modulator.kind());
                }
                voice_state.start(match restart {
                    Restart::Note => Cycles::ZERO,
                    Restart::Clip | Restart::Never => state.cycles(),
                });
            } else if restart == Restart::Note {
                state.start(Cycles::ZERO);
            }
        }
        if let Some(voice) = self.voices.get_mut(voice.position()) {
            voice.is_sounding = true;
            voice.note = note.count();
            voice.start = self.position;
            voice.sources.set_note(sources);
            voice.offsets = note.offsets();
            voice.states = states;
        }
    }

    /// Releases the note on a voice, so its envelopes start their release.
    ///
    /// The voice goes on until [`end_voice`](Self::end_voice). An envelope of the
    /// track follows the voice that started last.
    pub fn note_off(&mut self, voice: VoiceIndex) {
        if self.latest == Some(voice) {
            self.states.iter_mut().for_each(State::release);
        }
        if let Some(voice) = self.voices.get_mut(voice.position()) {
            voice.states.iter_mut().for_each(State::release);
        }
    }

    /// Ends a voice that has become silent or that another note takes.
    ///
    /// An idle voice costs nothing. A parameter of the track that followed it
    /// keeps the last value of its sources.
    pub fn end_voice(&mut self, voice: VoiceIndex) {
        self.note_off(voice);
        if let Some(voice) = self.voices.get_mut(voice.position()) {
            voice.is_sounding = false;
        }
    }

    /// Restarts the modulators that restart with the clip, whose first step lies
    /// at `origin`.
    ///
    /// The origin may lie before the current position. A synchronized modulator
    /// then has the phase that it would have if the clip had played from its first
    /// step, and a free one starts its cycle now. A new pass of the same clip is
    /// not a start.
    pub fn start_clip(&mut self, origin: SongPosition) {
        self.clip_start = origin.0;
        for (slot, row) in SlotIndex::all().zip(self.slot_rows) {
            let restarts = self.patch.slot(slot).is_some_and(|modulator| {
                Restart::of(modulator.kind(), slot_values(&self.values, slot)) == Restart::Clip
            });
            if !restarts {
                continue;
            }
            if let Some(state) = self.states.get_mut(slot.position()) {
                state.start(Cycles::ZERO);
            }
            for voice in &mut self.voices {
                if let Some(state) = row.position().and_then(|row| voice.states.get_mut(row)) {
                    state.start(Cycles::ZERO);
                }
            }
        }
    }

    /// Sets the movement of a lane from the next tick on, or stops the lane, which
    /// gives the parameter back to its base value.
    ///
    /// The next [`tick`](Self::tick) gives the value of `segment` as it is, and
    /// each later one advances it first. The phase therefore belongs to the end of
    /// that tick, and a keyframe anywhere in the tick takes effect in it.
    ///
    /// A lane without a parameter ignores the segment, and a lane that moves a
    /// choice always holds its value.
    pub fn set_segment(&mut self, lane: LaneIndex, segment: Option<Segment>) {
        let descriptor = self
            .patch
            .lane(lane)
            .and_then(|lane| self.patch.descriptor(lane.parameter()));
        let segment = descriptor.zip(segment).map(|(descriptor, segment)| {
            if matches!(descriptor.curve(), Curve::Choices(_)) {
                segment.held()
            } else {
                segment
            }
        });
        if let Some(entry) = self.segments.get_mut(lane.position()) {
            *entry = segment;
        }
    }

    /// Moves one control tick ahead and computes every value for its end, at
    /// which the song has reached `position`.
    ///
    /// The position goes on from that of the last tick. After a jump,
    /// [`set_position`](Self::set_position) comes first.
    pub fn tick(&mut self, position: SongPosition) {
        self.position = position.0;
        if !self.is_sorted {
            self.sort_targets();
        }
        if self.has_new_lanes {
            self.resolve_lanes();
        }
        self.evaluate_lanes();
        self.read_macros();
        for (slot, targets) in SlotIndex::all().zip(self.targets.slots) {
            if let Some(modulator) = self.patch.slot(slot) {
                self.evaluate(targets);
                self.run_slot(slot, modulator, targets.voice);
            }
        }
        self.evaluate(self.targets.sounds);
        for segment in self.segments.iter_mut().flatten() {
            segment.advance();
        }
    }

    /// Returns the value of a parameter after its curve, without what differs
    /// between voices.
    #[must_use]
    pub fn track_value(&self, parameter: ParameterIndex) -> f32 {
        self.values
            .get(parameter.position())
            .copied()
            .unwrap_or_default()
    }

    /// Returns what the connections add to a parameter for the whole track, before
    /// the curve and without a limit, or 0 if nothing moves it.
    ///
    /// The sum leaves out the base value, the lane, and what differs between
    /// voices. A caller that evaluates the parameter elsewhere starts a
    /// [`Sum`] with its own value and adds this one. The function reads the sources
    /// of the last [`tick`](Self::tick), so it belongs directly after one.
    #[must_use]
    pub fn modulation(&self, parameter: ParameterIndex) -> f32 {
        self.targets.of(parameter).map_or(0.0, |target| {
            let mut links = self.targets.links_from(target.links);
            let count = target.links.count();
            Link::add(&mut links, count, Sum::new(0.0), &self.sources).unlimited()
        })
    }

    /// Returns the value of a parameter for a voice after its curve.
    ///
    /// The value belongs to the last tick, so a new voice has none before the
    /// first tick after its note.
    #[must_use]
    pub fn voice_value(&self, parameter: ParameterIndex, voice: VoiceIndex) -> f32 {
        let own = || {
            let row = self.targets.of(parameter)?.voice_row.position()?;
            self.voices.get(voice.position())?.values.get(row).copied()
        };
        own().unwrap_or_else(|| self.track_value(parameter))
    }

    fn rest(&mut self, parameter: ParameterIndex) {
        if let Some(value) = self.values.get_mut(parameter.position()) {
            *value = self.patch.resting_value(parameter);
        }
    }

    fn rest_all(&mut self, place: Place) {
        for offset in 0..place.positions().len() {
            if let Some(parameter) = place.parameter(offset) {
                self.rest(parameter);
            }
        }
    }

    fn reset_slot(&mut self, slot: SlotIndex, modulator: Option<Modulator>) {
        let state = modulator.map(|modulator| State::new(modulator.kind()));
        let runs_per_voice = modulator.is_some_and(|slot| slot.scope() == Scope::Voice);
        if let Some(entry) = self.slot_rows.get_mut(slot.position()) {
            *entry = Entry::NONE;
        }
        let row = (0..crate::VOICE_SLOTS)
            .map(Entry::new)
            .find(|row| !self.slot_rows.contains(row))
            .filter(|_| runs_per_voice)
            .unwrap_or(Entry::NONE);
        if let Some(entry) = self.slot_rows.get_mut(slot.position()) {
            *entry = row;
        }
        self.sources.set(SourceIndex::of(Source::Slot(slot)), 0.0);
        let Some(state) = state else {
            return;
        };
        if let Some(entry) = self.states.get_mut(slot.position()) {
            *entry = state;
        }
        for voice in &mut self.voices {
            if let Some(entry) = row.position().and_then(|row| voice.states.get_mut(row)) {
                *entry = state;
            }
        }
    }

    fn sort_targets(&mut self) {
        for parameter in self.targets.rebuild(&self.patch).iter() {
            self.rest(parameter);
        }
        self.is_sorted = true;
        self.has_new_lanes = true;
    }

    fn resolve_lanes(&mut self) {
        for (segment, lane) in self.segments.iter_mut().zip(self.patch.lanes()) {
            if lane.is_none() {
                *segment = None;
            }
        }
        for parameter in self
            .targets
            .resolve_lanes(&self.patch)
            .into_iter()
            .flatten()
        {
            self.rest(parameter);
        }
        self.has_new_lanes = false;
    }

    /// Computes the parameters that only a lane moves.
    fn evaluate_lanes(&mut self) {
        for (lane, segment) in self.targets.lanes.iter().zip(&self.segments) {
            let Some(lane) = lane.filter(|lane| lane.is_alone) else {
                continue;
            };
            let base = || self.patch.base(lane.parameter).to_f32();
            let value = segment.as_ref().map_or_else(base, Segment::value);
            if let Some(entry) = self.values.get_mut(lane.parameter.position()) {
                *entry = lane.curve.apply(Sum::new(value));
            }
        }
    }

    fn read_macros(&mut self) {
        for (number, start) in MacroIndex::all().zip(self.targets.macros) {
            let value = start.sum(&self.segments).limited();
            self.set_source(Source::Macro(number), value);
        }
    }

    /// Sets a source of the track, also for the voices if their connections read
    /// it.
    fn set_source(&mut self, source: Source, value: f32) {
        let source = SourceIndex::of(source);
        self.sources.set(source, value);
        if self.targets.voice_sources & source.bit() != 0 {
            for voice in sounding(&mut self.voices) {
                voice.sources.set(source, value);
            }
        }
    }

    fn evaluate(&mut self, targets: SlotTargets) {
        let list = self
            .targets
            .list
            .get(targets.track.range())
            .unwrap_or_default();
        let Some(first) = list.first() else {
            return;
        };
        let mut links = self.targets.links_from(first.links);
        for target in list {
            let sum = target.start.sum(&self.segments);
            let sum = Link::add(&mut links, target.links.count(), sum, &self.sources);
            if let Some(value) = self.values.get_mut(target.parameter.position()) {
                *value = target.curve.apply(sum);
            }
            if let Some(entry) = target
                .voice_row
                .position()
                .and_then(|row| self.sums.get_mut(row))
            {
                *entry = sum;
            }
        }

        let rows = targets.voice.range();
        let list = self
            .targets
            .voice_list
            .get(rows.clone())
            .unwrap_or_default();
        let Some(first) = list.first() else {
            return;
        };
        let sums = self.sums.get(rows.clone()).unwrap_or_default();
        for voice in sounding(&mut self.voices) {
            let values = voice.values.get_mut(rows.clone()).unwrap_or_default();
            let mut links = self.targets.links_from(first.links);
            for ((target, sum), value) in list.iter().zip(sums).zip(values) {
                let sum = sum.offset(voice.offsets[usize::from(target.offset) % OFFSETS]);
                let sum = Link::add(&mut links, target.links.count(), sum, &voice.sources);
                *value = target.curve.apply(sum);
            }
        }
    }

    fn run_slot(&mut self, slot: SlotIndex, modulator: Modulator, targets: Span) {
        let Some(state) = self.states.get_mut(slot.position()) else {
            return;
        };
        let kind = modulator.kind();
        let values = slot_values(&self.values, slot);
        let settings = Settings::new(kind, values);
        let restart = Restart::of(kind, values);
        let (position, clip_start) = (self.position, self.clip_start);
        let steps = self.patch.steps(slot);
        let seed = self.patch.seed();
        let inputs = |start: Cycles, note: u32| Inputs {
            song: match restart {
                Restart::Note => position.since(start),
                Restart::Clip => position.since(clip_start),
                Restart::Never => position,
            },
            steps,
            random: RandomKey {
                seed,
                stream: slot.number(),
                note: if restart == Restart::Note { note } else { 0 },
            },
        };
        let row = self
            .slot_rows
            .get(slot.position())
            .and_then(|row| row.position());
        let Some(row) = row else {
            let output = state.advance(&settings, &inputs(self.latest_start, self.latest_note));
            self.set_source(Source::Slot(slot), output);
            return;
        };

        state.advance_clock(&settings, inputs(Cycles::ZERO, 0).song);
        let own_targets = self
            .targets
            .voice_list
            .get(targets.range())
            .unwrap_or_default();
        let source = SourceIndex::of(Source::Slot(slot));
        for (index, voice) in VoiceIndex::all().zip(&mut self.voices) {
            let Some(state) = voice.states.get_mut(row).filter(|_| voice.is_sounding) else {
                continue;
            };
            let inputs = inputs(voice.start, voice.note);
            let output = if own_targets.is_empty() {
                state.advance(&settings, &inputs)
            } else {
                let mut values = *values;
                let own = voice.values.get(targets.range()).unwrap_or_default();
                for (target, own) in own_targets.iter().zip(own) {
                    if let Some(value) = values.get_mut(usize::from(target.slot_offset)) {
                        *value = *own;
                    }
                }
                state.advance(&Settings::new(kind, &values), &inputs)
            };
            voice.sources.set(source, output);
            if self.latest == Some(index) {
                self.sources.set(source, output);
            }
        }
    }
}

fn sounding(voices: &mut [Voice; VOICES]) -> impl Iterator<Item = &mut Voice> {
    voices.iter_mut().filter(|voice| voice.is_sounding)
}

fn slot_values(values: &[f32; PARAMETERS], slot: SlotIndex) -> &SlotValues {
    const NONE: &SlotValues = &[0.0; SLOT_PARAMETERS];
    values
        .get(Place::Slot(slot).positions())
        .and_then(|values| values.first_chunk())
        .unwrap_or(NONE)
}
