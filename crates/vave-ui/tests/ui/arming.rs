//! An armed track, which the keys play on the overview.

use vave_seq::{ClipIndex, Command, Launch, RecordStatus};
use vave_ui::{Button, Control, Knob, Screen};

use crate::stage::{Stage, black, button, clip, track, white};

const REC: Control = Control::Button(Button::Rec);
const HOME: Control = Control::Button(Button::Home);
/// The lowest notes of the keys of the two synthesizers.
const BASS: u8 = 29;
const PADS: u8 = 53;
/// The number of the first note of the white keys, and of the black ones, counted from the
/// lowest key.
const WHITE: [u8; 16] = [0, 2, 4, 6, 7, 9, 11, 12, 14, 16, 18, 19, 21, 23, 24, 26];
const BLACK: [u8; 11] = [1, 3, 5, 8, 10, 13, 15, 17, 20, 22, 25];
/// The left column and the upper row of the white mark of an armed track, near its corner.
const MARKS: [(usize, usize); 4] = [(12, 9), (130, 9), (12, 117), (130, 117)];

fn keys() -> impl Iterator<Item = Control> {
    (0..16).map(white).chain((0..11).map(black))
}

/// Returns a device on whose overview this track is highlighted and armed.
fn armed(on: i8) -> Stage {
    let mut stage = Stage::with_demo();
    arm(&mut stage, on);
    stage
}

/// Highlights a track, counted from the first one, and presses REC.
fn arm(stage: &mut Stage, on: i8) {
    stage.turn(Knob::Select, -3);
    stage.turn(Knob::Select, on);
    stage.tap(REC);
}

/// Returns the track that a key plays, or `None` if it launches a clip.
fn played(stage: &Stage) -> Option<u8> {
    let mut stage = stage.fork();
    stage.press(white(0));
    let launches = stage.session.is_running();
    let starts = stage.starts_within(10);
    (!launches).then(|| starts[0].0)
}

/// Returns the tracks with the white mark.
fn marked(stage: &Stage) -> Vec<usize> {
    let picture = stage.drawn_from(0);
    let white = 0xef7d_u16.to_be_bytes();
    let is_marked = |(x, y): (usize, usize)| picture[y * 240 + x + 4] == white;
    (0..4).filter(|on| is_marked(MARKS[*on])).collect()
}

/// Returns whether the icon of a track is dark, and whether it has the colour of the track.
fn icon_colours(stage: &Stage, on: usize) -> (bool, bool) {
    const TRACKS: [u16; 4] = [0xda69, 0x4536, 0x76d9, 0xbcde];
    let picture = stage.drawn_from(0);
    let (left, top) = MARKS[on];
    let has = |colour: u16| {
        let mut rows = (top + 4..top + 16).map(|y| &picture[y * 240 + left + 3..][..16]);
        rows.any(|row| row.contains(&colour.to_be_bytes()))
    };
    let ink = 0x0862;
    (has(ink), has(TRACKS[on]))
}

/// Returns whether REC is lit at the start and in the second half of a beat of 364 ms while the
/// song is stopped.
fn rec_light(stage: &Stage) -> (bool, bool) {
    let mut stage = stage.fork();
    stage.session.command(Command::Stop);
    stage.play(5);
    let mut at = |now| {
        stage.now = now;
        stage.is_lit(REC)
    };
    (at(3_630), at(3_630 + 250))
}

const SOLID: (bool, bool) = (true, true);
const BEAT: (bool, bool) = (true, false);

fn status(stage: &Stage) -> String {
    format!("{:?}", stage.session.status(&stage.patches))
}

#[test]
fn rec_arms_the_highlighted_track_moves_to_another_one_and_ends() {
    let mut stage = Stage::with_demo();
    assert_eq!((played(&stage), marked(&stage)), (None, vec![]));
    assert_eq!(rec_light(&stage), SOLID);
    for (detents, on) in [(0, 0), (1, 1), (2, 3), (-1, 2)] {
        stage.turn(Knob::Select, detents);
        stage.tap(REC);
        assert_eq!(played(&stage), Some(on), "track {on}");
        assert_eq!(marked(&stage), [usize::from(on)]);
        assert_eq!(rec_light(&stage), BEAT);
    }
    stage.tap(REC);
    assert_eq!((played(&stage), marked(&stage)), (None, vec![]));
    assert_eq!(rec_light(&stage), SOLID);
}

#[test]
fn the_icon_of_the_armed_track_is_dark_on_its_mark() {
    for on in 0..4_i8 {
        let stage = armed(on);
        for other in 0..4 {
            let is_armed = other == usize::from(on.unsigned_abs());
            assert_eq!(
                icon_colours(&stage, other),
                (is_armed, !is_armed),
                "{other}"
            );
        }
    }
}

