//! How the step editors show the level, the repeats, the shift, and the chance of a note.

use vave_seq::{
    Chance, Command, Condition, Edit, Level, Note, NoteLength, PassCycle, PassSet, RepeatLevel,
    Repeats,
};
use vave_ui::Button;

use crate::stage::{Stage, button, clip, white};

const STEP: u16 = 240;
/// The upper left pixel of the first step, and the rows of a note there, for the first row of
/// the drums, of the chops, and of the lowest key in a melody.
const EDITORS: [Editor; 3] = [
    Editor {
        track: 0,
        y: 25,
        height: 34,
        inset: 1,
    },
    Editor {
        track: 1,
        y: 25,
        height: 34,
        inset: 1,
    },
    Editor {
        track: 2,
        y: 51,
        height: 12,
        inset: 0,
    },
];

#[derive(Clone, Copy, Debug)]
struct Editor {
    track: u8,
    y: usize,
    height: usize,
    /// The columns between a note and the edge of its step.
    inset: usize,
}

type Picture = Vec<[u8; 2]>;

impl Editor {
    /// Returns the editor with a note on the third step, and with some others.
    fn draw(self, change: impl Fn(Note) -> Note, others: &[(u8, u16)]) -> Picture {
        self.stage(change, others).drawn_from(0)
    }

    fn stage(self, change: impl Fn(Note) -> Note, others: &[(u8, u16)]) -> Stage {
        let mut stage = Stage::new();
        let number = if self.track == 2 { 60 } else { 0 };
        let pitch = vave_seq::Pitch::Note(vave_seq::NoteNumber::new(number).unwrap());
        let note = |step, length| {
            let step = vave_seq::ClipStep::new(step).unwrap();
            Note::new(step, NoteLength::new(length).unwrap(), pitch)
        };
        let id = clip(self.track, 0);
        let mut put = |note| stage.session.edit(&Edit::Note(id, note)).unwrap();
        put(change(note(2, STEP)));
        for (step, length) in others {
            put(note(*step, *length));
        }
        stage.open(self.track, 0);
        stage
    }

    /// Returns the brightness of the note in a column, counted from the left of the third step.
    fn shade(self, picture: &Picture, column: usize) -> u32 {
        brightness(picture[(self.y + 4) * 240 + 55 + column])
    }

    /// Returns the numbers of the columns of the third step that a colour fills in a row, which
    /// counts from the bottom of the row of the editor.
    fn columns(self, picture: &Picture, above: usize, least: u32) -> Vec<usize> {
        let row = (self.y + self.height - 1 - above) * 240 + 55;
        let is_bright = |column: &usize| brightness(picture[row + column]) >= least;
        (0..11).filter(is_bright).collect()
    }
}

pub(crate) fn brightness(pixel: [u8; 2]) -> u32 {
    let pixel = u32::from(u16::from_be_bytes(pixel));
    (pixel >> 11) + (pixel >> 6 & 0x1f) + (pixel & 0x1f)
}

fn long(note: Note, steps: u16) -> Note {
    note.with_length(NoteLength::new(steps * STEP).unwrap())
}

fn roll(note: Note, count: u8, level: RepeatLevel) -> Note {
    note.with_repeats(Repeats::new(count, level).unwrap())
}

#[test]
fn a_louder_note_is_brighter_and_as_tall() {
    for editor in EDITORS {
        let of = |level| {
            let level = Level::new(level).unwrap();
            editor.draw(|note| note.with_level(level), &[])
        };
        let (quiet, middle, loud) = (of(10), of(60), of(128));
        let shades = [&quiet, &middle, &loud].map(|picture| editor.shade(picture, 5));
        assert!(shades.is_sorted_by(|a, b| a < b), "{editor:?}: {shades:?}");
        for (row, above) in (0..editor.height)
            .map(|row| (editor.y + row) * 240 + 60)
            .zip(0..)
        {
            let is_note = |picture: &Picture| picture[row] == picture[editor.y * 240 + 960 + 60];
            assert_eq!(is_note(&quiet), is_note(&loud), "{editor:?}, row {above}");
        }
    }
}

