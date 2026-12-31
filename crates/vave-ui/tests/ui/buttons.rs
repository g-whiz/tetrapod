//! What each button does on each screen, and what its light says about it.

use vave_engine::chops::Chops;
use vave_seq::{ClipSettings, Command, Edit, Note, Status, StepCount, StepLength, Tempo};
use vave_ui::{
    Button, Control, Effects, Key, Knob, Mixer, Modulation, ProjectRequest, RequestOutcome, Screen,
    Sounds,
};

use crate::stage::{Stage, black, button, clip, white};

/// The number of screens of the interface that the states of the tests show.
const SCREENS: usize = 22;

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

/// Returns how often each light goes on within the two seconds of a pulse, while the song is
/// stopped and nobody touches a control.
fn all_starts(stage: &Stage) -> [u32; 64] {
    let mut stage = stage.fork();
    let mut lights = || {
        let lights = stage.interface.lights(&stage.session, stage.time());
        let [low, high] = lights.by_number().map(u64::from);
        stage.now += 5;
        high << 32 | low
    };
    let mut starts = [0; 64];
    let mut before = lights();
    for _ in 0..400 {
        let now = lights();
        for (number, count) in starts.iter_mut().enumerate() {
            *count += u32::from((now & !before) >> number & 1 == 1);
        }
        before = now;
    }
    starts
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

/// The project, what plays, and what the interface asks for at one moment.
#[derive(Debug, PartialEq)]
struct Moment {
    screen: Screen,
    request: Option<ProjectRequest>,
    status: Status,
    mixer: Mixer,
    chops: Chops,
    sounds: Sounds,
    modulation: Modulation,
    effects: Effects,
    notes: Vec<Vec<Note>>,
}

/// Returns the screen, the project, and what plays, now and after a while, and what a key
/// starts on the first screen of a track. Leaves out the picture, which takes long to draw.
fn state(stage: &Stage) -> (Option<Vec<(u8, u8)>>, [Moment; 2]) {
    let starts = (stage.interface.screen() == Screen::Track).then(|| {
        let mut stage = stage.fork();
        stage.release(white(15));
        stage.press(white(15));
        stage.starts_within(10)
    });
    let mut stage = stage.fork();
    let moments = [0, 400].map(|millis| {
        stage.wait(millis);
        let session = &stage.session;
        let clips = (0..4).flat_map(|on| (0..4).map(move |place| (on, place)));
        Moment {
            screen: stage.interface.screen(),
            request: stage.interface.project_request(),
            status: session.status(&stage.patches),
            mixer: *session.mixer(),
            chops: session.chops().clone(),
            sounds: session.sounds().clone(),
            modulation: session.modulation().clone(),
            effects: *session.effects(),
            notes: clips
                .map(|(on, place)| stage.raw_notes(on, place))
                .collect(),
        }
    });
    (starts, moments)
}

/// The buttons that are held to work with others. A press of them alone does nothing.
const HELD: [Button; 3] = [Button::Glo, Button::Seq, Button::Lfo];

/// Checks for each button that its light is solid or follows the beat exactly if a press changes
/// anything, or with a held button, that together with it. The light of a button that is held to
/// work with others pulses, and a press of it changes nothing.
fn check_buttons(stage: &Stage, name: &str) {
    let [low, high] = lights_over_time(stage).map(u64::from);
    let lit = high << 32 | low;
    let mut untouched = stage.fork();
    untouched.wait(50);
    let before = (state(&untouched), lights(&untouched));
    let picture = untouched.drawn_from(0);
    let starts = (!stage.session.is_running()).then(|| all_starts(stage));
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
        let is_held = HELD.map(button).contains(&control);
        if is_held {
            assert!(!changes, "{control:?} alone on {screen:?}, {name}");
        } else {
            assert_eq!(is_lit, changes, "{control:?} on {screen:?}, {name}");
        }
        if let Some(starts) = starts.as_ref().filter(|_| is_lit) {
            let is_pulse = starts[usize::from(number)] == 1;
            assert_eq!(is_pulse, is_held, "{control:?} on {screen:?}, {name}");
        }
    }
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
    let mut settings = device();
    settings.chord(button(Button::Glo), button(Button::Edit));
    stages.push(settings);
    let mut recording = on_track(2);
    recording.chord(button(Button::Glo), button(Button::Rec));
    stages.push(recording);
    stages
}

#[test]
fn the_states_of_the_tests_show_every_screen() {
    let mut seen: Vec<Screen> = Vec::new();
    for stage in screens() {
        let screen = stage.interface.screen();
        if !seen.contains(&screen) {
            seen.push(screen);
        }
    }
    assert_eq!(seen.len(), SCREENS, "{seen:?}");
}