#[test]
fn a_turn_of_select_leaves_the_armed_track() {
    let mut stage = armed(0);
    for on in 1..4 {
        stage.turn(Knob::Select, 1);
        assert_eq!((played(&stage), marked(&stage)), (Some(0), vec![0]));
        assert_eq!(rec_light(&stage), BEAT);
        let mut opened = stage.fork();
        opened.tap(button(Button::Edit));
        opened.press(white(0));
        assert_eq!(opened.starts_within(10)[0].0, on, "EDIT opens this one");
    }
}

#[test]
fn every_key_plays_the_armed_track_as_on_its_first_screen() {
    for on in 0..4 {
        let mut stage = armed(on);
        let mut first = Stage::with_demo();
        first.turn(Knob::Select, on);
        first.tap(button(Button::Edit));
        for key in keys() {
            let before = status(&stage);
            for stage in [&mut stage, &mut first] {
                stage.press(key);
            }
            let heard = stage.starts_within(10);
            assert_eq!(heard, first.starts_within(10), "track {on}, {key:?}");
            assert_eq!(stage.lit_keys(), first.lit_keys(), "track {on}, {key:?}");
            assert_eq!(stage.sounding(), heard, "it sounds until the key goes up");
            for stage in [&mut stage, &mut first] {
                stage.release(key);
                stage.play(10);
            }
            assert_eq!(stage.sounding(), []);
            assert_eq!(stage.interface.screen(), Screen::Overview);
            assert_eq!(status(&stage), before, "nothing is launched");
        }
    }
}

#[test]
fn the_layouts_are_the_kit_the_chops_and_a_piano() {
    let heard = |on: i8, key: Control| {
        let mut stage = armed(on);
        stage.press(key);
        let starts = stage.starts_within(10);
        starts.first().map(|(_, number)| *number)
    };
    for key in 0..16 {
        assert_eq!(heard(0, white(key)), (key < 8).then_some(key));
        assert_eq!(heard(1, white(key)), Some(key));
        let number = WHITE[usize::from(key)];
        assert_eq!(heard(2, white(key)), Some(BASS + number));
        assert_eq!(heard(3, white(key)), Some(PADS + number));
    }
    for key in 0..11 {
        assert_eq!(heard(0, black(key)), None);
        assert_eq!(heard(1, black(key)), None);
        assert_eq!(heard(2, black(key)), Some(BASS + BLACK[usize::from(key)]));
    }
}

#[test]
fn the_octave_buttons_move_an_armed_synthesizer_only() {
    let octaves = |stage: &Stage| {
        let lit = |name| stage.is_lit(button(name));
        (lit(Button::OctaveDown), lit(Button::OctaveUp))
    };
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 3);
    assert_eq!(octaves(&stage), (false, false), "nothing is armed");
    stage.tap(REC);
    stage.turn(Knob::Select, -3);
    assert_eq!(octaves(&stage), (true, true), "the highlight is on the kit");
    let mut lowest = PADS;
    for _ in 0..3 {
        stage.tap(button(Button::OctaveUp));
        lowest += 12;
        stage.press(white(0));
        assert_eq!(stage.starts_within(10), [(3, lowest)]);
        stage.release(white(0));
    }
    assert_eq!(octaves(&stage), (true, false));
    stage.press(white(0));
    stage.tap(button(Button::OctaveDown));
    stage.release(white(0));
    stage.play(10);
    assert_eq!(stage.sounding(), [], "a note ends after a shift");
    for on in [0, 1] {
        assert_eq!(octaves(&armed(on)), (false, false), "track {on}");
    }
    stage.turn(Knob::Select, 3);
    stage.tap(REC);
    assert_eq!(octaves(&stage), (false, false), "nothing is armed again");
}

#[test]
fn clips_play_on_and_play_works() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(50);
    arm(&mut stage, 3);
    let clip_of = |stage: &Stage, on| stage.session.status(&stage.patches).track(track(on)).clip();
    for key in keys() {
        stage.press(key);
        stage.play(20);
        stage.release(key);
    }
    for on in 0..4 {
        let first = Some(clip(on, 0).clip());
        assert_eq!(clip_of(&stage, on), first, "track {on} plays its clip");
        let waiting = stage.session.status(&stage.patches).track(track(on));
        assert_eq!(waiting.waiting(), Launch::Keep);
    }
    assert!(stage.session.is_running());
    stage.tap(button(Button::Play));
    assert!(!stage.session.is_running());
    stage.tap(button(Button::Play));
    assert!(stage.session.is_running());
    assert_eq!(marked(&stage), [3]);
}

