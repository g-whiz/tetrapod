use vave_mod::{Norm, Patch, PatchChange, Place};
use vave_seq::{
    BuiltInTuning, Command, Degree, Edit, FineOffset, Frames, Key, Level, LiveNote, Mode,
    NoteNumber, NoteSource, Pitch, Tuning, TuningOffset, UserTuningIndex,
};

use crate::stage::{Stage, note, track};

const KEY: u8 = 0;
const MODE: u8 = 1;
const RULE: u8 = 2;
const TUNING: u8 = 3;

fn choose(patch: &mut Patch, number: u8, entry: u8, count: u8) {
    let parameter = patch.parameter(Place::NoteEffects, number).unwrap();
    let value = Norm::for_choice(entry, count);
    patch.apply(&PatchChange::Base(parameter, value)).unwrap();
}

/// Plays a pitch on track 0 and returns it in tenths of a cent, or `None` when
/// no note starts.
fn play(stage: &mut Stage, pitch: Pitch) -> Option<i32> {
    let source = NoteSource::Key(1);
    let live = LiveNote::new(source, pitch, Level::FULL);
    let arrival = Frames::new(stage.arrival(0).number());
    stage.sequencer.note_on(track(0), live, arrival).unwrap();
    let [played, ..] = stage.block();
    let start = played.starts.first()?.1;
    Some(start.pitch().tenths())
}

fn degree(number: i8) -> Pitch {
    Pitch::Degree(Degree::new(number).unwrap())
}

fn fixed(number: u8) -> Pitch {
    Pitch::Note(NoteNumber::new(number).unwrap())
}

#[test]
fn degrees_count_from_the_key_above_middle_c_and_fold_into_the_range() {
    let g = Key::new(7).unwrap();
    let cases = [
        (Mode::Major, Key::C, 0, 60),
        (Mode::Major, g, 0, 67),
        (Mode::Major, g, 7, 79),
        (Mode::Major, Key::C, -1, 59),
        (Mode::Major, Key::C, -7, 48),
        (Mode::MinorPentatonic, Key::C, 4, 70),
        (Mode::Chromatic, Key::C, 63, 123),
        (Mode::Chromatic, g, 63, 118),
        (Mode::Chromatic, Key::C, -64, 8),
        (Mode::MajorPentatonic, Key::C, -64, 2),
        (Mode::MajorPentatonic, Key::C, 63, 127),
    ];
    for (mode, key, number, expected) in cases {
        let note = mode.note(Degree::new(number).unwrap(), key);
        assert_eq!(note.number(), expected, "{mode:?} {key:?} {number}");
    }
}

#[test]
fn every_degree_of_every_mode_is_a_note_of_the_mode() {
    for mode in Mode::ALL {
        for key in (0..12).map(|key| Key::new(key).unwrap()) {
            for number in -64..=63 {
                let note = mode.note(Degree::new(number).unwrap(), key).number();
                let semitone = (note + 12 - key.semitones()) % 12;
                assert!(mode.semitones().contains(&semitone));
            }
        }
    }
}

#[test]
fn the_track_overrides_the_key_and_the_mode_of_the_project() {
    let mut stage = Stage::new();
    let d = Key::new(2).unwrap();
    stage.sequencer.command(Command::Mode(d, Mode::Major));
    assert_eq!(play(&mut stage, degree(2)), Some(66_000));
    choose(&mut stage.patches[0], MODE, 3, 19);
    assert_eq!(play(&mut stage, degree(2)), Some(65_000));
    choose(&mut stage.patches[0], KEY, 1, 13);
    assert_eq!(play(&mut stage, degree(2)), Some(63_000));
}

