//! The modulators in a session, with their undo.

use vave_mod::{Descriptor, ModulatorPosition, Norm, Place, SLOTS, SlotIndex};
use vave_seq::{HistoryError, OTHER_BYTES, TRACKS, TrackIndex};

use super::{Session, UndoKey, to_bytes};
use crate::{
    modulators::{Assignment, Destination, Item, Modulation, Part, moved_step, parameter},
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

    pub(crate) fn modulator_position(
        &self,
        track: TrackIndex,
        slot: SlotIndex,
    ) -> Option<ModulatorPosition> {
        let of_track = self.modulator_positions.get(usize::from(track.number()))?;
        *of_track.get(usize::from(slot.number()))?
    }

    /// Returns a parameter in the patch of a track that a screen shows, and its value.
    pub(crate) fn parameter(
        &self,
        track: TrackIndex,
        destination: Destination,
    ) -> Option<(Descriptor, Norm)> {
        match destination.place {
            Place::Instrument => self.sounds.get(track, destination.number),
            Place::Insert(_) | Place::NoteEffects | Place::Channel | Place::Slot(_) => None,
        }
    }

    /// Turns the amount by which a modulator moves a parameter. An amount of 0 takes the
    /// connection back. Nothing happens if no more connection fits.
    pub(crate) fn turn_assignment(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        destination: Destination,
        detents: i8,
    ) -> Result<(), HistoryError> {
        let modulators = self.modulation.track(track);
        let Some((place, assignment)) = modulators.assigned(slot, destination, detents) else {
            return Ok(());
        };
        let value = assignment.map_or([0; OTHER_BYTES], Assignment::to_bytes);
        self.change_modulation(track, Part::Assignment(place), value)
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

    /// Chooses another kind for a modulator, which keeps what it moves.
    pub(crate) fn turn_modulator_kind(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        detents: i8,
    ) -> Result<(), HistoryError> {
        let modulators = self.modulation.track(track);
        let Some(kind) = modulators.turned_kind(slot, detents) else {
            return Ok(());
        };
        let mut value = [0; OTHER_BYTES];
        value[0] = kind as u8;
        self.change_modulation(track, Part::Item(slot, Item::Kind), value)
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
        let entry = UndoKey::Modulation(track, part).entry(old);
        if let Err(error) = self.history.record(&self.song, entry) {
            self.modulation.exchange(place, old);
            return Err(error);
        }
        if let Some(count) = self.modulation_changes.get_mut(usize::from(track.number())) {
            *count = count.wrapping_add(1);
        }
        self.is_unsaved = true;
        self.changes = self.changes.wrapping_add(1);
        Ok(())
    }
}
