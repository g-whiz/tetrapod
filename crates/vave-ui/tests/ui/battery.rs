use vave_ui::{Button, Knob, RequestOutcome, Screen};

use crate::stage::{Stage, black, button, white};

/// How many readings the smoothed count needs to follow a change of the whole range.
const SETTLED: u32 = 80;

/// Opens a screen from the overview.
type Open = fn(&mut Stage);

/// Gives the interface a count for a number of readings, which are 100 ms apart.
fn read(stage: &mut Stage, count: u16, readings: u32) {
    stage.interface.set_battery(Some(count), false);
    for _ in 0..readings {
        stage.wait(100);
    }
}

/// Opens the settings, which show the battery.
fn open_settings(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Settings);
}

/// Returns what the overview shows without the water, which always moves.
fn above_the_water(stage: &mut Stage) -> Vec<[u8; 2]> {
    stage.draw();
    stage.display[..216 * 240].to_vec()
}

/// Returns the number of shapes that a row through the battery crosses in the corner of the
/// settings.
fn shapes(stage: &mut Stage) -> usize {
    stage.draw();
    let row = &stage.display[24 * 240 + 180..24 * 240 + 236];
    let edges = row.windows(2).filter(|pair| pair[0] != pair[1]);
    let background = row[0];
    edges.filter(|pair| pair[0] == background).count()
}

/// Returns the number of bars in the settings, which a border surrounds.
fn bars(stage: &mut Stage) -> usize {
    shapes(stage) - 2
}

#[test]
fn the_first_bars_follow_the_thresholds() {
    for (count, expected) in [
        (0, 0),
        (530, 0),
        (531, 1),
        (560, 1),
        (561, 2),
        (590, 2),
        (591, 3),
        (1_023, 3),
    ] {
        let mut stage = Stage::with_demo();
        read(&mut stage, count, 3);
        open_settings(&mut stage);
        assert_eq!(bars(&mut stage), expected, "{count}");
    }
}

#[test]
fn a_bar_changes_only_four_counts_past_its_threshold() {
    let mut stage = Stage::with_demo();
    read(&mut stage, 600, 3);
    open_settings(&mut stage);
    for (count, expected) in [
        (587, 3),
        (586, 2),
        (594, 2),
        (595, 3),
        (557, 2),
        (556, 1),
        (564, 1),
        (565, 2),
        (527, 1),
        (526, 0),
        (534, 0),
        (535, 1),
        (1_023, 3),
        (0, 0),
    ] {
        read(&mut stage, count, SETTLED);
        assert_eq!(bars(&mut stage), expected, "{count}");
    }
}

#[test]
fn single_and_missing_readings_move_no_bar() {
    let mut stage = Stage::with_demo();
    open_settings(&mut stage);
    assert_eq!(bars(&mut stage), 0, "nothing is known yet");
    read(&mut stage, 0, 1);
    read(&mut stage, 620, 2);
    assert_eq!(bars(&mut stage), 3, "the first measurement was missed");
    for (count, expected) in [(620, 3), (575, 2), (545, 1), (500, 0)] {
        read(&mut stage, count, SETTLED);
        for wrong in [0, 1_023] {
            read(&mut stage, wrong, 1);
            assert_eq!(bars(&mut stage), expected, "{wrong} after {count}");
            for number in 1..=20 {
                read(&mut stage, count, 1);
                let shown = bars(&mut stage);
                assert_eq!(shown, expected, "{number} after {wrong} after {count}");
            }
        }
    }
    read(&mut stage, 620, SETTLED);
    stage.interface.set_battery(None, false);
    for _ in 0..SETTLED {
        stage.wait(100);
        assert_eq!(bars(&mut stage), 3);
    }
}

/// The median is one reading late. The smoothed count then passes 586 with its seventh
/// reading, and the bar goes with the third reading past it.
#[test]
fn a_bar_follows_a_jump_of_the_count_after_a_second() {
    let mut stage = Stage::with_demo();
    read(&mut stage, 620, 3);
    open_settings(&mut stage);
    read(&mut stage, 560, 9);
    assert_eq!(bars(&mut stage), 3);
    read(&mut stage, 560, 1);
    assert_eq!(bars(&mut stage), 2);
}

#[test]
fn the_count_is_read_ten_times_per_second_however_often_it_is_set() {
    let mut stage = Stage::with_demo();
    open_settings(&mut stage);
    stage.wait(300);
    for _ in 0..299 {
        stage.interface.set_battery(Some(620), false);
        stage.wait(1);
    }
    assert_eq!(bars(&mut stage), 0);
    stage.wait(1);
    assert_eq!(bars(&mut stage), 3);
}

#[test]
fn a_bolt_shows_while_a_host_is_connected() {
    let mut stage = Stage::with_demo();
    read(&mut stage, 620, 3);
    open_settings(&mut stage);
    let without = shapes(&mut stage);
    stage.interface.set_battery(Some(620), true);
    assert_eq!(shapes(&mut stage), without + 1);
    stage.interface.set_battery(Some(620), false);
    assert_eq!(shapes(&mut stage), without);
}