/// Checks each light in every state of [`screens`] after `way`.
fn check_every_screen(name: &str, way: fn(&mut Stage)) {
    for mut stage in screens() {
        way(&mut stage);
        check_buttons(&stage, name);
    }
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen() {
    check_every_screen("new", |_| {});
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen_while_the_song_plays() {
    check_every_screen("playing", |stage| {
        stage.tap(button(Button::Play));
        stage.play(30);
    });
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen_of_an_unsaved_project() {
    check_every_screen("unsaved", |stage| {
        stage.session.edit(&Edit::Clear(clip(1, 3))).unwrap();
    });
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen_while_a_key_is_down() {
    check_every_screen("a key is down", |stage| stage.press(white(1)));
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen_while_glo_is_down() {
    check_every_screen("GLO is down", |stage| stage.press(button(Button::Glo)));
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen_while_seq_is_down() {
    check_every_screen("SEQ is down", |stage| stage.press(button(Button::Seq)));
}

#[test]
fn a_light_tells_what_a_button_does_on_every_screen_while_lfo_is_down() {
    check_every_screen("LFO is down", |stage| stage.press(button(Button::Lfo)));
}

#[test]
fn only_the_partners_of_a_held_button_are_solid_and_nothing_else_is_lit() {
    let with = |held, partner| held == Button::Glo || partner == Button::Edit;
    for stage in screens() {
        for held in HELD.into_iter().filter(|held| stage.is_lit(button(*held))) {
            let mut stage = stage.fork();
            stage.now = 0;
            stage.press(button(held));
            let screen = stage.interface.screen();
            assert_eq!(stage.lit_keys(), (vec![], vec![]), "{held:?} on {screen:?}");
            for other in Button::all() {
                let (starts, on) = rhythm(&mut stage.fork(), button(other), 2_000);
                if other == held {
                    assert_eq!((starts, on), (1, 80), "{held:?} on {screen:?}");
                } else {
                    let is_steady = on == 0 || on == 100 && with(held, other);
                    assert!(is_steady, "{held:?} with {other:?} on {screen:?}");
                }
            }
        }
    }
}

#[test]
fn a_button_does_nothing_when_it_goes_up() {
    for stage in screens() {
        for name in Button::all() {
            let screen = stage.interface.screen();
            let mut down = stage.fork();
            down.press(button(name));
            let mut up = down.fork();
            up.release(button(name));
            assert_eq!(state(&up), state(&down), "{name:?} on {screen:?}");
            assert!(
                up.drawn_from(0) == down.drawn_from(0),
                "{name:?} on {screen:?}"
            );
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
fn seq_pulses_where_it_opens_the_step_editor_and_is_dark_there() {
    let mut stage = device();
    let seq = button(Button::Seq);
    assert_eq!(rhythm(&mut stage, seq, 8_000), (4, 80));
    stage.open(0, 0);
    assert_eq!(rhythm(&mut stage, seq, 4_000), (0, 0));
    if !stage.is_lit(white(5)) {
        stage.tap(white(5));
    }
    stage.chord(white(5), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Note);
    assert_eq!(rhythm(&mut stage, seq, 4_000), (0, 0));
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
fn an_undo_shows_with_glo_and_no_longer_with_edit() {
    let mut stage = device();
    stage.open(0, 0);
    let before = stage.notes(0, 0);
    stage.tap(white(1));
    let after = stage.notes(0, 0);
    assert_ne!(after, before);
    let (down, up) = (button(Button::OctaveDown), button(Button::OctaveUp));
    stage.chord(button(Button::Edit), down);
    assert_eq!(stage.notes(0, 0), after);
    stage.press(button(Button::Glo));
    assert_eq!([down, up].map(|name| stage.is_lit(name)), [true, false]);
    stage.tap(down);
    assert_eq!(stage.notes(0, 0), before);
    assert!(stage.is_lit(up), "a step to redo");
    stage.tap(up);
    assert_eq!(stage.notes(0, 0), after);
}

#[test]
fn rec_flashes_with_the_beat_while_a_track_is_armed() {
    let rec = button(Button::Rec);
    let mut stage = device();
    assert_eq!(rhythm(&mut stage, rec, 4_000), (0, 100));
    stage.tap(rec);
    let (starts, on) = rhythm(&mut stage, rec, 4_000);
    assert!((10..=12).contains(&starts), "{starts} beats at 165 BPM");
    assert!((45..=55).contains(&on), "{on} %");
    for (tempo, beats) in [(6_000, 3..=5), (30_000, 19..=21)] {
        let mut stage = stage.fork();
        let tempo = Tempo::new(tempo).unwrap();
        stage.session.command(Command::Tempo(tempo));
        let (starts, _) = rhythm(&mut stage, rec, 4_000);
        assert!(beats.contains(&starts), "{starts} beats at {tempo:?}");
    }
    stage.tap(button(Button::Play));
    stage.play(20);
    for _ in 0..200 {
        assert_eq!(stage.is_lit(rec), stage.is_lit(button(Button::Play)));
        stage.play(12);
    }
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
    let (starts, on) = rhythm(&mut stage, button(Button::Glo), 8_000);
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
fn env_opens_the_page_with_the_decay_and_is_dark_there() {
    let env = button(Button::Env);
    for (on, page) in [(0, 0), (2, 2), (3, 2)] {
        let mut stage = on_track(on);
        stage.tap(button(Button::Edit));
        for _ in 0..page {
            stage.tap(button(Button::OctaveUp));
        }
        let by_edit = stage.drawn_from(0);
        stage.tap(button(Button::Home));
        for from_steps in [false, true] {
            if from_steps {
                stage.chord(button(Button::Seq), button(Button::Edit));
            }
            stage.tap(env);
            assert_eq!(stage.interface.screen(), Screen::Sound, "{on}");
            assert!(stage.drawn_from(0) == by_edit, "track {on}, {from_steps}");
            assert_eq!(rhythm(&mut stage, env, 4_000), (0, 0), "its page is open");
            stage.tap(button(Button::OctaveUp));
            assert_eq!(rhythm(&mut stage, env, 4_000), (0, 100));
            stage.tap(env);
            assert!(stage.drawn_from(0) == by_edit, "ENV leads back to its page");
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
fn env_opens_the_last_page_of_a_chop() {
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
        for _ in 0..3 {
            stage.tap(button(Button::OctaveUp));
        }
        assert_eq!(stage.interface.screen(), Screen::Sound);
        assert!(stage.drawn_from(0) == by_env, "OCT+ leads to the same page");
    }
}

/// Opens the page of a modulator with 16 steps on the track of the bass.
fn open_step_modulator(stage: &mut Stage) {
    stage.turn(Knob::Select, 2);
    stage.chord(button(Button::Lfo), button(Button::Edit));
    stage.turn(Knob::Algorithm, 2);
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Modulator);
}

#[test]
fn a_key_that_plays_the_instrument_also_does_so_while_a_button_is_held() {
    type Open = fn(&mut Stage);
    let screens: [(Open, Control); 8] = [
        (|stage| stage.open_track(), white(0)),
        (|stage| stage.tap(button(Button::Env)), white(0)),
        (|stage| stage.tap(button(Button::Fx)), white(0)),
        (
            |stage| {
                stage.tap(button(Button::Fx));
                stage.turn(Knob::Algorithm, 1);
                stage.tap(button(Button::Edit));
            },
            white(0),
        ),
        (
            |stage| stage.chord(button(Button::Lfo), button(Button::Edit)),
            white(0),
        ),
        (
            |stage| {
                stage.turn(Knob::Select, 1);
                stage.open_track();
                stage.tap(button(Button::Edit));
                assert_eq!(stage.interface.screen(), Screen::Chop);
            },
            white(0),
        ),
        (open_step_modulator, black(0)),
        (open_step_modulator, black(10)),
    ];
    for (number, (open, key)) in screens.into_iter().enumerate() {
        for held in [Button::Glo, Button::Seq, Button::Lfo] {
            let mut stage = Stage::with_demo();
            open(&mut stage);
            if !stage.is_lit(button(held)) && rhythm(&mut stage.fork(), button(held), 4_000).1 == 0
            {
                continue;
            }
            stage.press(button(held));
            stage.press(key);
            stage.play(20);
            assert_eq!(stage.sounding().len(), 1, "case {number} with {held:?}");
            stage.release(key);
            stage.play(3_000);
            assert_eq!(stage.sounding(), [], "case {number} with {held:?}");
        }
    }
}

#[test]
fn a_key_that_does_something_else_does_nothing_while_glo_is_held() {
    type Open = fn(&mut Stage);
    let screens: [(Screen, Open); 5] = [
        (Screen::Steps, |stage| stage.open(0, 0)),
        (Screen::Steps, |stage| stage.open(2, 0)),
        (Screen::Mixer, |stage| stage.tap(black(1))),
        (Screen::Projects, |stage| stage.tap(button(Button::Home))),
        (Screen::Modulator, open_step_modulator),
    ];
    for (screen, open) in screens {
        let mut stage = Stage::with_projects();
        open(&mut stage);
        assert_eq!(stage.interface.screen(), screen);
        stage.draw();
        let before = stage.display.clone();
        for number in 0..16 {
            stage.chord(button(Button::Glo), white(number));
        }
        stage.play(20);
        stage.wait(1_000);
        stage.draw();
        assert_eq!(stage.interface.screen(), screen);
        assert_eq!(stage.starts, [], "{screen:?}");
        assert!(stage.display == before, "{screen:?}");
    }
}