#[test]
fn the_shades_of_the_repeats_show_their_levels() {
    for editor in EDITORS {
        let shades = |level| {
            let picture = editor.draw(|note| roll(long(note, 4), 4, level), &[]);
            [5, 17, 33, 45].map(|column| editor.shade(&picture, column))
        };
        let (falls, rises) = (shades(RepeatLevel::Falls), shades(RepeatLevel::Rises));
        assert!(falls.is_sorted_by(|a, b| a > b), "{editor:?}: {falls:?}");
        assert!(rises.is_sorted_by(|a, b| a < b), "{editor:?}: {rises:?}");
        let stays = shades(RepeatLevel::Stays);
        assert!(
            stays.iter().all(|shade| *shade == falls[0]),
            "{editor:?}: {stays:?}"
        );
    }
}

#[test]
fn a_dot_on_a_line_shows_how_early_or_late_a_note_is() {
    for editor in EDITORS {
        let of = |timing| {
            let picture = editor.draw(|note| note.with_micro_timing(timing), &[]);
            let line = editor.columns(&picture, 1, 30);
            (editor.columns(&picture, 2, 80), line.len())
        };
        assert_eq!(of(0), (vec![], 0), "{editor:?}");
        assert_eq!(of(64), (vec![7, 8, 9], 11), "{editor:?}");
        assert_eq!(of(-64), (vec![2, 3, 4], 11), "{editor:?}");
    }
}

#[test]
fn a_chance_below_100_cuts_the_upper_right_corner() {
    for editor in EDITORS {
        let of = |chance| {
            let chance = Chance::new(chance).unwrap();
            let picture = editor.draw(|note| note.with_chance(chance), &[]);
            let top = editor.height - 1 - editor.inset;
            [0, 1].map(|down| editor.columns(&picture, top - down, 30).len())
        };
        let width = 11 - 2 * editor.inset;
        assert_eq!(of(100), [width; 2], "{editor:?}");
        assert_eq!(of(99), [width - 6, width - 5], "{editor:?}");
        assert_eq!(of(1), of(99), "the amount does not show");
    }
}

#[test]
fn the_grid_has_no_mark_of_a_condition() {
    for editor in EDITORS {
        let of = |condition| editor.draw(|note| note.with_condition(condition), &[]);
        let plain = of(Condition::Always);
        let set = Condition::Passes(PassSet::new(0b0101).unwrap());
        for condition in [set, Condition::Fill, Condition::FirstPass] {
            assert!(of(condition) == plain, "{editor:?}: {condition:?}");
        }
    }
}

#[test]
fn a_note_that_plays_in_no_pass_is_darker_than_the_quietest_one() {
    let repeats = Repeats::new(4, RepeatLevel::Rises).unwrap();
    for editor in EDITORS {
        let shade = |note: &dyn Fn(Note) -> Note| {
            let picture = editor.draw(note, &[]);
            editor.shade(&picture, 5)
        };
        let silent = Condition::Passes(PassSet::new(0b0000).unwrap());
        let quietest = shade(&|note| note.with_level(Level::new(0).unwrap()));
        let plain = shade(&|note| note.with_condition(silent));
        let roll = shade(&|note| note.with_condition(silent).with_repeats(repeats));
        assert!(plain < quietest, "{editor:?}: {plain} {quietest}");
        assert_eq!(plain, roll, "{editor:?}");
    }
}

