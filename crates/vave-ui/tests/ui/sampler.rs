//! The grid of the sampler and the editor of a chop.

use std::sync::LazyLock;

use vave_engine::{
    Recording, SampleFormat,
    chops::{Chop, ChopMode, ChopSettings, ChopSpeed},
};
use vave_mod::Norm;
use vave_seq::{ClipStep, Command, Edit, Note, NoteLength, NoteNumber, Pitch, Tempo};
use vave_ui::{Button, Knob, Screen, Session};

use crate::{
    note_looks::brightness,
    stage::{BREAK_SAMPLES, Stage, button, clip, white},
};

/// The track and the number of each start of a note.
type Starts = Vec<(u8, u8)>;

const START: Knob = Knob::One;
const FINE: Knob = Knob::Two;
const ZOOM: Knob = Knob::Three;
const SCROLL: Knob = Knob::Four;

fn grid() -> Stage {
    let mut stage = Stage::with_demo();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage
}

fn editor(number: u8) -> Stage {
    let mut stage = grid();
    stage.chord(white(number), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    stage
}

fn chop(stage: &Stage, number: u8) -> (u32, u32) {
    let chop = stage.session.chops().get(number).unwrap();
    (chop.start(), chop.end())
}

#[test]
fn edit_opens_the_chop_whose_key_went_down_last() {
    let mut stage = grid();
    stage.press(white(9));
    stage.press(white(4));
    stage.press(white(6));
    stage.release(white(6));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    stage.turn(START, 1);
    let eighth = BREAK_SAMPLES / 16;
    assert!(chop(&stage, 4).0 > 4 * eighth);
    assert_eq!(
        [chop(&stage, 6).0, chop(&stage, 9).0],
        [6 * eighth, 9 * eighth]
    );
    stage.release(white(9));
    stage.release(white(4));
    for screen in [Screen::Track, Screen::Overview] {
        stage.tap(button(Button::Home));
        assert_eq!(stage.interface.screen(), screen);
    }
}

#[test]
fn a_key_plays_its_chop_and_shows_it_in_the_editor() {
    let mut stage = editor(3);
    stage.play(50);
    stage.press(white(7));
    assert_eq!(stage.starts_within(50), [(1, 7)]);
    stage.release(white(7));
    stage.turn(FINE, 1);
    let eighth = BREAK_SAMPLES / 16;
    assert_eq!(chop(&stage, 3).0, 3 * eighth);
    assert!(chop(&stage, 7).0 > 7 * eighth);
}

#[test]
fn select_chooses_the_edge_that_the_first_two_knobs_move() {
    let mut stage = editor(5);
    let (start, end) = chop(&stage, 5);
    stage.turn(START, 1);
    let coarse = chop(&stage, 5).0 - start;
    stage.turn(FINE, 1);
    let fine = chop(&stage, 5).0 - start - coarse;
    assert!(fine > 0 && coarse >= 8 * fine, "{coarse} {fine}");
    stage.turn(START, -1);
    stage.turn(FINE, -1);
    assert_eq!(chop(&stage, 5), (start, end));
    stage.turn(Knob::Select, 1);
    stage.turn(START, -1);
    assert_eq!(chop(&stage, 5), (start, end - coarse));
    stage.turn(Knob::Select, -1);
    stage.turn(START, 1);
    assert_eq!(chop(&stage, 5), (start + coarse, end - coarse));
}

#[test]
fn zoom_and_scrolling_change_the_view_and_no_chop() {
    let mut stage = editor(5);
    let before = stage.session.chops().clone();
    stage.draw();
    for (knob, detents) in [(ZOOM, 3), (SCROLL, 4), (SCROLL, -9), (ZOOM, -20)] {
        stage.turn(knob, detents);
        assert!(stage.draw() > 0, "{knob:?} moves the waveform");
        assert_eq!(*stage.session.chops(), before);
    }
    stage.play(300);
    assert_eq!(stage.starts, [(1, 5)], "only the key played");
}

#[test]
fn the_closest_view_moves_an_edge_by_single_samples() {
    let mut stage = editor(5);
    let (start, end) = chop(&stage, 5);
    stage.turn(ZOOM, 100);
    stage.turn(FINE, 1);
    assert_eq!(chop(&stage, 5), (start + 1, end));
    stage.turn(START, 1);
    assert_eq!(chop(&stage, 5), (start + 9, end));
}

#[test]
fn an_edge_stays_inside_the_recording_and_away_from_the_other_one() {
    let mut stage = editor(5);
    let (start, end) = chop(&stage, 5);
    let far = |stage: &mut Stage, detents: i8| {
        for _ in 0..40 {
            stage.turn(START, detents);
        }
    };
    far(&mut stage, i8::MAX);
    assert_eq!(chop(&stage, 5), (end - Chop::MIN_SAMPLES, end));
    far(&mut stage, i8::MIN);
    assert_eq!(chop(&stage, 5), (0, end));
    stage.turn(Knob::Select, 1);
    far(&mut stage, i8::MAX);
    assert_eq!(chop(&stage, 5), (0, BREAK_SAMPLES));
    far(&mut stage, i8::MIN);
    assert_eq!(chop(&stage, 5), (0, Chop::MIN_SAMPLES));
    assert!(start > 0);
}

#[test]
fn presets_takes_the_same_place_of_another_break_for_this_chop_alone() {
    let mut stage = editor(5);
    let others = |stage: &Stage| {
        (0..16)
            .filter(|number| *number != 5)
            .map(|number| stage.session.chops().get(number))
            .collect::<Vec<_>>()
    };
    let before = (stage.session.chops().get(5).unwrap(), others(&stage));
    stage.turn(Knob::Presets, 1);
    let chop = stage.session.chops().get(5).unwrap();
    assert_eq!(chop.recording(), 1);
    assert_eq!(
        (chop.start(), chop.end()),
        (before.0.start() / 2, before.0.end() / 2)
    );
    stage.turn(Knob::Presets, 1);
    assert_eq!(
        stage.session.chops().get(5),
        Some(chop),
        "there are two breaks"
    );
    stage.turn(Knob::Presets, -1);
    assert_eq!(stage.session.chops().get(5).unwrap().recording(), 0);
    assert_eq!(others(&stage), before.1);
}

#[test]
fn a_moving_edge_plays_the_chop_again_ten_times_a_second_at_most() {
    let mut stage = editor(5);
    stage.play(200);
    stage.starts.clear();
    for _ in 0..50 {
        stage.turn(FINE, 1);
        stage.play(10);
    }
    let during = stage.starts.len();
    assert!((4..=6).contains(&during), "{during} times in 500 ms");
    assert!(stage.starts_within(150).len() <= 1);
    assert_eq!(stage.starts_within(500), []);
    assert_eq!(stage.sounding(), [(1, 5)]);
    stage.tap(button(Button::Home));
    stage.play(20);
    assert_eq!(stage.sounding(), [], "nothing hangs outside the editor");
}

#[test]
fn glo_with_home_ends_the_chop_that_plays_again() {
    let mut stage = editor(5);
    stage.play(200);
    stage.turn(FINE, 1);
    stage.play(20);
    assert_eq!(stage.sounding(), [(1, 5)]);
    stage.chord(button(Button::Glo), button(Button::Home));
    stage.play(20);
    assert_eq!(stage.sounding(), [], "nothing hangs outside the editor");
}

#[test]
fn a_changed_chop_reads_only_its_own_samples_again() {
    let mut stage = grid();
    let blocks = |stage: &mut Stage| {
        let mut blocks = 0;
        while stage.interface.prepare(&stage.session) {
            blocks += 1;
        }
        blocks
    };
    blocks(&mut stage);
    assert_eq!(blocks(&mut stage), 0);
    let whole = BREAK_SAMPLES.div_ceil(505);
    stage.chord(white(5), button(Button::Edit));
    blocks(&mut stage);
    stage.turn(FINE, 1);
    assert_eq!(blocks(&mut stage), 0, "the editor shows the same samples");
    stage.tap(button(Button::Home));
    let count = blocks(&mut stage);
    assert!((1..whole / 8).contains(&count), "{count} of {whole} blocks");
}

#[test]
fn the_editor_of_a_chop_that_is_not_set_changes_nothing() {
    let mut stage = Stage::without_breaks();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage.chord(white(2), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    for knob in [START, FINE, ZOOM, SCROLL, Knob::Presets, Knob::Select] {
        stage.turn(knob, 3);
    }
    stage.draw();
    assert_eq!(stage.session.chops().get(2), None);
}

/// Returns the rows of the display that show the part in view of a chop.
fn panel(stage: &Stage) -> Vec<[u8; 2]> {
    stage.drawn_from(0)[32 * 240..204 * 240].to_vec()
}

#[test]
fn a_fine_step_moves_the_edge_on_the_display_at_every_zoom() {
    let mut stage = editor(5);
    stage.turn(Knob::Select, 1);
    for zoom in 0..40 {
        stage.turn(ZOOM, 1);
        let before = panel(&stage);
        stage.turn(FINE, -1);
        assert!(panel(&stage) != before, "after {zoom} detents of zoom");
    }
}

#[test]
fn scrolling_moves_the_view_and_shows_nothing_of_a_chop_outside_it() {
    let mut stage = editor(5);
    stage.turn(ZOOM, 9);
    stage.read_waveforms();
    stage.turn(SCROLL, 2);
    stage.read_waveforms();
    let inside = stage.drawn_from(0)[40 * 240 + 120];
    let first_inside = |stage: &mut Stage| {
        stage.read_waveforms();
        let picture = stage.drawn_from(0);
        picture[40 * 240..41 * 240]
            .iter()
            .position(|pixel| *pixel == inside)
    };
    stage.turn(SCROLL, -6);
    let before = first_inside(&mut stage).unwrap();
    stage.turn(SCROLL, 2);
    let after = first_inside(&mut stage).unwrap();
    assert!(
        after < before,
        "the chop moves to the left: {before} {after}"
    );
    for detents in [-100, 100] {
        for _ in 0..20 {
            stage.turn(SCROLL, detents);
        }
        stage.read_waveforms();
        let picture = panel(&stage);
        let place = picture.iter().position(|pixel| *pixel == inside);
        assert_eq!(place, None, "after {detents} detents");
    }
}

/// Opens the page with the speed of a chop, or the one with its mode.
fn sound_page(number: u8, page: u8) -> Stage {
    let mut stage = grid();
    stage.tap(white(number));
    for _ in 0..=page {
        stage.tap(button(Button::OctaveUp));
    }
    assert_eq!(stage.interface.screen(), Screen::Sound);
    stage
}

fn settings(stage: &Stage, number: u8) -> ChopSettings {
    stage.session.chops().get(number).unwrap().settings()
}

fn undo(stage: &mut Stage) {
    stage.chord(button(Button::Glo), button(Button::OctaveDown));
}

#[test]
fn octaves_lead_from_the_grid_through_the_pages_and_back() {
    let mut stage = grid();
    let up = button(Button::OctaveUp);
    let down = button(Button::OctaveDown);
    stage.tap(up);
    let first = stage.drawn_from(0);
    stage.tap(up);
    let second = stage.drawn_from(0);
    assert!(first != second, "the pages differ");
    stage.tap(up);
    let third = stage.drawn_from(0);
    assert!(second != third, "the pages differ");
    stage.tap(up);
    assert!(stage.drawn_from(0) != third, "the pages differ");
    assert!(!stage.is_lit(up));
    stage.tap(down);
    assert!(stage.drawn_from(0) == third, "OCT- leads back");
    stage.tap(down);
    assert!(stage.drawn_from(0) == second, "OCT- leads back");
    stage.tap(down);
    assert!(stage.drawn_from(0) == first, "OCT- leads back");
    assert!(stage.is_lit(down));
    stage.tap(down);
    assert_eq!(stage.interface.screen(), Screen::Track);
    stage.tap(up);
    stage.tap(button(Button::Home));
    assert_eq!(stage.interface.screen(), Screen::Track);
}

#[test]
fn each_knob_changes_its_value_of_one_chop_and_can_be_undone() {
    let numbers = [
        [
            ChopSettings::SPEED,
            ChopSettings::PITCH,
            ChopSettings::LEVEL,
            ChopSettings::PAN,
        ],
        [
            ChopSettings::SPEED,
            ChopSettings::PITCH,
            ChopSettings::CYCLE,
            ChopSettings::LENGTH,
        ],
        [
            ChopSettings::MODE,
            ChopSettings::FADE_OUT,
            ChopSettings::ATTACK,
            ChopSettings::RELEASE,
        ],
    ];
    let knobs = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
    let choke = (2, Knob::Three, ChopSettings::CHOKE);
    let pages = [0_u8, 1, 3].into_iter().zip(numbers);
    let values = pages.flat_map(|(page, numbers)| {
        let values = knobs.into_iter().zip(numbers);
        values.map(move |(knob, number)| (page, knob, number))
    });
    for (page, knob, number) in values.chain([choke]) {
        let mut stage = sound_page(6, page);
        let before = stage.session.chops().clone();
        let old = settings(&stage, 6);
        let is_highest = old.value(number) == Norm::ONE;
        let detents = if is_highest { -1 } else { 1 };
        stage.turn(knob, detents);
        stage.turn(knob, -detents);
        stage.turn(knob, detents);
        let new = settings(&stage, 6);
        assert_ne!(new, old, "{number}");
        assert_eq!(new.with(number, old.value(number)), old, "{number} alone");
        for other in (0..16).filter(|other| *other != 6) {
            assert_eq!(stage.session.chops().get(other), before.get(other));
        }
        stage.tap(white(9));
        let other_page = if page == 3 {
            Button::OctaveDown
        } else {
            Button::OctaveUp
        };
        stage.tap(button(other_page));
        for _ in 0..3 {
            if settings(&stage, 6) != old {
                undo(&mut stage);
            }
        }
        assert_eq!(*stage.session.chops(), before, "undo of {number}");
        stage.turn(knob, detents);
        assert_ne!(settings(&stage, 6), old, "the undo shows {number}");
        assert_eq!(settings(&stage, 6).with(number, old.value(number)), old);
        assert_eq!(stage.interface.screen(), Screen::Sound);
    }
}

#[test]
fn a_chop_of_a_break_follows_the_tempo_and_plays_to_its_end() {
    let stage = grid();
    for number in 0..16 {
        let settings = settings(&stage, number);
        assert_eq!(settings.speed(), ChopSpeed::Tempo);
        assert_eq!(settings.mode(), ChopMode::Shot);
    }
}

#[test]
fn the_chops_of_the_demo_song_are_stretched_if_there_are_eleven_bars() {
    static DATA: [u8; 193 * 192] = [0; _];
    static BREAKS: LazyLock<[Recording<'static>; 3]> = LazyLock::new(|| {
        [4, 4, 3].map(|bars| {
            let format = SampleFormat::ThreeBit;
            Recording::new(format, &DATA, 22_050.0, 97_000, bars).unwrap()
        })
    });
    let mut session = Session::new();
    session.set_breaks(&*BREAKS);
    vave_ui::fill_with_demo(&mut session).unwrap();
    for number in 0..16 {
        let settings = session.chops().get(number).unwrap().settings();
        assert_eq!(settings.speed(), ChopSpeed::Stretch, "chop {number}");
    }
}

#[test]
fn a_moved_edge_and_another_break_keep_the_settings() {
    let mut stage = sound_page(5, 0);
    stage.turn(Knob::Two, 3);
    let kept = settings(&stage, 5);
    stage.tap(button(Button::Home));
    stage.tap(button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Chop);
    stage.turn(START, 1);
    assert_eq!(settings(&stage, 5), kept);
    stage.turn(Knob::Presets, 1);
    assert_eq!(settings(&stage, 5), kept);
    undo(&mut stage);
    assert_eq!(settings(&stage, 5), kept);
}

#[test]
fn a_fade_out_changes_only_the_end_of_the_waveform() {
    let mut stage = sound_page(5, 3);
    stage.turn(Knob::Two, 1);
    stage.read_waveforms();
    let before = stage.drawn_from(0);
    while settings(&stage, 5).value(ChopSettings::FADE_OUT) < Norm::saturating(13_000) {
        stage.turn(Knob::Two, 1);
    }
    stage.read_waveforms();
    let after = stage.drawn_from(0);
    let is_changed = |column: usize| {
        let rows = 10..130;
        rows.map(|row| row * 240 + column)
            .any(|pixel| before[pixel] != after[pixel])
    };
    assert!(!(0..130).any(is_changed), "the start sounds as before");
    let changed = (160..230).filter(|column| is_changed(*column)).count();
    assert!(changed > 40, "{changed} of 70 columns are smaller");
}

#[test]
fn a_sign_in_the_grid_tells_the_mode_of_a_chop() {
    let mut stage = sound_page(5, 3);
    stage.tap(button(Button::Home));
    stage.read_waveforms();
    let before = stage.drawn_from(0);
    stage.tap(button(Button::Env));
    stage.turn(Knob::One, 1);
    stage.turn(Knob::Three, -100);
    stage.turn(Knob::Four, -100);
    stage.tap(button(Button::Home));
    stage.read_waveforms();
    let after = stage.drawn_from(0);
    let changed = (0..240 * 240).filter(|pixel| before[*pixel] != after[*pixel]);
    let changed: Vec<_> = changed.map(|pixel| (pixel % 240, pixel / 240)).collect();
    let is_in_cell = |(x, y): &(usize, usize)| (61..120).contains(x) && (61..120).contains(y);
    assert!(changed.iter().all(is_in_cell), "{changed:?}");
    let is_in_sign = |(x, y): &(usize, usize)| *x < 84 && *y < 82;
    assert!(changed.iter().filter(|pixel| is_in_sign(pixel)).count() > 20);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChopKey {
    Free,
    Held,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Song {
    Stopped,
    Playing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Turns {
    Made,
    LeftOut,
}

/// Turns a knob on a page of a chop and takes the turns back and forth, unless they are left out.
/// Returns the notes that start in the meantime.
fn starts_during_turns((page, knob): (u8, Knob), key: ChopKey, song: Song, turns: Turns) -> Starts {
    let mut stage = sound_page(5, page);
    if song == Song::Playing {
        stage.tap(button(Button::Play));
    }
    if key == ChopKey::Held {
        stage.press(white(5));
    }
    stage.play(300);
    let before = settings(&stage, 5);
    stage.starts.clear();
    let detents = if (page, knob) == (0, Knob::Three) {
        -1
    } else {
        1
    };
    for _ in 0..2 {
        if turns == Turns::Made {
            stage.turn(knob, detents);
        }
        stage.play(150);
    }
    let after = settings(&stage, 5);
    assert_eq!(
        after != before,
        turns == Turns::Made,
        "page {page}, {knob:?}"
    );
    if key == ChopKey::Held {
        stage.release(white(5));
    }
    for (control, expected) in [(Button::OctaveDown, before), (Button::OctaveUp, after)] {
        if turns == Turns::Made {
            stage.chord(button(Button::Glo), button(control));
        }
        stage.play(150);
        assert_eq!(settings(&stage, 5), expected, "page {page}, {knob:?}");
    }
    stage.starts
}

#[test]
fn no_knob_of_a_chop_starts_it_and_no_undo_does() {
    let knobs = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
    let full_pages = [0, 1, 3].into_iter();
    let turns = full_pages.flat_map(|page| knobs.map(|knob| (page, knob)));
    for knob in turns.chain([(2, Knob::Three)]) {
        for key in [ChopKey::Free, ChopKey::Held] {
            assert_eq!(
                starts_during_turns(knob, key, Song::Stopped, Turns::Made),
                []
            );
            assert_eq!(
                starts_during_turns(knob, key, Song::Playing, Turns::Made),
                starts_during_turns(knob, key, Song::Playing, Turns::LeftOut),
                "{knob:?}, key {key:?}"
            );
        }
    }
}

#[test]
fn an_undo_on_the_settings_page_starts_no_chop() {
    let mut stage = sound_page(5, 1);
    let before = settings(&stage, 5);
    stage.turn(Knob::Two, 1);
    let after = settings(&stage, 5);
    assert_ne!(after, before);
    stage.chord(button(Button::Glo), button(Button::Edit));
    assert_eq!(stage.interface.screen(), Screen::Settings);
    stage.play(300);
    stage.starts.clear();
    for (control, expected) in [(Button::OctaveDown, before), (Button::OctaveUp, after)] {
        stage.chord(button(Button::Glo), button(control));
        stage.play(150);
        assert_eq!(settings(&stage, 5), expected);
    }
    assert_eq!(stage.starts, []);
}

/// Returns the brightest pixel on the card of the cycle.
fn light_of_the_cycle(stage: &Stage) -> u32 {
    let picture = stage.drawn_from(0);
    let rows = picture.as_chunks::<240>().0.iter().skip(170).take(50);
    let pixels = rows.flat_map(|row| &row[124..176]);
    pixels.map(|pixel| brightness(*pixel)).max().unwrap()
}

#[test]
fn the_cycle_is_bright_only_while_a_turn_of_it_changes_the_sound() {
    let mut stage = sound_page(5, 1);
    stage.turn(Knob::One, -3);
    let dim = light_of_the_cycle(&stage);
    stage.turn(Knob::One, 1);
    assert_eq!(light_of_the_cycle(&stage), dim, "Tempo");
    stage.turn(Knob::One, 1);
    let bright = light_of_the_cycle(&stage);
    assert!(bright > dim, "Stretch: {bright} against {dim}");
    stage.turn(Knob::One, 1);
    assert_eq!(settings(&stage, 5).speed(), ChopSpeed::Free);
    assert_eq!(light_of_the_cycle(&stage), dim, "Free");
    for knob in [Knob::Two, Knob::Four] {
        for (detents, expected) in [(1, bright), (-1, dim), (-1, bright), (1, dim)] {
            stage.turn(knob, detents);
            assert_eq!(light_of_the_cycle(&stage), expected, "{knob:?}, {detents}");
        }
        stage.press(button(Button::Lfo));
        stage.turn(knob, 5);
        stage.release(button(Button::Lfo));
        assert_eq!(light_of_the_cycle(&stage), bright, "{knob:?} with an LFO");
        stage.press(button(Button::Lfo));
        stage.turn(knob, -5);
        stage.release(button(Button::Lfo));
        assert_eq!(light_of_the_cycle(&stage), dim, "{knob:?} without an LFO");
    }
}

#[test]
fn the_pages_of_a_chop_that_is_not_set_change_nothing() {
    let mut stage = Stage::without_breaks();
    stage.turn(Knob::Select, 1);
    stage.tap(button(Button::Edit));
    stage.tap(white(2));
    for _ in 0..2 {
        stage.tap(button(Button::OctaveUp));
        assert_eq!(stage.interface.screen(), Screen::Sound);
        for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
            stage.turn(knob, 3);
        }
        stage.draw();
    }
    assert_eq!(stage.session.chops().get(2), None);
}

/// Sets the pitch of the chop on the first page, and returns the picture of its waveform.
fn waveform_at_pitch(stage: &mut Stage, pitch: u16) -> Vec<[u8; 2]> {
    let pitch = Norm::saturating(pitch);
    let mut detents = |step, is_done: fn(Norm, Norm) -> bool| {
        while !is_done(settings(stage, 5).value(ChopSettings::PITCH), pitch) {
            stage.turn(Knob::Two, step);
        }
    };
    detents(-1, |value, pitch| value <= pitch);
    detents(1, |value, pitch| value >= pitch);
    stage.read_waveforms();
    stage.drawn_from(0)[..120 * 240].to_vec()
}

#[test]
fn the_waveform_of_an_envelope_follows_the_speed_up_to_its_limit() {
    let mut stage = sound_page(5, 0);
    stage.turn(Knob::One, -1);
    assert_eq!(settings(&stage, 5).speed(), ChopSpeed::Fixed);
    for _ in 0..3 {
        stage.tap(button(Button::OctaveUp));
    }
    stage.turn(Knob::One, 1);
    stage.turn(Knob::Three, 60);
    for _ in 0..3 {
        stage.tap(button(Button::OctaveDown));
    }
    let mut at = |pitch| waveform_at_pitch(&mut stage, pitch);
    assert!(at(16_384) != at(22_000), "a faster chop has a wider attack");
    assert!(at(30_000) != at(32_000), "the speed is below its limit");
    stage.turn(Knob::One, 1);
    stage.session.command(Command::Tempo(Tempo::MAX));
    stage.play(10);
    assert_eq!(stage.session.tempo(), Tempo::MAX);
    let mut at = |pitch| waveform_at_pitch(&mut stage, pitch);
    assert!(at(30_000) == at(32_000), "the engine plays both alike");
}

/// The length of its note ends a chop only with an envelope.
#[test]
fn only_a_line_shows_the_length_of_a_single_chop_in_shot_mode() {
    let mut second_steps = Vec::new();
    for turns in [0, 1] {
        let mut stage = sound_page(0, 3);
        stage.turn(Knob::One, turns);
        stage.tap(button(Button::Home));
        stage.tap(button(Button::Home));
        let step = ClipStep::new(2).unwrap();
        let pitch = Pitch::Note(NoteNumber::new(0).unwrap());
        let note = Note::new(step, NoteLength::new(480).unwrap(), pitch);
        let id = clip(1, 3);
        stage.session.edit(&Edit::Note(id, note)).unwrap();
        stage.open(1, 3);
        let picture = stage.drawn_from(0);
        let row = 29 * 240 + 55;
        second_steps.push(picture[row + 17] == picture[row + 5]);
    }
    assert_eq!(second_steps, [false, true]);
}

#[test]
fn an_undo_brings_back_each_setting_of_each_chop_and_nothing_else() {
    let mut undone = 0;
    for chop in 0..16 {
        for page in 1..=4 {
            for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                let mut stage = grid();
                stage.tap(white(chop));
                for _ in 0..page {
                    stage.tap(button(Button::OctaveUp));
                }
                assert_eq!(stage.interface.screen(), Screen::Sound);
                let before = (
                    stage.session.sounds().clone(),
                    stage.session.chops().clone(),
                );
                for detents in [3, -6] {
                    stage.turn(knob, detents);
                    if *stage.session.chops() != before.1 {
                        undone += 1;
                        stage.chord(button(Button::Glo), button(Button::OctaveDown));
                    }
                    let after = (
                        stage.session.sounds().clone(),
                        stage.session.chops().clone(),
                    );
                    assert!(after == before, "chop {chop}, page {page}, {knob:?}");
                }
            }
        }
    }
    assert!(undone >= 16 * 12, "{undone} changes");
}

#[test]
fn the_speed_offers_a_stretch_to_the_tempo_and_a_free_one() {
    let mut stage = sound_page(6, 0);
    for speed in [ChopSpeed::Stretch, ChopSpeed::Free, ChopSpeed::Free] {
        stage.turn(Knob::One, 1);
        assert_eq!(settings(&stage, 6).speed(), speed);
    }
    for _ in 0..5 {
        stage.turn(Knob::One, -1);
    }
    assert_eq!(settings(&stage, 6).speed(), ChopSpeed::Fixed);
}

#[test]
fn an_octave_of_the_free_length_has_twelve_detents() {
    let mut stage = sound_page(6, 1);
    for _ in 0..12 {
        stage.turn(Knob::Four, 1);
    }
    let length = settings(&stage, 6).applied(ChopSettings::LENGTH);
    assert!((length - 2.0).abs() < 1e-3, "{length}");
}

#[test]
fn a_detent_moves_the_pitch_of_a_note_by_a_semitone_up_to_the_limit_of_the_engine() {
    let mut stage = Stage::new();
    stage.open(1, 0);
    stage.press(white(2));
    let pitch = |stage: &Stage| {
        let [note] = stage.raw_notes(1, 0)[..] else {
            panic!("one note");
        };
        note.engine_value().number()
    };
    for (detents, expected) in [(7, 7), (-9, -2), (100, 32), (-1, 31), (-100, -32)] {
        stage.turn(Knob::Three, detents);
        assert_eq!(pitch(&stage), expected);
    }
    stage.tap(button(Button::Edit));
    let low = stage.drawn_from(0);
    stage.turn(Knob::Three, 32);
    assert_eq!(pitch(&stage), 0);
    assert!(stage.drawn_from(0) != low, "the page shows the pitch");
}
