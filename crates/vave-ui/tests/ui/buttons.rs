//! What a short press of each button does on each screen, and what its light says about it.

use vave_seq::{ClipSettings, Edit, StepCount, StepLength};
use vave_ui::{Button, Control, Key, Knob, RequestOutcome, Screen};

use crate::stage::{Stage, black, button, clip, white};

const KNOBS: [Knob; 7] = [
    Knob::Select,
    Knob::Presets,
    Knob::Algorithm,
    Knob::One,
    Knob::Two,
    Knob::Three,
    Knob::Four,
];

/// Returns the lights that are on at any time while nobody touches a control.
fn lights_over_time(stage: &Stage) -> [u32; 2] {
    let mut stage = stage.fork();
    let mut seen = [0; 2];
    for _ in 0..24 {
        let lights = stage.interface.lights(&stage.session, stage.time());
        for (seen, word) in seen.iter_mut().zip(lights.by_number()) {
            *seen |= word;
        }
        if stage.session.is_running() {
            stage.play_without_advance(35);
        } else {
            stage.now += 85;
        }
    }
    seen
}

/// Returns the lights now and after a while.
fn lights(stage: &Stage) -> [[u32; 2]; 2] {
    let mut stage = stage.fork();
    [0, 400].map(|millis| {
        stage.wait(millis);
        let lights = stage.interface.lights(&stage.session, stage.time());
        lights.by_number()
    })
}

/// Returns the screen, the project, and what plays, now and after a while. Leaves out the
/// picture, which takes long to draw.
fn state(stage: &Stage) -> Vec<String> {
    let mut seen = Vec::new();
    if stage.interface.screen() == Screen::Track {
        let mut stage = stage.fork();
        stage.release(white(15));
        stage.press(white(15));
        seen.push(format!("{:?}", stage.starts_within(10)));
    }
    let mut stage = stage.fork();
    for millis in [0, 400] {
        stage.wait(millis);
        let session = &stage.session;
        let clips = (0..4).flat_map(|on| (0..4).map(move |place| (on, place)));
        let notes: Vec<_> = clips
            .map(|(on, place)| stage.raw_notes(on, place))
            .collect();
        seen.push(format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {notes:?}",
            stage.interface.screen(),
            session.status(&stage.patches),
            stage.interface.project_request(),
            session.mixer(),
            session.chops(),
            session.sounds(),
            (session.modulation(), session.effects()),
        ));
    }
    seen
}

/// Checks for each button that its light is on exactly if a short press changes anything, and
/// for LFO, which works only while it is held, that it is on exactly if it can be held.
///
/// Every press uses up a held HOME, so the comparison is with a press of ARP in that case,
/// which has no function of its own.
fn check_buttons(stage: &Stage, name: &str) {
    let [low, high] = lights_over_time(stage).map(u64::from);
    let lit = high << 32 | low;
    let mut untouched = stage.fork();
    if stage.held.contains(&button(Button::Home)) {
        untouched.tap(button(Button::Arp));
    } else {
        untouched.wait(50);
    }
    let before = (state(&untouched), lights(&untouched));
    let picture = untouched.drawn_from(0);
    for (number, control) in (Key::COUNT..).zip(Button::all().map(button)) {
        if stage.held.contains(&control) {
            continue;
        }
        let is_lit = lit >> number & 1 == 1;
        let screen = stage.interface.screen();
        let mut pressed = stage.fork();
        pressed.tap(control);
        let is_same = (state(&pressed), lights(&pressed)) == before;
        let changes = !is_same || pressed.drawn_from(0) != picture;
        if control == button(Button::Lfo) {
            assert!(!changes, "LFO alone on {screen:?}, {name}");
            check_lfo(stage, is_lit, name);
        } else {
            assert_eq!(is_lit, changes, "{control:?} on {screen:?}, {name}");
        }
    }
}

