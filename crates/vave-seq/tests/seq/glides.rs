use vave_seq::{Command, NoteSource, NoteStart, PreviousNote};

use crate::stage::{Played, Stage, note, track};

fn from(start: &NoteStart) -> Option<(i32, PreviousNote)> {
    let glide = start.glide()?;
    Some((glide.from().tenths() / 1000, glide.previous()))
}

/// Returns the number of each note and where it glides from, by its number.
fn glides(played: &Played) -> Vec<(i32, Option<(i32, PreviousNote)>)> {
    let mut glides: Vec<_> = played
        .starts
        .iter()
        .map(|(_, start)| (start.pitch().tenths() / 1000, from(start)))
        .collect();
    glides.sort_by_key(|(number, _)| *number);
    glides
}

fn chord(stage: &mut Stage, numbers: &[u8]) -> Vec<(i32, Option<(i32, PreviousNote)>)> {
    for number in numbers {
        let source = NoteSource::Key(*number);
        stage.press(0, source, *number, 0).unwrap();
    }
    for number in numbers {
        stage.release(NoteSource::Key(*number), 100).unwrap();
    }
    glides(&stage.block()[0])
}

#[test]
fn a_single_note_glides_from_the_one_before() {
    use PreviousNote::{Connected, Ended};
    let mut stage = Stage::new();
    let (a, b) = (NoteSource::Key(1), NoteSource::Key(2));
    stage.press(0, a, 60, 0).unwrap();
    stage.press(0, b, 64, 20).unwrap();
    stage.release(a, 30).unwrap();
    stage.release(b, 40).unwrap();
    stage.press(0, a, 67, 40).unwrap();
    stage.release(a, 50).unwrap();
    stage.press(0, b, 72, 51).unwrap();
    let expected = [
        (60, None),
        (64, Some((60, Connected))),
        (67, Some((64, Connected))),
        (72, Some((67, Ended))),
    ];
    assert_eq!(glides(&stage.block()[0]), expected);
}

#[test]
fn a_chord_glides_note_by_note_and_the_rest_from_the_highest() {
    let mut stage = Stage::new();
    let ended = |number| Some((number, PreviousNote::Ended));
    assert_eq!(
        chord(&mut stage, &[67, 60, 64]),
        [(60, None), (64, None), (67, None)]
    );
    assert_eq!(
        chord(&mut stage, &[77, 62, 65, 69, 74]),
        [
            (62, ended(60)),
            (65, ended(64)),
            (69, ended(67)),
            (74, ended(67)),
            (77, ended(67)),
        ]
    );
    assert_eq!(chord(&mut stage, &[50]), [(50, ended(62))]);
    assert_eq!(
        chord(&mut stage, &[40, 41]),
        [(40, ended(50)), (41, ended(50))]
    );
}

#[test]
fn the_first_note_after_a_start_or_a_release_of_all_has_no_glide() {
    let mut stage = Stage::new();
    let ended = |number| Some((number, PreviousNote::Ended));
    stage.add_notes(0, 0, [note(0, 50, 30)]);
    chord(&mut stage, &[60]);
    stage.play(1);
    assert_eq!(glides(&stage.block()[0]), [(30, None)]);
    assert_eq!(
        chord(&mut stage, &[61]),
        [(61, Some((30, PreviousNote::Connected)))]
    );
    stage.sequencer.release_all(track(1));
    assert_eq!(chord(&mut stage, &[62]), [(62, ended(61))]);
    stage.sequencer.release_all(track(0));
    assert_eq!(chord(&mut stage, &[63]), [(63, None)]);
    stage.sequencer.command(Command::Stop);
    assert_eq!(chord(&mut stage, &[64]), [(64, ended(63))]);
    stage.sequencer.reset();
    assert_eq!(chord(&mut stage, &[65]), [(65, None)]);
}

#[test]
fn a_note_that_never_started_is_not_remembered() {
    let mut stage = Stage::new();
    chord(&mut stage, &[60]);
    let source = NoteSource::Key(1);
    stage.press(0, source, 70, 5).unwrap();
    stage.press(0, source, 80, 5).unwrap();
    stage.press(0, NoteSource::Key(2), 81, 9).unwrap();
    let expected = [
        (80, Some((60, PreviousNote::Ended))),
        (81, Some((80, PreviousNote::Connected))),
    ];
    assert_eq!(glides(&stage.block()[0]), expected);
}

#[test]
fn a_glide_goes_on_across_a_clip_change() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 3_840, 40)]);
    stage.add_notes(0, 1, [note(0, 100, 50)]);
    stage.play(1);
    stage.block();
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(700);
    assert_eq!(glides(&played), [(50, Some((40, PreviousNote::Connected)))]);
}