#[test]
fn glo_with_edit_shows_the_battery_from_every_screen_and_home_leads_back() {
    let screens: [(Screen, Open); 7] = [
        (Screen::Overview, |_| {}),
        (Screen::Mixer, |stage| stage.tap(black(1))),
        (Screen::Track, |stage| stage.tap(button(Button::Edit))),
        (Screen::Steps, |stage| stage.open(2, 0)),
        (Screen::Steps, |stage| stage.open(0, 0)),
        (Screen::Projects, |stage| stage.tap(button(Button::Home))),
        (Screen::Sound, |stage| {
            stage.tap(button(Button::Edit));
            stage.tap(button(Button::Edit));
        }),
    ];
    for (screen, open) in screens {
        let mut stage = Stage::with_projects();
        read(&mut stage, 620, 3);
        open(&mut stage);
        assert_eq!(stage.interface.screen(), screen);
        stage.draw();
        let before = stage.display.clone();
        open_settings(&mut stage);
        stage.wait(60_000);
        assert_eq!(bars(&mut stage), 3, "{screen:?}");
        stage.tap(button(Button::Home));
        assert_eq!(stage.interface.screen(), screen);
        stage.draw();
        let rows = if screen == Screen::Overview { 216 } else { 240 };
        let rows = ..rows * 240;
        assert_eq!(difference(&stage.display[rows], &before[rows]), None);
    }
}

#[test]
fn glo_alone_only_lights_its_partners() {
    let mut stage = Stage::with_demo();
    let before = above_the_water(&mut stage);
    stage.press(button(Button::Glo));
    stage.wait(1_000);
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!(difference(&before, &above_the_water(&mut stage)), None);
    let lit: Vec<Button> = Button::all()
        .filter(|name| *name != Button::Glo && stage.is_lit(button(*name)))
        .collect();
    assert_eq!(lit, [Button::Edit]);
    assert_eq!(stage.lit_keys(), (vec![], vec![]));
}

#[test]
fn the_keys_and_the_other_knobs_do_nothing_on_the_settings() {
    let mut stage = Stage::with_projects();
    open_settings(&mut stage);
    for key in [white(0), white(9), black(1), black(6)] {
        stage.press(key);
        assert_eq!(stage.lit_keys(), (vec![], vec![]));
        stage.release(key);
    }
    for knob in [Knob::Select, Knob::Presets, Knob::Algorithm] {
        stage.turn(knob, 3);
    }
    stage.play(100);
    assert!(!stage.session.is_running());
    assert_eq!(stage.starts, []);
    assert_eq!(stage.interface.screen(), Screen::Settings);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!(stage.lit_keys().1, [0]);
    assert!(!stage.is_lit(button(Button::Save)), "no value has changed");
}

#[test]
fn a_button_that_does_not_work_with_glo_does_nothing_after_it() {
    for name in [Button::Seq, Button::Lfo, Button::Env, Button::Fx] {
        let mut stage = Stage::with_projects();
        stage.press(button(Button::Glo));
        stage.press(button(name));
        stage.release(button(Button::Glo));
        stage.wait(1_000);
        stage.tap(button(Button::Edit));
        assert_eq!(stage.interface.screen(), Screen::Track, "{name:?}");
        stage.release(button(name));
        assert_eq!(stage.interface.screen(), Screen::Track, "{name:?}");
    }
}

#[test]
fn a_held_note_ends_under_the_page() {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 2);
    stage.tap(button(Button::Edit));
    stage.press(white(3));
    stage.play(50);
    assert_eq!(stage.sounding().len(), 1);
    open_settings(&mut stage);
    stage.play(50);
    assert_eq!(stage.sounding().len(), 1, "it sounds on");
    stage.release(white(3));
    stage.play(50);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn the_settings_stay_when_a_held_screen_key_goes_up() {
    let mut stage = Stage::with_demo();
    stage.press(black(1));
    open_settings(&mut stage);
    stage.wait(400);
    stage.release(black(1));
    assert_eq!(stage.interface.screen(), Screen::Settings);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Mixer);
}

#[test]
fn glo_does_nothing_while_the_key_of_a_clip_is_held() {
    let mut stage = Stage::with_demo();
    stage.press(white(1));
    let lit: Vec<Button> = Button::all()
        .filter(|name| stage.is_lit(button(*name)))
        .collect();
    assert_eq!(lit, [Button::Edit]);
    stage.press(button(Button::Glo));
    stage.tap(button(Button::Edit));
    assert_eq!(
        stage.interface.screen(),
        Screen::Steps,
        "EDIT opens the clip"
    );
}

#[test]
fn a_key_launches_nothing_while_glo_is_held() {
    let mut stage = Stage::with_demo();
    let glo = button(Button::Glo);
    for key in [white(1), black(6), black(1), black(10)] {
        stage.chord(glo, key);
        stage.play(50);
        assert!(!stage.session.is_running(), "{key:?}");
        assert_eq!(stage.interface.screen(), Screen::Overview);
    }
    stage.tap(white(1));
    assert!(stage.session.is_running());
}