#[test]
fn the_rule_decides_about_notes_outside_the_mode() {
    let mut stage = Stage::new();
    stage
        .sequencer
        .command(Command::Mode(Key::C, Mode::MajorPentatonic));
    let rules = [
        (0, [Some(60_000), Some(60_000), Some(64_000), Some(127_000)]),
        (1, [Some(60_000), Some(62_000), Some(67_000), Some(127_000)]),
        (2, [Some(60_000), None, None, Some(127_000)]),
    ];
    for (rule, expected) in rules {
        choose(&mut stage.patches[0], RULE, rule, 3);
        let played = [60, 61, 65, 127].map(|number| play(&mut stage, fixed(number)));
        assert_eq!(played, expected);
    }
    choose(&mut stage.patches[0], RULE, 1, 3);
    let sharp = Key::new(1).unwrap();
    stage
        .sequencer
        .command(Command::Mode(sharp, Mode::MajorPentatonic));
    assert_eq!(play(&mut stage, fixed(126)), Some(116_000));
    assert_eq!(play(&mut stage, fixed(0)), Some(1_000));
}

#[test]
fn the_tuning_comes_last_and_counts_from_the_key() {
    let mut stage = Stage::new();
    let g = Key::new(7).unwrap();
    stage.sequencer.command(Command::Mode(g, Mode::Rast));
    let tunings = [
        Tuning::EQUAL,
        BuiltInTuning::Rast.into(),
        BuiltInTuning::Bayati.into(),
        BuiltInTuning::Sikah.into(),
        BuiltInTuning::Huzam.into(),
        BuiltInTuning::Saba.into(),
    ];
    for (entry, tuning) in (0..).zip(tunings) {
        choose(&mut stage.patches[0], TUNING, entry, 10);
        for number in 0..7 {
            let note = Mode::Rast.note(Degree::new(number).unwrap(), g);
            let expected = tuning.pitch(note, FineOffset::ZERO, g);
            assert_eq!(play(&mut stage, degree(number)), Some(expected.tenths()));
        }
    }
    let mut offsets = [TuningOffset::ZERO; 12];
    offsets[0] = TuningOffset::new(-137).unwrap();
    let last = UserTuningIndex::new(3).unwrap();
    stage.edit(Edit::Tuning(last, Tuning::new(offsets)));
    choose(&mut stage.patches[0], TUNING, 9, 10);
    assert_eq!(play(&mut stage, degree(0)), Some(66_863));
}

#[test]
fn a_track_without_melodic_effects_ignores_the_mode() {
    let mut stage = Stage::new();
    let empty = PatchChange::Module(Place::NoteEffects, None);
    stage.patches[0].apply(&empty).unwrap();
    let d = Key::new(2).unwrap();
    stage
        .sequencer
        .command(Command::Mode(d, Mode::MajorPentatonic));
    assert_eq!(play(&mut stage, fixed(61)), Some(61_000));
    assert_eq!(play(&mut stage, degree(1)), Some(61_000));
}

#[test]
fn the_values_of_a_stored_note_reach_its_start() {
    let mut stage = Stage::new();
    let mut bytes = note(0, 100, 60).to_bytes();
    bytes[4] = 25_i8.to_le_bytes()[0];
    bytes[6..9].copy_from_slice(&[77, 20, 30]);
    let stored = vave_seq::Note::from_bytes(bytes).unwrap();
    stage.add_notes(0, 0, [stored]);
    stage.play(1);
    let start = stage.block()[0].starts[0].1;
    assert_eq!(start.pitch().tenths(), 60_250);
    assert_eq!(start.level(), stored.level());
    assert_eq!(start.pan(), stored.pan());
    assert_eq!(start.engine_value(), stored.engine_value());
}

#[test]
fn the_rule_drop_also_applies_to_the_notes_of_a_clip() {
    let mut stage = Stage::new();
    let pentatonic = Command::Mode(Key::C, Mode::MajorPentatonic);
    stage.sequencer.command(pentatonic);
    choose(&mut stage.patches[0], RULE, 2, 3);
    stage.add_notes(0, 0, [60, 61, 64].map(|number| note(0, 100, number)));
    stage.play(1);
    assert_eq!(stage.block()[0].numbers(), [60, 64]);
}