/// Checks that LFO is lit exactly if it opens the modulators together with EDIT, because a press
/// of it alone does nothing.
fn check_lfo(stage: &Stage, is_lit: bool, name: &str) {
    if stage.held.contains(&button(Button::Edit)) {
        return;
    }
    let screen = stage.interface.screen();
    let mut stage = stage.fork();
    stage.chord(button(Button::Lfo), button(Button::Edit));
    let opens = screen != Screen::Modulators && stage.interface.screen() == Screen::Modulators;
    assert_eq!(is_lit, opens, "LFO with EDIT on {screen:?}, {name}");
}

/// Returns a device with four projects that asks before it opens another one.
fn device() -> Stage {
    let mut stage = Stage::with_projects();
    stage.interface.set_asks_to_save(true);
    stage
}

/// Returns a device with the first screen of a track.
fn on_track(on: i8) -> Stage {
    let mut stage = device();
    stage.turn(Knob::Select, on);
    stage.tap(button(Button::Edit));
    stage
}

/// Opens the question about unsaved changes.
fn ask(stage: &mut Stage) {
    stage.turn(Knob::One, -1);
    stage.tap(button(Button::Home));
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Sel));
    assert_eq!(stage.interface.screen(), Screen::SaveQuestion);
}

fn screens() -> Vec<Stage> {
    let mut stages: Vec<Stage> = (0..6)
        .map(|key| {
            let mut stage = device();
            stage.tap(black(key));
            stage
        })
        .collect();
    stages.extend((0..4).map(on_track));
    for on in 0..4 {
        let mut stage = device();
        stage.open(on, 0);
        stages.push(stage);
    }
    for on in 0..4 {
        let mut stage = on_track(on);
        stage.tap(button(Button::Edit));
        for _ in 0..8 {
            stages.push(stage.fork());
            if !stage.is_lit(button(Button::OctaveUp)) {
                break;
            }
            stage.tap(button(Button::OctaveUp));
        }
    }
    for on in 0..3 {
        let mut stage = device();
        stage.open(on, 0);
        stage.chord(white(0), button(Button::Edit));
        stages.push(stage.fork());
        stage.tap(button(Button::OctaveUp));
        stages.push(stage);
    }
    for kind in 0..4 {
        let mut stage = on_track(2);
        stage.chord(button(Button::Lfo), button(Button::Edit));
        stage.turn(Knob::Algorithm, kind);
        stages.push(stage.fork());
        stage.tap(button(Button::Edit));
        stages.push(stage.fork());
        let mut connections = stage.fork();
        connections.tap(button(Button::Edit));
        stages.push(connections);
        stage.tap(button(Button::OctaveUp));
        stages.push(stage);
    }
    let mut engines = on_track(2);
    engines.turn(Knob::Algorithm, 1);
    stages.push(engines.fork());
    engines.turn(Knob::Algorithm, 1);
    stages.push(engines);
    let mut slots = on_track(2);
    slots.tap(button(Button::Fx));
    stages.push(slots.fork());
    slots.turn(Knob::Algorithm, 3);
    stages.push(slots.fork());
    slots.tap(button(Button::Edit));
    stages.push(slots.fork());
    slots.tap(button(Button::OctaveUp));
    stages.push(slots);
    let mut sends = device();
    sends.tap(black(1));
    sends.tap(button(Button::Fx));
    stages.push(sends.fork());
    sends.tap(button(Button::OctaveUp));
    stages.push(sends);
    let mut list = device();
    list.tap(button(Button::Home));
    stages.push(list.fork());
    list.turn(Knob::Select, 1);
    stages.push(list);
    let mut question = device();
    ask(&mut question);
    stages.push(question);
    stages
}