#[test]
fn home_only_ends_the_arming_and_then_works_as_before() {
    for has_projects in [false, true] {
        let mut stage = if has_projects {
            Stage::with_projects()
        } else {
            Stage::with_demo()
        };
        arm(&mut stage, 2);
        stage.turn(Knob::Select, -1);
        assert!(stage.is_lit(HOME));
        stage.tap(HOME);
        assert_eq!(stage.interface.screen(), Screen::Overview);
        assert_eq!((played(&stage), marked(&stage)), (None, vec![]));
        assert_eq!(stage.is_lit(HOME), has_projects);
        stage.tap(HOME);
        let opens_the_list = stage.interface.screen() == Screen::Projects;
        assert_eq!(opens_the_list, has_projects);
    }
}

#[test]
fn glo_with_home_leaves_the_track_armed() {
    let mut stage = armed(2);
    stage.chord(button(Button::Glo), HOME);
    assert_eq!(played(&stage), Some(2));
    stage.tap(button(Button::Edit));
    stage.chord(button(Button::Glo), HOME);
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!(played(&stage), Some(2));
}

#[test]
fn a_track_stays_armed_while_another_screen_is_open_and_its_keys_do_not_play_it() {
    type Way = (Screen, fn(&mut Stage));
    let ways: [Way; 3] = [
        (Screen::Track, |stage| stage.tap(button(Button::Edit))),
        (Screen::Steps, |stage| {
            stage.chord(button(Button::Seq), button(Button::Edit));
        }),
        (Screen::Sound, |stage| stage.tap(button(Button::Env))),
    ];
    for (screen, way) in ways {
        let mut stage = armed(3);
        stage.turn(Knob::Select, -3);
        way(&mut stage);
        assert_eq!(stage.interface.screen(), screen);
        assert_eq!(rec_light(&stage), (true, true), "{screen:?}");
        stage.press(white(0));
        assert_eq!(stage.starts_within(10), [(0, 0)], "{screen:?}");
        stage.release(white(0));
        while stage.interface.screen() != Screen::Overview {
            stage.tap(HOME);
        }
        assert_eq!((played(&stage), marked(&stage)), (Some(3), vec![3]));
    }
}

#[test]
fn rec_on_another_screen_begins_a_take_and_leaves_the_track_armed() {
    let mut stage = armed(3);
    stage.turn(Knob::Select, -3);
    stage.tap(button(Button::Edit));
    stage.tap(REC);
    let recording = stage.session.status(&stage.patches).recording();
    assert_eq!(recording, RecordStatus::Waiting(track(0)));
    stage.tap(REC);
    let recording = stage.session.status(&stage.patches).recording();
    assert_eq!(recording, RecordStatus::Off);
    stage.tap(HOME);
    assert_eq!((played(&stage), marked(&stage)), (Some(3), vec![3]));
}

#[test]
fn a_track_stays_armed_on_the_mixer() {
    let mut stage = Stage::with_demo();
    stage.tap(black(1));
    assert_eq!(rec_light(&stage), (false, false));
    stage.press(black(0));
    stage.tap(REC);
    assert_eq!(marked(&stage), [0]);
    stage.wait(400);
    stage.release(black(0));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.tap(white(0));
    assert_eq!(stage.lit_keys().0, [0], "the key mutes the track");
    assert_eq!(stage.starts_within(10), []);
    stage.tap(black(0));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!((played(&stage), marked(&stage)), (Some(0), vec![0]));
}

