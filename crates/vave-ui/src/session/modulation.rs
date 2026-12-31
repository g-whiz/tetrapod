//! The modulators and the macros in a session, with their undo.

use vave_engine::SAMPLER;
use vave_mod::{
    Descriptor, MacroIndex, ModulatorCurve, ModulatorKind, ModulatorPosition, Norm, Place, SLOTS,
    SlotIndex, Source, hash,
};
use vave_seq::{HistoryError, OTHER_BYTES, TRACKS, TrackIndex};

use super::{Session, TrackKind, UndoKey, to_bytes};
use crate::{
    MixerRow,
    modulators::{
        Assignment, Destination, Item, Modulation, NoFreeConnection, Part, Setting, moved_macro,
        moved_step, parameter,
    },
    sound,
};

impl Session {
    /// Returns the modulators and the macros of the tracks. The function is safe to call in the audio path.
    #[must_use]
    pub const fn modulation(&self) -> &Modulation {
        &self.modulation
    }

    /// Returns a number for each track that changes with each change of its modulators and its
    /// macros. The function is safe to call in the audio path.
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
            Place::Insert(slot) => {
                let value = self.effects.slot(track, slot).get(destination.number);
                value.map(|(parameter, stored)| (*parameter, stored))
            }
            Place::Channel => {
                let row = MixerRow::of_number(destination.number)?;
                Some((*row.descriptor(), self.mixer.strip(track).stored(row)))
            }
            Place::NoteEffects | Place::Slot(_) => None,
        }
    }

    /// Turns the amount by which a source moves a parameter. An amount of 0 takes the
    /// connection back. A new one takes the place `wanted` if that is free. Returns whether the
    /// turn was refused, because the track has no free connection.
    pub(crate) fn turn_assignment(
        &mut self,
        track: TrackIndex,
        source: Source,
        (destination, wanted): (Destination, Option<u8>),
        detents: i8,
    ) -> Result<bool, HistoryError> {
        let modulators = self.modulation.track(track);
        match modulators.assigned(source, destination, wanted, detents) {
            Err(NoFreeConnection) => Ok(true),
            Ok(None) => Ok(false),
            Ok(Some((place, assignment))) => {
                let value = assignment.map_or([0; OTHER_BYTES], Assignment::to_bytes);
                self.change_modulation(track, Part::Assignment(place), value)?;
                Ok(false)
            }
        }
    }

    /// Turns a macro by a number of percent. Returns whether it moves something. A macro that moves
    /// nothing stays as it is.
    pub(crate) fn turn_macro(
        &mut self,
        track: TrackIndex,
        number: MacroIndex,
        detents: i8,
    ) -> Result<bool, HistoryError> {
        let modulators = self.modulation.track(track);
        if modulators.count(Source::Macro(number)) == 0 {
            return Ok(false);
        }
        let old = modulators.macro_value(number);
        let new = moved_macro(old, detents);
        if new != old {
            self.change_modulation(track, Part::Macro(number), to_bytes(new))?;
        }
        Ok(true)
    }

    /// Turns a setting of a modulator.
    pub(crate) fn turn_modulator(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        setting: Setting,
        detents: i8,
    ) -> Result<(), HistoryError> {
        let settings = self.modulation.track(track).get(slot);
        let kind = settings.kind();
        let Some(descriptor) = parameter(kind, setting) else {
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
        let settings = self.modulation.track(track).get(slot);
        let Some(old) = settings.steps().get(usize::from(step)).copied() else {
            return Ok(());
        };
        let new = moved_step(old, detents, settings.polarity());
        if new == old {
            return Ok(());
        }
        let mut value = [0; OTHER_BYTES];
        [value[0], value[1]] = new.steps().to_le_bytes();
        self.change_modulation(track, Part::Item(slot, Item::Step(step)), value)
    }

    /// Chooses another kind for a modulator, which keeps what it moves.
    pub(crate) fn set_modulator_kind(
        &mut self,
        track: TrackIndex,
        slot: SlotIndex,
        kind: ModulatorKind,
    ) -> Result<(), HistoryError> {
        if kind == self.modulation.track(track).get(slot).kind() {
            return Ok(());
        }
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
        if let Err(error) = self.record(UndoKey::Modulation(track, part), old) {
            self.modulation.exchange(place, old);
            return Err(error);
        }
        self.count_modulation_change(track);
        Ok(())
    }

    /// Counts a change of the modulators of a track.
    pub(super) fn count_modulation_change(&mut self, track: TrackIndex) {
        if let Some(count) = self.modulation_changes.get_mut(usize::from(track.number())) {
            *count = count.wrapping_add(1);
        }
    }
}
