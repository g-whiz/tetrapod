use core::panic::AssertUnwindSafe;
use std::panic::{catch_unwind, resume_unwind};

use vave_mod::{Norm, PatchChange};
use vave_project::Project;
use vave_seq::{Condition, Edit, Note, PassSet, RepeatLevel, Repeats, Swing, SwingGrid};

use crate::{
    compare::assert_same,
    modules::CATALOGUE,
    projects::{clip, edit, largest, note, random, set_later_values, typical},
    raw::{body_of, load, stored},
};

/// Checks that a project stays equal, and that a second save gives equal bytes.
fn round_trip(project: &Project) -> usize {
    let bytes = stored(project);
    let loaded = load(&bytes).unwrap();
    assert_same(project, &loaded);
    assert_eq!(bytes, stored(&loaded));
    body_of(&bytes).len()
}

fn round_trips(seeds: core::ops::Range<u32>) {
    for seed in seeds {
        let result = catch_unwind(AssertUnwindSafe(|| round_trip(&random(seed))));
        if let Err(panic) = result {
            println!("the project with the seed {seed} fails");
            resume_unwind(panic);
        }
    }
}

#[test]
fn random_projects_survive_a_round_trip() {
    round_trips(0..500);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_random_projects_survive_a_round_trip() {
    round_trips(500..10_500);
}

#[test]
fn an_empty_project_holds_only_its_settings() {
    assert_eq!(round_trip(&Project::new()), 15);
}

#[test]
fn micro_timing_and_repeats_survive_a_round_trip() {
    let mut project = Project::new();
    let timings = [i8::MIN, -1, 0, 1, i8::MAX];
    let levels = [RepeatLevel::Stays, RepeatLevel::Falls, RepeatLevel::Rises];
    let repeats = (1..=8).flat_map(|count| levels.map(|level| Repeats::new(count, level)));
    for (place, repeats) in (0..).zip(repeats) {
        let timing = timings[usize::from(place) % timings.len()];
        let note = note(place, 60)
            .with_micro_timing(timing)
            .with_repeats(repeats.unwrap());
        edit(&mut project, Edit::Note(clip(1, 2), note));
    }
    round_trip(&project);
}

/// The two bytes are those with which a stored note begins and ends.
#[test]
fn each_set_of_passes_survives_a_round_trip_in_a_byte_of_its_own() {
    for bits in 0..16 {
        let set = Condition::Passes(PassSet::new(bits).unwrap());
        let note = note(5, 60).with_condition(set);
        let mut project = Project::new();
        edit(&mut project, Edit::Note(clip(1, 2), note));
        round_trip(&project);
        let bytes = body_of(&stored(&project)).to_vec();
        let mut expected = Note::to_bytes(note.with_condition(Condition::Always));
        expected[10] = 0x80 | bits;
        let mut windows = bytes.windows(Note::BYTES);
        assert!(windows.any(|window| window == expected), "{bits:04b}");
    }
}

#[test]
fn a_swing_stores_only_the_notes_that_it_leaves() {
    let mut swung = Project::new();
    for number in 0..16 {
        let repeats = Repeats::new(2, RepeatLevel::Falls).unwrap();
        let note = note(number, 60 + number).with_repeats(repeats);
        edit(&mut swung, Edit::Note(clip(1, 2), note));
    }
    let before = stored(&swung);
    for amount in [60, 71] {
        let change = Edit::Swing {
            clip: clip(1, 2),
            grid: SwingGrid::Sixteenth,
            amount: Swing::new(amount).unwrap(),
        };
        edit(&mut swung, change);
    }
    let mut written = Project::new();
    for note in swung.song().clip(clip(1, 2)).notes() {
        edit(&mut written, Edit::Note(clip(1, 2), note));
    }
    assert_ne!(stored(&swung), before);
    assert_eq!(stored(&swung), stored(&written));
    assert_eq!(body_of(&stored(&swung)).len(), body_of(&before).len());
    round_trip(&swung);
}

#[test]
fn a_typical_project_survives_a_round_trip() {
    let size = round_trip(&typical());
    assert!((2_000..5_000).contains(&size), "{size}");
}

#[test]
fn the_largest_project_has_the_calculated_size() {
    let mut project = largest();
    set_later_values(&mut project, || Norm::ONE);
    assert_eq!(round_trip(&project), CATALOGUE.largest_body());
}

#[test]
fn a_loaded_patch_has_the_seed_of_the_project() {
    let project = load(&stored(&typical())).unwrap();
    for (patch, track) in project.patches().iter().zip(0..) {
        let mut expected = vave_mod::Patch::new();
        let project = project.song().seed();
        expected
            .apply(&PatchChange::Seed { project, track })
            .unwrap();
        assert_eq!(patch.seed(), expected.seed());
    }
}
