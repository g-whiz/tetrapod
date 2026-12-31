//! Brings the modulators and the macros of the screens, and what they move, into the patch of a
//! track.

use vave_mod::{
    Connection, ConnectionIndex, Modulator, Patch, PatchChange, Place, SlotIndex, StepIndex,
};
use vave_ui::{Assignment, Modulators};

/// Passes the changes that turn the modulators and the macros of `patch` into the wanted ones to
/// `apply`, one after the other. Stops when `apply` returns `false`.
///
/// Connections that go come first and new ones last, so that the patch never holds more of them
/// than before or after.
pub(crate) fn follow(
    patch: &mut Patch,
    wanted: &Modulators,
    mut apply: impl FnMut(&mut Patch, PatchChange) -> bool,
) -> bool {
    for (index, assignment) in ConnectionIndex::all().zip(wanted.assignments()) {
        let present = patch.connection(index);
        let new = connection(patch, *assignment);
        let is_same = |present: Connection| {
            new.is_some_and(|new| {
                (new.source(), new.target()) == (present.source(), present.target())
            })
        };
        if present.is_some_and(|present| !is_same(present))
            && !apply(patch, PatchChange::Connection(index, None))
        {
            return false;
        }
    }
    for (number, value) in (0..).zip(wanted.macros()) {
        if let Some(parameter) = patch.parameter(Place::Channel, number)
            && patch.base(parameter) != *value
            && !apply(patch, PatchChange::Base(parameter, *value))
        {
            return false;
        }
    }
    for slot in SlotIndex::all() {
        let modulator = Modulator::new(wanted.get(slot).kind());
        if patch.slot(slot) != Some(modulator)
            && !apply(patch, PatchChange::Slot(slot, Some(modulator)))
        {
            return false;
        }
    }
    for slot in SlotIndex::all() {
        let settings = wanted.get(slot);
        for (number, value) in (0..).zip(settings.values()) {
            if let Some(parameter) = patch.parameter(Place::Slot(slot), number)
                && patch.base(parameter) != *value
                && !apply(patch, PatchChange::Base(parameter, *value))
            {
                return false;
            }
        }
        if settings.kind() != vave_mod::ModulatorKind::Steps {
            continue;
        }
        let present = *patch.steps(slot);
        for (step, (present, value)) in
            StepIndex::all().zip(present.into_iter().zip(settings.steps()))
        {
            if present != *value && !apply(patch, PatchChange::Step(slot, step, *value)) {
                return false;
            }
        }
    }
    for (index, assignment) in ConnectionIndex::all().zip(wanted.assignments()) {
        let new = connection(patch, *assignment);
        if patch.connection(index) != new && !apply(patch, PatchChange::Connection(index, new)) {
            return false;
        }
    }
    true
}

fn connection(patch: &Patch, assignment: Option<Assignment>) -> Option<Connection> {
    let assignment = assignment?;
    let (place, number) = assignment.target();
    let target = patch.parameter(place, number)?;
    Some(Connection::new(
        assignment.source(),
        target,
        assignment.amount(),
    ))
}
