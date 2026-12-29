//! The modulators in a session, with their undo.

use vave_engine::SAMPLER;
use vave_mod::{
    Descriptor, ModulatorCurve, ModulatorPosition, Norm, Place, SLOTS, SlotIndex, hash,
};
use vave_seq::{HistoryError, OTHER_BYTES, TRACKS, TrackIndex};

use super::{Session, TrackKind, UndoKey, to_bytes};
use crate::{
    MixerRow,
    modulators::{Assignment, Destination, Item, Limit, Modulation, Part, moved_step, parameter},
    sound,
};

impl Session {
    /// Returns the modulators of the tracks. The function is safe to call in the audio path.
    #[must_use]
    pub const fn modulation(&self) -> &Modulation {
        &self.modulation
    }

    /// Returns a number for each track that changes with each change of its modulators. The
    /// function is safe to call in the audio path.
    #[must_use]
    pub const fn modulation_changes(&self) -> &[u32; TRACKS] {
        &self.modulation_changes
    }

    /// Counts a change that may concern the modulators of every track.
    pub(super) fn count_modulation_changes(&mut self) {
        for count in &mut self.modulation_changes {
            *count = count.wrapping_add(1);
        }
    }

    /// Reports where the modulators of a track are, or `None` for one that does not run. The
    /// function is safe to call in the audio path.
    pub fn set_modulator_positions(
        &mut self,
        track: TrackIndex,
        positions: [Option<ModulatorPosition>; SLOTS],
    ) {
        if let Some(present) = self
            .modulator_positions
            .get_mut(usize::from(track.number()))
        {
            *present = positions;
        }
    }

    /// Returns where a modulator is, or `None` if it does not run.
    #[must_use]
    pub fn modulator_position(
        &self,
        track: TrackIndex,
        slot: SlotIndex,
    ) -> Option<ModulatorPosition> {
        let of_track = self.modulator_positions.get(usize::from(track.number()))?;
        *of_track.get(usize::from(slot.number()))?
    }

    /// Returns the outputs of a modulator, with the random values that its track plays.
    #[must_use]
    pub fn modulator_curve(&self, track: TrackIndex, slot: SlotIndex) -> ModulatorCurve {
        let settings = self.modulation.track(track).get(slot);
        let seed = hash(self.song.seed(), &[track.number().into()]);
        ModulatorCurve::new(
            settings.kind(),
            settings.values(),
            settings.steps(),
            slot,
            seed,
        )
    }

    /// Returns a parameter in the patch of a track that a screen shows, and its value.
    pub(crate) fn parameter(
        &self,
        track: TrackIndex,
        destination: Destination,
    ) -> Option<(Descriptor, Norm)> {
        match destination.place {
            Place::Instrument if Self::kind(track) == TrackKind::Sampler => {
                let parameter = SAMPLER.parameters().get(usize::from(destination.number));
                parameter.map(|parameter| (*parameter, parameter.default_value()))
            }
            Place::Instrument => self.sounds.get(track, destination.number),
            Place::Insert(slot) => self.effects.slot(track, slot).get(destination.number),
            Place::Channel => {
                let row = MixerRow::of_number(destination.number)?;
                Some((*row.descriptor(), self.mixer.strip(track).stored(row)))
            }
            Place::NoteEffects | Place::Slot(_) => None,
        }
    }

    /// Returns where the modulators have moved a parameter from this value, from 0 to 1, or `None`
    /// if none of them can move it. `output` returns the present output of a modulator.
    pub(crate) fn moved_value(
        &self,
        track: TrackIndex,
        (destination, stored): (Destination, Norm),
        mut output: impl FnMut(SlotIndex) -> f32,
    ) -> Option<f32> {
        let assignments = self.modulation.track(track).assignments().iter().flatten();
        let target = (destination.place, destination.number);
        let mut assignments = assignments
            .filter(|assignment| assignment.target() == target)
            .peekable();
        assignments.peek()?;
        let sum = assignments.fold(stored.to_f32(), |sum, assignment| {
            sum + assignment.amount().to_f32() * output(assignment.slot())
        });
        Some(sum.clamp(0.0, 1.0))
    }

