use core::ops::Range;

use crate::{
    Curve, LANES, LaneIndex, MACROS, MacroIndex, Modulator, NoteValues, ParameterIndex, Patch,
    PatchChange, PatchError, Place, SLOT_PARAMETERS, SLOTS, Scope, Segment, SlotIndex,
    SongPosition, Source, Sum, VOICES, VoiceIndex,
    counts::PARAMETERS,
    cycles::Cycles,
    hash::RandomKey,
    modulator::{Inputs, Restart, SlotValues, State},
    place::macro_parameter,
    targets::{Entry, Target, Targets},
    voice::{NoteSources, Voice},
};

const NOTE_STREAM: u8 = u8::MAX;

/// Evaluates the parameters of a track, its modulators, and its lanes at each
/// control tick.
///
/// The value holds a copy of the [`Patch`], which follows the original through
/// the same changes. All functions allocate nothing, have a bounded cost, and
/// are safe to call in the audio path. The first [`tick`](Self::tick) after a
/// change to modules, slots, connections, or lanes also sorts the targets, which
/// takes longer.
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
    values: [f32; PARAMETERS],
    segments: [Option<Segment>; LANES],
    slot_rows: [Entry; SLOTS],
    states: [State; SLOTS],
    outputs: [f32; SLOTS],
    macros: [f32; MACROS],
    voices: [Voice; VOICES],
    latest: Option<VoiceIndex>,
    latest_note: u32,
    latest_start: Cycles,
    latest_sources: NoteSources,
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
            values: [0.0; PARAMETERS],
            segments: [None; LANES],
            slot_rows: [Entry::NONE; SLOTS],
            states: [State::new(crate::ModulatorKind::Lfo); SLOTS],
            outputs: [0.0; SLOTS],
            macros: [0.0; MACROS],
            voices: [Voice::IDLE; VOICES],
            latest: None,
            latest_note: 0,
            latest_start: Cycles::ZERO,
            latest_sources: NoteSources {
                level: 0.0,
                key: 0.0,
                random: 0.0,
            },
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
            _ => None,
        };
        self.patch.apply(change)?;
        match *change {
            PatchChange::Base(parameter, _) => self.rest(parameter),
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
                self.is_sorted = false;
            }
            PatchChange::Connection(..) => self.is_sorted = false,
            PatchChange::Step(..) | PatchChange::Seed(_) => {}
        }
        Ok(())
    }

    /// Starts a note on a voice.
    ///
    /// Envelopes start from their current level, which is 0 unless the voice was
    /// still sounding.
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues) {
        let (level, key) = note.sources();
        let sources = NoteSources {
            level,
            key,
            random: RandomKey {
                seed: self.patch.seed(),
                stream: NOTE_STREAM,
                note: note.count(),
            }
            .value(0),
        };
        self.latest = Some(voice);
        self.latest_note = note.count();
        self.latest_start = self.position;
        self.latest_sources = sources;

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
            let restart = modulator.kind().restart(&slot_values(&self.values, slot));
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
            voice.sources = sources;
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

    /// Restarts the modulators that restart with the clip.
    pub fn start_clip(&mut self) {
        self.clip_start = self.position;
        for (slot, row) in SlotIndex::all().zip(self.slot_rows) {
            let restarts = self.patch.slot(slot).is_some_and(|modulator| {
                modulator.kind().restart(&slot_values(&self.values, slot)) == Restart::Clip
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

    /// Sets the movement of a lane from now on, or stops the lane, which gives
    /// the parameter back to its base value.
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
    pub fn tick(&mut self, position: SongPosition) {
        self.position = position.0;
        if !self.is_sorted {
            self.sort_targets();
        }
        for segment in self.segments.iter_mut().flatten() {
            segment.advance();
        }
        self.read_macros();
        let mut next = 0;
        for slot in SlotIndex::all() {
            let end = self.targets.end_of_slot(slot, next);
            self.evaluate(next..end);
            self.run_slot(slot, next..end);
            next = end;
        }
        self.evaluate(next..self.targets.iter().count());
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
        if let Some(output) = self.outputs.get_mut(slot.position()) {
            *output = 0.0;
        }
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
        for target in self.targets.iter() {
            if let Some(value) = self.values.get_mut(target.parameter().position()) {
                *value = self.patch.resting_value(target.parameter());
            }
        }
        for (segment, lane) in self.segments.iter_mut().zip(self.patch.lanes()) {
            if lane.is_none() {
                *segment = None;
            }
        }
        self.targets.rebuild(&self.patch);
        self.is_sorted = true;
    }

    fn read_macros(&mut self) {
        let mut values = [0.0; MACROS];
        for (number, value) in MacroIndex::all().zip(&mut values) {
            *value = macro_parameter(number).map_or(0.0, |parameter| {
                let lane = self
                    .targets
                    .of(parameter)
                    .map_or(Entry::NONE, |target| target.lane);
                self.automated(parameter, lane).limited()
            });
        }
        self.macros = values;
    }

    fn automated(&self, parameter: ParameterIndex, lane: Entry) -> Sum {
        let base = Sum::from(self.patch.base(parameter));
        let moved = || {
            let lane = lane.position()?;
            let mode = (*self.patch.lanes().get(lane)?)?.mode();
            let segment = self.segments.get(lane)?.as_ref()?;
            Some(base.lane(segment.value(), mode))
        };
        moved().unwrap_or(base)
    }

    fn evaluate(&mut self, range: Range<usize>) {
        for index in range {
            let Some(target) = self.targets.get(index) else {
                continue;
            };
            let sum = self.automated(target.parameter(), target.lane);
            let sum = self.connected(sum, target.track_range(), None);
            if let Some(value) = self.values.get_mut(target.parameter().position()) {
                *value = target.curve.apply(sum);
            }
            if let Some(row) = target.voice_row.position() {
                self.evaluate_voices(&target, row, sum);
            }
        }
    }

    fn evaluate_voices(&mut self, target: &Target, row: usize, track_sum: Sum) {
        for index in 0..VOICES {
            let Some(voice) = self.voices.get(index).filter(|voice| voice.is_sounding) else {
                continue;
            };
            let offset = target
                .note_value
                .position()
                .and_then(|value| voice.offsets.get(value));
            let sum = offset.map_or(track_sum, |offset| track_sum.offset(*offset));
            let sum = self.connected(sum, target.voice_range(), Some(voice));
            if let Some(value) = self
                .voices
                .get_mut(index)
                .and_then(|voice| voice.values.get_mut(row))
            {
                *value = target.curve.apply(sum);
            }
        }
    }

    fn connected(&self, sum: Sum, range: Range<usize>, voice: Option<&Voice>) -> Sum {
        self.targets
            .connections(range)
            .filter_map(|index| self.patch.connections().get(index)?.as_ref())
            .fold(sum, |sum, connection| {
                sum.connection(
                    connection.amount().to_f32(),
                    self.read(connection.source(), voice),
                    connection.scaling().map(|source| self.read(source, voice)),
                )
            })
    }

    /// Reads a source for a voice, or for the track, which follows the voice
    /// that started last.
    fn read(&self, source: Source, voice: Option<&Voice>) -> f32 {
        let notes = voice.map_or(&self.latest_sources, |voice| &voice.sources);
        match source {
            Source::Slot(slot) => {
                let own = || {
                    let row = self.slot_rows.get(slot.position())?.position()?;
                    voice?.outputs.get(row)
                };
                own()
                    .or_else(|| self.outputs.get(slot.position()))
                    .copied()
                    .unwrap_or_default()
            }
            Source::Macro(number) => self
                .macros
                .get(number.position())
                .copied()
                .unwrap_or_default(),
            Source::NoteLevel => notes.level,
            Source::KeyTracking => notes.key,
            Source::NoteRandom => notes.random,
        }
    }

    fn run_slot(&mut self, slot: SlotIndex, targets: Range<usize>) {
        let Some(modulator) = self.patch.slot(slot) else {
            return;
        };
        let Some(mut state) = self.states.get(slot.position()).copied() else {
            return;
        };
        let values = slot_values(&self.values, slot);
        let restart = modulator.kind().restart(&values);
        let (position, clip_start) = (self.position, self.clip_start);
        let song = |start: Cycles| match restart {
            Restart::Note => position.since(start),
            Restart::Clip => position.since(clip_start),
            Restart::Never => position,
        };
        let seed = self.patch.seed();
        let random = |note: u32| RandomKey {
            seed,
            stream: slot.number(),
            note: if restart == Restart::Note { note } else { 0 },
        };
        let row = self
            .slot_rows
            .get(slot.position())
            .and_then(|row| row.position());
        let Some(row) = row else {
            let output = state.advance(&Inputs {
                values: &values,
                song: song(self.latest_start),
                steps: self.patch.steps(slot),
                random: random(self.latest_note),
            });
            self.keep(slot, state, Some(output));
            return;
        };

        state.advance_clock(&values, song(Cycles::ZERO));
        let mut followed = None;
        for index in 0..VOICES {
            let Some(voice) = self.voices.get(index).filter(|voice| voice.is_sounding) else {
                continue;
            };
            let Some(mut voice_state) = voice.states.get(row).copied() else {
                continue;
            };
            let output = voice_state.advance(&Inputs {
                values: &self.values_of_voice(values, voice, targets.clone()),
                song: song(voice.start),
                steps: self.patch.steps(slot),
                random: random(voice.note),
            });
            if self.latest.map(VoiceIndex::position) == Some(index) {
                followed = Some(output);
            }
            if let Some(voice) = self.voices.get_mut(index) {
                if let Some(entry) = voice.states.get_mut(row) {
                    *entry = voice_state;
                }
                if let Some(entry) = voice.outputs.get_mut(row) {
                    *entry = output;
                }
            }
        }
        self.keep(slot, state, followed);
    }

    fn keep(&mut self, slot: SlotIndex, state: State, output: Option<f32>) {
        if let Some(entry) = self.states.get_mut(slot.position()) {
            *entry = state;
        }
        if let (Some(entry), Some(output)) = (self.outputs.get_mut(slot.position()), output) {
            *entry = output;
        }
    }

    /// Replaces the values that differ between voices.
    fn values_of_voice(
        &self,
        mut values: SlotValues,
        voice: &Voice,
        targets: Range<usize>,
    ) -> SlotValues {
        for target in targets.filter_map(|index| self.targets.get(index)) {
            let own = target
                .voice_row
                .position()
                .and_then(|row| voice.values.get(row));
            let entry = values.get_mut(target.parameter().position() % SLOT_PARAMETERS);
            if let (Some(own), Some(entry)) = (own, entry) {
                *entry = *own;
            }
        }
        values
    }
}

fn slot_values(values: &[f32; PARAMETERS], slot: SlotIndex) -> SlotValues {
    values
        .get(Place::Slot(slot).positions())
        .and_then(|values| values.first_chunk())
        .copied()
        .unwrap_or_default()
}