#[test]
fn a_button_is_lit_exactly_where_a_short_press_does_something() {
    type Way = (&'static str, fn(&mut Stage));
    let ways: [Way; 7] = [
        ("new", |_| {}),
        ("playing", |stage| {
            stage.tap(button(Button::Play));
            stage.play(30);
        }),
        ("unsaved", |stage| {
            stage.session.edit(&Edit::Clear(clip(1, 3))).unwrap();
        }),
        ("a key is down", |stage| stage.press(white(1))),
        ("EDIT is down", |stage| stage.press(button(Button::Edit))),
        ("HOME is down", |stage| stage.press(button(Button::Home))),
        ("SEQ is down", |stage| stage.press(button(Button::Seq))),
    ];
    let screens = screens();
    let mut seen: Vec<Screen> = Vec::new();
    for stage in &screens {
        let screen = stage.interface.screen();
        if !seen.contains(&screen) {
            seen.push(screen);
        }
    }
    assert_eq!(seen.len(), 20, "{seen:?}");
    for (name, way) in ways {
        for stage in &screens {
            let mut stage = stage.fork();
            way(&mut stage);
            check_buttons(&stage, name);
        }
    }
}

#[test]
fn a_held_home_or_edit_does_nothing_after_another_button() {
    for stage in screens() {
        for held in [Button::Home, Button::Edit] {
            for other in Button::all().filter(|other| *other != held) {
                let mut stage = stage.fork();
                let screen = stage.interface.screen();
                stage.press(button(held));
                stage.tap(button(other));
                let mut released = stage.fork();
                released.release(button(held));
                let name = format!("{held:?} with {other:?} on {screen:?}");
                assert_eq!(state(&released), state(&stage), "{name}");
                assert!(released.drawn_from(0) == stage.drawn_from(0), "{name}");
            }
        }
    }
}

/// Returns the next number of a fixed sequence, below `count`.
fn next(word: &mut u32, count: u32) -> u32 {
    *word = word.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*word >> 16) % count
}

#[test]
fn a_button_keeps_its_promise_after_any_events() {
    for seed in 0..8 {
        let word = &mut (seed * 77_777 + 5);
        let mut stage = device();
        for event in 0..150 {
            let small = |word: &mut u32, count| u8::try_from(next(word, count)).unwrap();
            let control = match next(word, 5) {
                0 | 1 => white(small(word, 16)),
                2 => black(small(word, 11)),
                _ => {
                    let number = usize::from(small(word, 14));
                    button(Button::all().nth(number).unwrap())
                }
            };
            match next(word, 10) {
                0..=2 => {
                    let knob = KNOBS[usize::from(small(word, 7))];
                    let detents = i8::try_from(next(word, 7)).unwrap() - 3;
                    stage.turn(knob, detents);
                }
                3 | 4 if !stage.held.contains(&control) => stage.press(control),
                5 | 6 => {
                    if let Some(held) = stage.held.first().copied() {
                        stage.release(held);
                    }
                }
                _ if stage.held.contains(&control) => stage.release(control),
                _ => stage.tap(control),
            }
            stage.play(next(word, 60));
            if event % 6 == 5 {
                check_buttons(&stage, &format!("seed {seed}, event {event}"));
            }
        }
    }
}

#[test]
fn nothing_is_lit_while_a_project_is_saved() {
    let mut stage = device();
    stage.memory = None;
    stage.turn(Knob::One, -1);
    stage.tap(button(Button::Save));
    assert!(stage.interface.project_request().is_some());
    assert_eq!(lights_over_time(&stage)[1], 0);
    check_buttons(&stage, "a slow store");
    stage
        .interface
        .finish_project_request(&mut stage.session, RequestOutcome::Failed);
    assert!(stage.is_lit(button(Button::Save)), "it is still not saved");
}

#[test]
fn save_is_lit_with_unsaved_changes_while_the_song_is_stopped() {
    let save = button(Button::Save);
    let mut stage = device();
    assert!(!stage.is_lit(save));
    stage.turn(Knob::One, -1);
    assert!(stage.is_lit(save));
    stage.tap(button(Button::Play));
    assert!(!stage.is_lit(save), "a press does nothing during playback");
    stage.tap(button(Button::Play));
    stage.tap(save);
    assert!(!stage.is_lit(save));
}