#[test]
fn an_undo_from_the_settings_leaves_no_page_of_something_that_is_gone() {
    let undo = |stage: &mut Stage| {
        stage.chord(button(Button::Glo), button(Button::OctaveDown));
        assert_eq!(stage.interface.screen(), Screen::Settings);
        stage.tap(button(Button::Home));
    };
    let mut stage = Stage::new();
    stage.open(0, 0);
    stage.press(white(3));
    stage.tap(button(Button::Edit));
    stage.release(white(3));
    assert_eq!(stage.interface.screen(), Screen::Note);
    open_settings(&mut stage);
    undo(&mut stage);
    assert_eq!(stage.interface.screen(), Screen::Steps);

    let mut stage = Stage::new();
    stage.tap(button(Button::Fx));
    stage.turn(Knob::Algorithm, 1);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Insert);
    open_settings(&mut stage);
    undo(&mut stage);
    assert_eq!(stage.interface.screen(), Screen::Inserts);
}

#[test]
fn a_knob_does_nothing_while_glo_or_seq_is_held() {
    for name in [Button::Glo, Button::Seq] {
        let mut stage = Stage::with_demo();
        let before = above_the_water(&mut stage);
        stage.press(button(name));
        stage.turn(Knob::Select, 1);
        assert_eq!(difference(&before, &above_the_water(&mut stage)), None);
        stage.release(button(name));
        stage.turn(Knob::Select, 1);
        assert_ne!(difference(&before, &above_the_water(&mut stage)), None);
    }
}

#[test]
fn glo_goes_up_during_a_request_for_a_project() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.turn(Knob::One, -1);
    stage.press(button(Button::Save));
    assert!(stage.interface.project_request().is_some());
    stage.press(button(Button::Glo));
    stage.release(button(Button::Glo));
    stage
        .interface
        .finish_project_request(&mut stage.session, RequestOutcome::Done);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

/// Returns the first and the last row and column in which two displays differ.
fn difference(old: &[[u8; 2]], new: &[[u8; 2]]) -> Option<[usize; 4]> {
    let places = old.iter().zip(new).enumerate();
    let different = places.filter(|(_, (old, new))| old != new);
    different.fold(None, |all, (place, _)| {
        let (row, column) = (place / 240, place % 240);
        let [top, bottom, left, right] = all.unwrap_or([row, row, column, column]);
        Some([
            top.min(row),
            bottom.max(row),
            left.min(column),
            right.max(column),
        ])
    })
}

#[test]
fn the_overview_shows_only_a_low_battery_and_only_between_the_tracks() {
    let mut stage = Stage::with_demo();
    stage.draw();
    let above_the_water = 216 * 240;
    let before = stage.display[..above_the_water].to_vec();
    read(&mut stage, 565, SETTLED);
    stage.draw();
    let now = &stage.display[..above_the_water];
    assert_eq!(difference(&before, now), None);

    read(&mut stage, 556, SETTLED);
    stage.interface.set_battery(Some(556), true);
    stage.draw();
    let now = &stage.display[..above_the_water];
    let [top, bottom, left, right] = difference(&before, now).unwrap();
    assert!(top >= 100 && bottom < 119, "{top} to {bottom}");
    assert!(left >= 90 && right < 150, "{left} to {right}");

    read(&mut stage, 565, SETTLED);
    stage.draw();
    let now = &stage.display[..above_the_water];
    assert_eq!(difference(&before, now), None);
}

#[test]
fn the_list_of_projects_always_shows_the_battery() {
    let mut stage = Stage::with_projects();
    stage.tap(button(Button::Home));
    stage.draw();
    let mut last = stage.display.clone();
    for count in [620, 570, 540, 500] {
        read(&mut stage, count, SETTLED);
        stage.draw();
        let [top, bottom, left, right] = difference(&last, &stage.display).unwrap();
        assert!(top >= 108 && bottom < 132, "{top} to {bottom}");
        assert!(left >= 90 && right < 150, "{left} to {right}");
        last.clone_from(&stage.display);
    }
}

/// The editor shows the part of the recording around the chop. An undo on the settings moves the
/// chop far away, and the editor has to follow as if it was open.
#[test]
fn the_editor_of_a_chop_follows_an_undo_from_the_settings() {
    let mut pictures = Vec::new();
    for is_on_settings in [false, true] {
        let mut stage = Stage::with_demo();
        stage.turn(Knob::Select, 1);
        stage.tap(button(Button::Edit));
        stage.tap(button(Button::Edit));
        assert_eq!(stage.interface.screen(), Screen::Chop);
        stage.turn(Knob::Presets, 3);
        stage.wait(2_000);
        stage.turn(Knob::Three, 9);
        stage.turn(Knob::One, 40);
        stage.wait(2_000);
        if is_on_settings {
            open_settings(&mut stage);
        }
        stage.chord(button(Button::Glo), button(Button::OctaveDown));
        stage.chord(button(Button::Glo), button(Button::OctaveDown));
        if is_on_settings {
            stage.tap(button(Button::Home));
        }
        assert_eq!(stage.interface.screen(), Screen::Chop);
        stage.read_waveforms();
        stage.draw();
        pictures.push(stage.display);
    }
    let is_same = pictures[0] == pictures[1];
    assert!(is_same);
}