/// The song has 120 BPM, so a step takes 125 ms and a pass 2 s.
#[test]
fn a_note_on_the_played_step_turns_white_only_if_it_plays() {
    let set = Condition::Passes(PassSet::new(0b0110).unwrap());
    let cycle = Condition::Cycle(PassCycle::new(5, 5).unwrap());
    for editor in &EDITORS[..2] {
        for (condition, expected) in [
            (Condition::Always, [true; 5]),
            (set, [false, true, true, false, false]),
            (Condition::FirstPass, [true, false, false, false, false]),
            (cycle, [false, false, false, false, true]),
            (Condition::Fill, [false; 5]),
        ] {
            let mut stage = editor.stage(|note| note.with_condition(condition), &[]);
            stage.tap(button(Button::Home));
            stage.tap(white(4 * editor.track));
            stage.play(20);
            stage.open(editor.track, 0);
            stage.play_without_advance(290);
            let mut whites = Vec::new();
            for _ in 0..5 {
                stage.draw();
                assert_eq!(stage.drawn_from(0), stage.display);
                whites.push(editor.shade(&stage.display, 5) > 75);
                stage.play_without_advance(2_000);
            }
            assert_eq!(whites, expected, "{editor:?}: {condition:?}");
        }
        let mut stage = editor.stage(|note| note.with_condition(Condition::Fill), &[]);
        stage.tap(button(Button::Home));
        stage.tap(white(4 * editor.track));
        stage.play(20);
        stage.open(editor.track, 0);
        stage.play_without_advance(290);
        stage.session.command(Command::PressFill);
        assert!(editor.shade(&stage.drawn_from(0), 5) > 75, "{editor:?}");
    }
}

#[test]
fn the_next_note_of_a_row_ends_a_longer_one() {
    for editor in EDITORS {
        let change = |note| roll(long(note, 4), 4, RepeatLevel::Stays);
        let alone = editor.draw(change, &[]);
        let ended = editor.draw(change, &[(4, STEP)]);
        let full = editor.shade(&alone, 5);
        assert_eq!(editor.shade(&ended, 17), full, "{editor:?}");
        assert_eq!(editor.shade(&alone, 45), full);
        assert!(
            editor.shade(&ended, 45) < full,
            "{editor:?}: the third and fourth repeat"
        );
    }
}

#[test]
fn only_a_line_shows_the_length_of_a_single_drum_hit_or_chop_in_shot_mode() {
    for editor in EDITORS {
        let picture = editor.draw(|note| long(note, 2), &[]);
        let (first, second) = (editor.shade(&picture, 5), editor.shade(&picture, 17));
        let empty = editor.shade(&editor.draw(|note| note, &[]), 17);
        if editor.track < 2 {
            assert_eq!(second, empty, "the note does not end the sound");
            let edge = brightness(picture[(editor.y + 1) * 240 + 55 + 17]);
            assert!(empty < edge && edge < first, "{edge}");
        } else {
            assert_eq!(second, first, "{editor:?}");
        }
    }
}

#[test]
fn a_roll_goes_on_from_one_page_to_the_next() {
    for editor in EDITORS {
        let change = |note| roll(long(note, 16), 8, RepeatLevel::Falls);
        let mut stage = editor.stage(change, &[(40, STEP)]);
        let last_repeat = |stage: &Stage| {
            let picture = stage.drawn_from(0);
            brightness(picture[(editor.y + 4) * 240 + 31 + 5])
        };
        stage.turn(vave_ui::Knob::Presets, 1);
        let quietest = last_repeat(&stage);
        let first_page = editor.draw(change, &[]);
        assert!(quietest < editor.shade(&first_page, 5), "{editor:?}");
        assert!(quietest > editor.shade(&editor.draw(|note| note, &[]), 17));
    }
}

#[test]
fn a_short_note_shows_as_many_repeats_as_have_room() {
    for (editor, expected) in EDITORS.into_iter().zip([5, 5, 6]) {
        let change = |note| roll(note, 8, RepeatLevel::Stays).with_level(Level::FULL);
        let picture = editor.draw(change, &[]);
        let start = (editor.y + 4) * 240 + 55 + editor.inset;
        let shades = picture[start..start + 11 - 2 * editor.inset].iter();
        let brightest = shades.clone().map(|pixel| brightness(*pixel)).max();
        let bright = shades.map(|pixel| Some(brightness(*pixel)) == brightest);
        let bright: Vec<_> = bright.collect();
        let stripes = bright.chunk_by(|a, b| a == b).filter(|run| run[0]);
        assert_eq!(stripes.count(), expected, "{editor:?}: {bright:?}");
    }
}
