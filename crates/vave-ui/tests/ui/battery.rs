use vave_ui::{Button, Knob, ProjectRequest, RequestOutcome, Screen};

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

/// Holds GLO for as long as it needs to show the page.
fn hold_glo(stage: &mut Stage) {
    stage.press(button(Button::Glo));
    stage.wait(350);
    assert!(stage.interface.shows_battery());
}

/// Returns what the overview shows without the water, which always moves.
fn above_the_water(stage: &mut Stage) -> Vec<[u8; 2]> {
    stage.draw();
    stage.display[..216 * 240].to_vec()
}

/// Returns the number of shapes that the middle row of the display crosses.
fn shapes(stage: &mut Stage) -> usize {
    stage.draw();
    let row = &stage.display[120 * 240..121 * 240];
    let edges = row.windows(2).filter(|pair| pair[0] != pair[1]);
    let background = row[0];
    edges.filter(|pair| pair[0] == background).count()
}

/// Returns the number of bars on the page, which a border surrounds.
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
        hold_glo(&mut stage);
        assert_eq!(bars(&mut stage), expected, "{count}");
    }
}

#[test]
fn a_bar_changes_only_four_counts_past_its_threshold() {
    let mut stage = Stage::with_demo();
    read(&mut stage, 600, 3);
    hold_glo(&mut stage);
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
    hold_glo(&mut stage);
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
    hold_glo(&mut stage);
    read(&mut stage, 560, 9);
    assert_eq!(bars(&mut stage), 3);
    read(&mut stage, 560, 1);
    assert_eq!(bars(&mut stage), 2);
}

#[test]
fn the_count_is_read_ten_times_per_second_however_often_it_is_set() {
    let mut stage = Stage::with_demo();
    hold_glo(&mut stage);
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
    hold_glo(&mut stage);
    let without = shapes(&mut stage);
    stage.interface.set_battery(Some(620), true);
    assert_eq!(shapes(&mut stage), without + 1);
    stage.interface.set_battery(Some(620), false);
    assert_eq!(shapes(&mut stage), without);
}

#[test]
fn a_held_glo_shows_the_page_over_every_screen_until_its_release() {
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
        stage.press(button(Button::Glo));
        stage.wait(349);
        assert!(!stage.interface.shows_battery(), "{screen:?}");
        stage.wait(1);
        assert!(stage.interface.shows_battery(), "{screen:?}");
        stage.wait(60_000);
        assert_eq!(bars(&mut stage), 3, "{screen:?}");
        stage.release(button(Button::Glo));
        assert!(!stage.interface.shows_battery());
        assert_eq!(stage.interface.screen(), screen);
        stage.draw();
        let rows = if screen == Screen::Overview { 216 } else { 240 };
        let rows = ..rows * 240;
        assert_eq!(difference(&stage.display[rows], &before[rows]), None);
    }
}

#[test]
fn a_tap_on_glo_shows_nothing() {
    let mut stage = Stage::with_demo();
    stage.tap(button(Button::Glo));
    stage.wait(1_000);
    assert!(!stage.interface.shows_battery());
}

#[test]
fn nothing_else_works_while_the_page_shows() {
    let mut stage = Stage::with_projects();
    hold_glo(&mut stage);
    assert_eq!(stage.lit_keys(), (vec![], vec![]));
    for name in Button::all().filter(|name| *name != Button::Glo) {
        assert!(!stage.is_lit(button(name)), "{name:?}");
        stage.press(button(name));
        stage.wait(1_000);
        stage.release(button(name));
        assert_eq!(stage.interface.screen(), Screen::Overview, "{name:?}");
    }
    for key in [white(0), white(9), black(1), black(6)] {
        stage.tap(key);
    }
    for knob in [Knob::Select, Knob::One, Knob::Four] {
        stage.turn(knob, 3);
    }
    stage.play(100);
    assert!(!stage.session.is_running());
    assert_eq!(stage.starts, []);
    assert!(stage.interface.shows_battery());
    stage.release(button(Button::Glo));
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!(stage.lit_keys().1, [0]);
    assert!(!stage.is_lit(button(Button::Save)), "no value has changed");
}

#[test]
fn a_button_that_goes_down_with_glo_does_nothing_after_it() {
    for name in [Button::Home, Button::Edit, Button::Seq] {
        for is_first in [false, true] {
            let mut stage = Stage::with_projects();
            if name == Button::Seq {
                stage.open(0, 0);
            } else {
                stage.tap(black(1));
            }
            let screen = stage.interface.screen();
            let (first, second) = if is_first {
                (name, Button::Glo)
            } else {
                (Button::Glo, name)
            };
            stage.press(button(first));
            stage.press(button(second));
            stage.release(button(Button::Glo));
            stage.wait(1_000);
            stage.release(button(name));
            assert_eq!(stage.interface.screen(), screen, "{name:?}");
        }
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
    hold_glo(&mut stage);
    stage.play(50);
    assert_eq!(stage.sounding().len(), 1, "it sounds on");
    stage.release(white(3));
    stage.play(50);
    assert_eq!(stage.sounding(), []);
}

#[test]
fn a_held_screen_key_goes_back_under_the_page() {
    let mut stage = Stage::with_demo();
    stage.press(black(1));
    hold_glo(&mut stage);
    stage.release(black(1));
    assert!(stage.interface.shows_battery());
    stage.release(button(Button::Glo));
    assert_eq!(stage.interface.screen(), Screen::Overview);
}

#[test]
fn glo_with_a_held_clip_does_not_show_the_page() {
    let mut stage = Stage::with_demo();
    stage.press(white(1));
    stage.press(button(Button::Glo));
    let before = above_the_water(&mut stage);
    stage.tap(button(Button::Edit));
    stage.turn(Knob::Select, 1);
    stage.turn(Knob::One, 3);
    assert_eq!(stage.interface.screen(), Screen::Overview);
    assert_eq!(difference(&before, &above_the_water(&mut stage)), None);
    stage.release(white(1));
    stage.wait(1_000);
    assert!(!stage.interface.shows_battery());
    stage.release(button(Button::Glo));
    hold_glo(&mut stage);
}

#[test]
fn a_knob_does_nothing_before_the_page_shows() {
    let mut stage = Stage::with_demo();
    let before = above_the_water(&mut stage);
    stage.press(button(Button::Glo));
    stage.wait(100);
    stage.turn(Knob::Select, 1);
    assert!(!stage.interface.shows_battery());
    assert_eq!(difference(&before, &above_the_water(&mut stage)), None);
    stage.release(button(Button::Glo));
    stage.turn(Knob::Select, 1);
    assert_ne!(difference(&before, &above_the_water(&mut stage)), None);
}

#[test]
fn glo_goes_up_during_a_request_for_a_project() {
    let mut stage = Stage::with_projects();
    stage.memory = None;
    stage.tap(button(Button::Home));
    stage.press(button(Button::Glo));
    stage.tap(white(1));
    stage.tap(white(1));
    assert!(matches!(
        stage.interface.project_request(),
        Some(ProjectRequest::Open(_))
    ));
    stage.release(button(Button::Glo));
    stage
        .interface
        .finish_project_request(&mut stage.session, RequestOutcome::Done);
    stage.wait(1_000);
    assert!(!stage.interface.shows_battery());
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