#[test]
fn a_turn_that_changes_nothing_leaves_the_project_saved() {
    let save = button(Button::Save);
    for on in [0, 2] {
        let mut stage = device();
        stage.open(on, 0);
        stage.press(white(1));
        stage.turn(Knob::One, 127);
        stage.release(white(1));
        stage.tap(save);
        stage.press(white(1));
        stage.turn(Knob::One, 1);
        assert!(!stage.is_lit(save), "the level was already full");
        stage.turn(Knob::One, -1);
        assert!(stage.is_lit(save));
    }
}

#[test]
fn seq_pulses_in_the_step_editor_and_on_the_pages_below_it() {
    let mut stage = device();
    let seq = button(Button::Seq);
    let is_dark = |stage: &mut Stage| {
        (0..20).any(|_| {
            stage.wait(100);
            !stage.is_lit(seq)
        })
    };
    assert!(!is_dark(&mut stage), "on the overview");
    stage.open(0, 0);
    assert!(is_dark(&mut stage), "in the step editor");
    if !stage.is_lit(white(5)) {
        stage.tap(white(5));
    }
    stage.chord(white(5), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Note);
    assert!(is_dark(&mut stage), "on the pages of a note");
}

#[test]
fn a_device_without_projects_lights_neither_home_nor_save() {
    let mut stage = Stage::with_demo();
    assert!(!stage.is_lit(button(Button::Home)));
    assert!(!stage.is_lit(button(Button::Save)));
    stage.tap(button(Button::Edit));
    assert!(stage.is_lit(button(Button::Home)));
}

#[test]
fn a_hold_works_without_a_light() {
    let mut stage = device();
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Projects);
    assert!(!stage.is_lit(button(Button::Home)));
    assert!(!stage.is_lit(button(Button::Edit)));
    stage.press(button(Button::Home));
    stage.wait(400);
    stage.release(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Overview);

    stage.open(0, 0);
    let before = stage.notes(0, 0);
    stage.tap(white(1));
    assert_ne!(stage.notes(0, 0), before);
    assert!(!stage.is_lit(button(Button::Edit)));
    stage.press(button(Button::Edit));
    assert!(stage.is_lit(button(Button::OctaveDown)));
    assert!(!stage.is_lit(button(Button::OctaveUp)));
    stage.tap(button(Button::OctaveDown));
    assert_eq!(stage.notes(0, 0), before);
    assert!(stage.is_lit(button(Button::OctaveUp)), "a step to redo");
}

/// Returns how often a light goes on within `millis`, and the part of the time in which it
/// is on, in percent.
fn rhythm(stage: &mut Stage, control: Control, millis: u32) -> (usize, u32) {
    let steps = millis / 5;
    let mut seen = vec![stage.is_lit(control)];
    for _ in 0..steps {
        if stage.session.is_running() {
            stage.play_without_advance(5);
        } else {
            stage.now += 5;
        }
        seen.push(stage.is_lit(control));
    }
    let on = seen.iter().filter(|is_on| **is_on).count();
    let starts = seen.windows(2).filter(|pair| !pair[0] && pair[1]).count();
    (starts, u32::try_from(on).unwrap() * 100 / steps)
}

#[test]
fn a_light_is_solid_flashes_with_the_beat_or_pulses() {
    let mut stage = device();
    stage.now = 0;
    ask(&mut stage);
    assert_eq!(rhythm(&mut stage, button(Button::Sel), 4_000), (0, 100));
    assert_eq!(rhythm(&mut stage, button(Button::Play), 4_000), (0, 100));

    stage.tap(button(Button::Play));
    stage.play(20);
    let beat = rhythm(&mut stage, button(Button::Play), 4_000);
    assert!((10..=17).contains(&beat.0), "{beat:?}");
    assert!((40..=60).contains(&beat.1), "{beat:?}");

    stage.tap(button(Button::Home));
    stage.tap(button(Button::Seq));
    let (starts, on) = rhythm(&mut stage, button(Button::Seq), 8_000);
    assert!((3..=5).contains(&starts), "{starts} pulses");
    assert!((75..=85).contains(&on), "{on} %");
}

