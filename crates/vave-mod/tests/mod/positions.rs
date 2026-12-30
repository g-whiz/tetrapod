//! The positions of the modulators, and the curves that a screen draws from them.

use vave_mod::{
    Amount, ModulatorCurve, ModulatorKind, ModulatorPosition, Norm, ParameterIndex, PatchChange,
    Place, SLOT_PARAMETERS, Scope, SlotIndex, StepIndex,
};

use crate::setup::{FIRST_VOICE_PARAMETER, Track, assert_close, slot, voice_index};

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
fn track_with(kind: ModulatorKind, scope: Scope) -> (Track, ParameterIndex) {
    let mut track = Track::new();
    let place = track.set_slot(0, kind, scope);
    let number = match scope {
        Scope::Track => 0,
        Scope::Voice => FIRST_VOICE_PARAMETER,
    };
    let probe = track.probe(slot(0), number);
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
            let (mut track, probe) = track_with(kind, Scope::Track);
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
fn an_envelope_has_the_position_of_the_last_voice_that_sounds() {
    let (mut track, _) = track_with(ModulatorKind::Envelope, Scope::Voice);
    let place = Place::Slot(first());
    for number in [0, 1, 2, 4] {
        track.set(place, number, Norm::HALF);
    }
    assert_eq!(position(&track), None);
    track.note_on(0, 0);
    track.run(1.0);
    let of_first = position(&track).unwrap();
    assert_eq!(of_first.cycle(), 0, "the attack of 2.5 s goes on");
    assert_close(of_first.place(), 0.4, 1e-2);
    track.note_on(1, 1);
    track.run(0.5);
    assert_close(position(&track).unwrap().place(), 0.2, 1e-2);
    track.run(2.5);
    let of_second = position(&track).unwrap();
    assert_eq!(of_second.cycle(), 1, "the hold follows the attack");
    assert_close(of_second.place(), 0.2, 1e-2);
    track.modulation.end_voice(voice_index(1));
    track.modulation.end_voice(voice_index(0));
    assert_eq!(position(&track), None);
}

#[test]
fn the_newest_value_is_that_of_the_last_voice_until_it_ends() {
    let (mut track, probe) = track_with(ModulatorKind::Envelope, Scope::Voice);
    for number in [0, 1, 2, 4] {
        track.set(Place::Slot(first()), number, Norm::HALF);
    }
    let value = |track: &Track| track.modulation.newest_value(probe).to_bits();
    let of_voice = |track: &Track, voice| {
        track
            .modulation
            .voice_value(probe, voice_index(voice))
            .to_bits()
    };
    let at_rest = value(&track);
    track.note_on(0, 0);
    track.run(1.0);
    assert_eq!(value(&track), of_voice(&track, 0));
    track.note_on(1, 1);
    track.run(0.5);
    assert_eq!(value(&track), of_voice(&track, 1));
    assert_ne!(value(&track), of_voice(&track, 0));
    track.modulation.end_voice(voice_index(1));
    track.tick();
    assert_eq!(
        value(&track),
        at_rest,
        "the older voice does not take its place"
    );
}

#[test]
fn a_random_modulator_that_restarts_with_the_notes_counts_them() {
    let (mut track, _) = track_with(ModulatorKind::Random, Scope::Track);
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
