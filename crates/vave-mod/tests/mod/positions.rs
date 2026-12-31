//! The positions of the modulators, and the curves that a screen draws from them.

use vave_mod::{
    Amount, ModulatorCurve, ModulatorKind, ModulatorPosition, Norm, ParameterIndex, PatchChange,
    Place, SLOT_PARAMETERS, SlotIndex, StepIndex,
};

use crate::setup::{Track, assert_close, slot, voice_index};

const VALUES: [Norm; 4] = [
    Norm::HALF,
    Norm::for_choice(1, 4),
    Norm::for_choice(2, 4),
    Norm::for_choice(3, 4),
];

fn first() -> SlotIndex {
    SlotIndex::new(0).unwrap()
}

fn position(track: &Track) -> Option<ModulatorPosition> {
    track.modulation.modulator_position(first())
}

/// Returns a track with one modulator, and the parameter that it moves.
fn track_with(kind: ModulatorKind) -> (Track, ParameterIndex) {
    let mut track = Track::new();
    let place = track.set_slot(0, kind);
    let probe = track.probe(slot(0), 0);
    for parameter in kind.descriptor().parameters() {
        if parameter.name() == "Fade-in" {
            track.set(place, parameter.number(), Norm::ZERO);
        }
    }
    (track, probe)
}

/// Returns the curve that belongs to the patch of a track.
fn curve(track: &Track, kind: ModulatorKind) -> ModulatorCurve {
    let patch = track.modulation.patch();
    let mut values = [Norm::ZERO; SLOT_PARAMETERS];
    for (number, value) in (0..).zip(&mut values) {
        if let Some(parameter) = patch.parameter(Place::Slot(first()), number) {
            *value = patch.base(parameter);
        }
    }
    ModulatorCurve::new(kind, &values, patch.steps(first()), first(), patch.seed())
}

fn set_steps(track: &mut Track) {
    for (step, amount) in StepIndex::all().zip((0..).map(|step| step * 1_999 % 16_384)) {
        let amount = Amount::new(if amount % 2 == 0 { amount } else { -amount }).unwrap();
        track.apply(PatchChange::Step(first(), step, amount));
    }
}

#[test]
fn the_curve_of_each_kind_shows_what_the_track_plays() {
    for kind in ModulatorKind::ALL {
        for (setting, value) in (0..8).flat_map(|setting| VALUES.map(|value| (setting, value))) {
            let (mut track, probe) = track_with(kind);
            let settings = kind.descriptor().parameters();
            if let Some(parameter) = settings.get(setting)
                && parameter.name() != "Fade-in"
            {
                track.set(Place::Slot(first()), parameter.number(), value);
            }
            track.apply(PatchChange::Seed {
                project: 7,
                track: 2,
            });
            if kind == ModulatorKind::Steps {
                set_steps(&mut track);
            }
            track.note_on(0, 5);
            let mut curve = curve(&track, kind);
            for _ in 0..40 {
                track.run(0.037);
                let position = position(&track).unwrap();
                assert_eq!(position.kind(), kind);
                let played = track.track_probe(probe);
                assert_close(played, curve.output(position), 1e-2);
            }
        }
    }
}

#[test]
fn the_position_of_an_envelope_gives_its_output_also_after_a_restart_on_the_way() {
    let (mut track, probe) = track_with(ModulatorKind::Envelope);
    for number in [0, 2, 4] {
        track.set(Place::Slot(first()), number, Norm::HALF);
    }
    let mut curve = curve(&track, ModulatorKind::Envelope);
    let mut check = |track: &mut Track, stage| {
        track.run(0.4);
        let position = position(track).unwrap();
        assert_eq!(position.cycle(), stage);
        assert_close(track.track_probe(probe), curve.output(position), 1e-6);
    };
    track.note_on(0, 0);
    check(&mut track, 0);
    track.modulation.note_off(voice_index(0));
    check(&mut track, 4);
    track.note_on(1, 1);
    check(&mut track, 0);
}

#[test]
fn an_envelope_has_a_position_before_a_note_and_after_the_last_voice() {
    let (mut track, _) = track_with(ModulatorKind::Envelope);
    let place = Place::Slot(first());
    for number in [0, 1, 2, 4] {
        track.set(place, number, Norm::HALF);
    }
    assert!(position(&track).is_some());
    track.note_on(0, 0);
    track.run(1.0);
    let attack = position(&track).unwrap();
    assert_eq!(attack.cycle(), 0, "the attack of 2.5 s goes on");
    assert_close(attack.place(), 0.4, 1e-2);
    track.run(2.0);
    let hold = position(&track).unwrap();
    assert_eq!(hold.cycle(), 1, "the hold follows the attack");
    assert_close(hold.place(), 0.2, 1e-2);
    track.modulation.end_voice(voice_index(0));
    track.run(0.5);
    assert_eq!(position(&track).unwrap().cycle(), 4);
}

#[test]
fn a_random_modulator_that_restarts_with_the_notes_counts_them() {
    let (mut track, _) = track_with(ModulatorKind::Random);
    let settings = ModulatorKind::Random.descriptor().parameters();
    let restart = settings.iter().find(|setting| setting.name() == "Restart");
    let number = restart.unwrap().number();
    for (choice, expected) in [(0, 9), (1, 0), (2, 0)] {
        track.set(Place::Slot(first()), number, Norm::for_choice(choice, 3));
        track.note_on(0, 9);
        track.tick();
        assert_eq!(position(&track).unwrap().note(), expected);
    }
}