#[test]
fn play_flashes_with_the_beat_of_a_clip_and_also_in_an_empty_song() {
    let mut stage = Stage::with_demo();
    let steps = StepCount::new(16).unwrap();
    let settings = ClipSettings::new(steps, StepLength::Sixteenth);
    let edit = Edit::Settings(clip(0, 0), settings);
    stage.session.edit(&edit).unwrap();
    stage.tap(white(0));
    stage.play(20);
    for _ in 0..200 {
        let play = stage.is_lit(button(Button::Play));
        assert_eq!(play, stage.is_lit(white(0)));
        stage.play(12);
    }
    let mut stage = Stage::new();
    stage.tap(button(Button::Play));
    stage.play(20);
    let (starts, _) = rhythm(&mut stage, button(Button::Play), 4_000);
    assert!((7..=9).contains(&starts), "{starts} beats");
}

#[test]
fn env_opens_the_page_with_the_decay_and_leads_back_to_the_track() {
    let env = button(Button::Env);
    for (on, page) in [(0, 0), (2, 2), (3, 2)] {
        let mut stage = on_track(on);
        stage.tap(button(Button::Edit));
        for _ in 0..page {
            stage.tap(button(Button::OctaveUp));
        }
        let by_edit = stage.drawn_from(0);
        stage.tap(button(Button::Home));
        for way in [Button::Env, Button::Seq, Button::Home] {
            if way != Button::Env {
                stage.tap(button(way));
            }
            stage.tap(env);
            assert_eq!(stage.interface.screen(), Screen::Sound, "{on}, {way:?}");
            assert!(stage.drawn_from(0) == by_edit, "track {on}, after {way:?}");
            let (starts, _) = rhythm(&mut stage, env, 4_000);
            assert_eq!(starts, 2, "its page is open");
            stage.tap(button(Button::OctaveUp));
            let (starts, _) = rhythm(&mut stage, env, 4_000);
            assert_eq!(starts, 0, "another page is open");
            stage.tap(env);
            assert!(stage.drawn_from(0) == by_edit, "ENV leads back to its page");
            stage.tap(env);
            assert_eq!(stage.interface.screen(), Screen::Track);
        }
    }
}

#[test]
fn env_opens_the_page_of_a_held_hit() {
    let mut stage = on_track(0);
    stage.press(white(4));
    stage.tap(button(Button::Env));
    stage.release(white(4));
    let by_env = stage.drawn_from(0);
    let mut stage = on_track(0);
    stage.press(white(4));
    stage.tap(button(Button::Edit));
    stage.release(white(4));
    assert_eq!(stage.interface.screen(), Screen::Sound);
    assert!(stage.drawn_from(0) == by_env, "EDIT opens the same page");
}

#[test]
fn env_opens_the_second_page_of_a_chop() {
    for from_editor in [false, true] {
        let mut stage = on_track(1);
        stage.press(white(4));
        stage.release(white(4));
        if from_editor {
            stage.tap(button(Button::Edit));
            assert_eq!(stage.interface.screen(), Screen::Chop);
        }
        assert!(stage.is_lit(button(Button::Env)));
        stage.tap(button(Button::Env));
        let by_env = stage.drawn_from(0);
        let mut stage = on_track(1);
        stage.press(white(4));
        stage.release(white(4));
        stage.tap(button(Button::OctaveUp));
        stage.tap(button(Button::OctaveUp));
        assert_eq!(stage.interface.screen(), Screen::Sound);
        assert!(stage.drawn_from(0) == by_env, "OCT+ leads to the same page");
    }
}