#[test]
fn a_held_note_ends_when_the_keys_change_what_they_play() {
    type Way = (&'static str, fn(&mut Stage));
    let ways: [Way; 7] = [
        ("REC on the same track", |stage| stage.tap(REC)),
        ("REC on another track", |stage| {
            stage.turn(Knob::Select, -1);
            stage.tap(REC);
        }),
        ("HOME", |stage| stage.tap(HOME)),
        ("EDIT", |stage| stage.tap(button(Button::Edit))),
        ("SEQ", |stage| {
            stage.chord(button(Button::Seq), button(Button::Edit));
        }),
        ("ENV", |stage| stage.tap(button(Button::Env))),
        ("EDIT with another track", |stage| {
            stage.turn(Knob::Select, -2);
            stage.tap(button(Button::Edit));
        }),
    ];
    for (name, way) in ways {
        let mut stage = armed(3);
        stage.press(white(2));
        stage.press(black(4));
        stage.play(10);
        assert_eq!(stage.sounding().len(), 2);
        assert!(stage.is_lit(button(Button::Edit)), "EDIT works with a note");
        way(&mut stage);
        stage.play(10);
        assert_eq!(stage.sounding(), [], "{name}");
        let screen = stage.interface.screen();
        let before = status(&stage);
        stage.release(white(2));
        stage.release(black(4));
        assert_eq!(stage.interface.screen(), screen, "{name}");
        assert_eq!(status(&stage), before, "{name}");
        stage.press(white(2));
        stage.release(white(2));
        stage.session.command(Command::Stop);
        stage.play(300);
        assert_eq!(stage.sounding(), [], "{name}");
    }
}

#[test]
fn a_note_from_another_screen_ends_when_the_armed_track_takes_the_keys() {
    let mut stage = armed(3);
    stage.tap(button(Button::Edit));
    stage.press(white(2));
    stage.play(10);
    assert_eq!(stage.sounding(), [(3, PADS + WHITE[2])]);
    stage.tap(HOME);
    stage.play(10);
    assert_eq!(stage.sounding(), [], "HOME leads to the overview");

    let mut stage = armed(3);
    stage.tap(button(Button::Edit));
    stage.press(white(2));
    stage.press(HOME);
    stage.play(400);
    assert_eq!(stage.interface.screen(), Screen::Overview);
    stage.play(10);
    assert_eq!(stage.sounding(), [], "HOME is held");

    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 3);
    stage.tap(button(Button::Edit));
    stage.press(white(2));
    stage.tap(HOME);
    stage.play(10);
    assert_eq!(stage.sounding().len(), 1, "without an armed track");
    stage.tap(REC);
    stage.play(10);
    assert_eq!(stage.sounding(), [], "REC arms the track");
}

#[test]
fn a_note_from_the_step_editor_ends_when_the_armed_track_takes_the_keys() {
    type Way = (&'static str, bool, fn(&mut Stage));
    let ways: [Way; 3] = [
        ("HOME is tapped", true, |stage| stage.tap(HOME)),
        ("HOME is held", true, |stage| {
            stage.press(HOME);
            stage.play(400);
        }),
        ("REC arms the track", false, |stage| {
            stage.tap(HOME);
            stage.play(10);
            assert_eq!(stage.sounding().len(), 1, "without an armed track");
            stage.tap(REC);
        }),
    ];
    for (name, is_armed, way) in ways {
        let mut stage = Stage::with_demo();
        stage.turn(Knob::Select, 3);
        if is_armed {
            stage.tap(REC);
        }
        stage.chord(button(Button::Seq), button(Button::Edit));
        stage.press(white(2));
        stage.play(10);
        assert_eq!(stage.sounding(), [(3, PADS + WHITE[2])], "{name}");
        way(&mut stage);
        stage.play(10);
        assert_eq!(stage.interface.screen(), Screen::Overview, "{name}");
        assert_eq!(stage.sounding(), [], "{name}");
    }
}

#[test]
fn a_note_ends_when_a_peek_ends_during_a_request_for_a_project() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.turn(Knob::One, -1);
    stage.tap(black(1));
    stage.press(black(0));
    stage.tap(REC);
    stage.press(white(2));
    stage.play(400);
    assert_eq!(stage.sounding(), [(0, 2)]);
    stage.tap(button(Button::Save));
    assert!(stage.interface.project_request().is_some());
    stage.release(black(0));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.play(10);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn a_key_that_was_down_before_rec_plays_only_after_another_press() {
    let mut stage = Stage::with_demo();
    stage.tap(white(0));
    stage.press(black(10));
    stage.tap(REC);
    assert_eq!(stage.starts_within(5).len(), 2, "only the clip starts");
    stage.release(black(10));
    stage.press(white(7));
    assert!(stage.starts_within(10).contains(&(0, 7)));
    stage.release(white(7));
    assert_eq!(played_clip(&stage, 0), Some(0), "the clip plays on");
}

fn played_clip(stage: &Stage, on: u8) -> Option<u8> {
    let status = stage.session.status(&stage.patches).track(track(on));
    status.position().and(status.clip()).map(ClipIndex::number)
}

#[test]
fn a_key_selects_its_hit_on_the_armed_track_only() {
    let mut stage = armed(0);
    stage.turn(Knob::Select, 1);
    stage.tap(white(5));
    stage.turn(Knob::Select, -1);
    stage.tap(button(Button::Edit));
    let mut chosen = Stage::with_demo();
    chosen.tap(button(Button::Edit));
    chosen.turn(Knob::Select, 5);
    assert_eq!(stage.drawn_from(0), chosen.drawn_from(0));
    let mut stage = armed(0);
    stage.turn(Knob::Select, 1);
    stage.tap(white(5));
    stage.tap(button(Button::Edit));
    let mut chosen = Stage::with_demo();
    chosen.turn(Knob::Select, 1);
    chosen.tap(button(Button::Edit));
    assert_eq!(stage.drawn_from(0), chosen.drawn_from(0));
}

#[test]
fn arming_changes_no_project_and_has_no_undo() {
    let mut stage = Stage::with_projects();
    arm(&mut stage, 2);
    stage.tap(white(3));
    stage.tap(button(Button::OctaveUp));
    assert!(!stage.is_lit(button(Button::Save)), "nothing to save");
    stage.press(button(Button::Glo));
    assert!(!stage.is_lit(button(Button::OctaveDown)), "nothing to undo");
}

#[test]
fn no_track_is_armed_in_a_project_that_opens() {
    let mut stage = Stage::with_projects();
    stage.tap(black(1));
    stage.press(black(0));
    stage.tap(REC);
    stage.wait(400);
    stage.release(black(0));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
    stage.tap(black(0));
    assert_eq!(marked(&stage), [0]);
    stage.tap(HOME);
    stage.tap(HOME);
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Sel));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!((marked(&stage), rec_light(&stage)), (vec![], SOLID));
}