    /// Returns the present output of a modulator, which is 0 for one that does not run.
    pub(crate) fn modulator_output(&self, track: TrackIndex, slot: SlotIndex) -> f32 {
        let kind = self.modulation.track(track).get(slot).kind();
        let position = self.modulator_position(track, slot);
        let position = position.filter(|position| position.kind() == kind);
        position.map_or(0.0, |position| {
            self.modulator_curve(track, slot).output(position)
        })
    }

    /// Turns the amount by which a modulator moves a parameter. An amount of 0 takes the
    /// connection back. A new one takes the place `wanted` if that is free. Returns the limit if no
    /// more connection fits.
    pub(crate) fn turn_assignment(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        (destination, wanted): (Destination, Option<u8>),
        detents: i8,
    ) -> Result<Option<Limit>, HistoryError> {
        let modulators = self.modulation.track(track);
        match modulators.assigned(slot, destination, wanted, detents) {
            Err(limit) => Ok(Some(limit)),
            Ok(None) => Ok(None),
            Ok(Some((place, assignment))) => {
                let value = assignment.map_or([0; OTHER_BYTES], Assignment::to_bytes);
                self.change_modulation(track, Part::Assignment(place), value)?;
                Ok(None)
            }
        }
    }

    /// Takes back every connection to a module that goes.
    pub(super) fn remove_assignments(
        &mut self,
        track: TrackIndex,
        place: Place,
    ) -> Result<(), HistoryError> {
        while let Some(index) = self.modulation.track(track).first_on(place) {
            self.change_modulation(track, Part::Assignment(index), [0; OTHER_BYTES])?;
        }
        Ok(())
    }

    /// Turns the parameter of a modulator that has this name.
    pub(crate) fn turn_modulator(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        name: &str,
        detents: i8,
    ) -> Result<(), HistoryError> {
        let settings = self.modulation.track(track).get(slot);
        let kind = settings.kind();
        let Some(descriptor) = parameter(kind, name) else {
            return Ok(());
        };
        let old = settings.value(descriptor);
        let new = sound::turned(descriptor, old, detents);
        if new == old {
            return Ok(());
        }
        let item = Item::Value(kind as u8, descriptor.number());
        self.change_modulation(track, Part::Item(slot, item), to_bytes(new))
    }

    /// Turns a value of the steps modulator.
    pub(crate) fn turn_modulator_step(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        step: u8,
        detents: i8,
    ) -> Result<(), HistoryError> {
        let steps = self.modulation.track(track).get(slot).steps();
        let Some(old) = steps.get(usize::from(step)).copied() else {
            return Ok(());
        };
        let new = moved_step(old, detents);
        if new == old {
            return Ok(());
        }
        let mut value = [0; OTHER_BYTES];
        [value[0], value[1]] = new.steps().to_le_bytes();
        self.change_modulation(track, Part::Item(slot, Item::Step(step)), value)
    }

    /// Chooses another kind for a modulator, which keeps what it moves. Returns the limit if
    /// the turn has skipped a kind without room for that.
    pub(crate) fn turn_modulator_kind(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        detents: i8,
    ) -> Result<Option<Limit>, HistoryError> {
        let modulators = self.modulation.track(track);
        let (kind, limit) = modulators.turned_kind(slot, detents);
        if kind == modulators.get(slot).kind() {
            return Ok(limit);
        }
        let mut value = [0; OTHER_BYTES];
        value[0] = kind as u8;
        self.change_modulation(track, Part::Item(slot, Item::Kind), value)?;
        Ok(limit)
    }

    /// Replaces a part, and forgets the change if the undo has no room for the old value.
    fn change_modulation(
        &mut self,
        track: TrackIndex,
        part: Part,
        value: [u8; OTHER_BYTES],
    ) -> Result<(), HistoryError> {
        let place = (track, part);
        let Some(old) = self.modulation.exchange(place, value) else {
            return Ok(());
        };
        if let Err(error) = self.record(UndoKey::Modulation(track, part), old) {
            self.modulation.exchange(place, old);
            return Err(error);
        }
        if let Some(count) = self.modulation_changes.get_mut(usize::from(track.number())) {
            *count = count.wrapping_add(1);
        }
        Ok(())
    }
}