#[test]
fn the_picture_follows_every_change_of_the_armed_track() {
    let mut stage = Stage::with_demo();
    stage.draw();
    let steps: [fn(&mut Stage); 5] = [
        |stage| stage.tap(REC),
        |stage| stage.turn(Knob::Select, 2),
        |stage| stage.tap(REC),
        |stage| stage.press(white(3)),
        |stage| stage.tap(HOME),
    ];
    for step in steps {
        step(&mut stage);
        stage.draw();
        assert_eq!(stage.drawn_from(0), stage.display);
    }
}

#[test]
fn no_note_stays_and_no_key_leaves_the_overview_under_random_events() {
    const BUTTONS: [Button; 12] = [
        Button::Rec,
        Button::Rec,
        Button::Rec,
        Button::Home,
        Button::Edit,
        Button::Seq,
        Button::Env,
        Button::Play,
        Button::Glo,
        Button::OctaveDown,
        Button::OctaveUp,
        Button::Sel,
    ];
    let controls: Vec<Control> = keys().chain(BUTTONS.map(button)).collect();
    let mut armed_presses = 0;
    let mut ends = 0;
    for round in 0..100_u32 {
        let mut random = round * 7_919 + 3;
        let mut below = |end: usize| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 8) as usize % end
        };
        let mut stage = if round % 2 == 0 {
            Stage::with_demo()
        } else {
            Stage::with_projects()
        };
        for event in 0..200 {
            if event % 10 == 9 {
                for name in [Button::Glo, Button::Seq, Button::Lfo] {
                    if stage.held.contains(&button(name)) {
                        stage.release(button(name));
                    }
                }
            }
            let was_armed = rec_light(&stage) == BEAT;
            let sounded = !stage.sounding().is_empty();
            let mut is_rec = false;
            let before = (stage.interface.screen(), status(&stage));
            let down = stage.held.clone();
            match below(8) {
                0..3 => {
                    let control = controls[below(controls.len())];
                    if !down.contains(&control) {
                        is_rec = control == REC;
                        stage.press(control);
                        if was_armed && matches!(control, Control::Key(_)) {
                            armed_presses += 1;
                            let after = (stage.interface.screen(), status(&stage));
                            assert_eq!(after, before, "round {round}, event {event}");
                        }
                    }
                }
                3..6 if !down.is_empty() => stage.release(down[below(down.len())]),
                6 => stage.turn(Knob::Select, i8::try_from(below(5)).unwrap() - 2),
                _ => stage.play(u32::try_from(below(300)).unwrap()),
            }
            let is_armed = rec_light(&stage) == BEAT;
            let covers = [Button::Glo, Button::Seq]
                .map(button)
                .iter()
                .any(|name| stage.held.contains(name) || down.contains(name));
            let is_changed = was_armed != is_armed || is_armed && is_rec;
            if is_changed && !covers && !stage.session.is_running() {
                stage.play(10);
                assert_eq!(stage.sounding(), [], "round {round}, event {event}");
                ends += u32::from(sounded);
            }
        }
        for control in stage.held.clone() {
            stage.release(control);
        }
        stage.session.command(Command::Stop);
        stage.play(300);
        assert_eq!(stage.sounding(), [], "round {round}");
    }
    assert!(armed_presses > 100, "{armed_presses} presses");
    assert!(ends > 10, "{ends} notes end early");
}
