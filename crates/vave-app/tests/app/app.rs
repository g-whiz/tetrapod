use core::sync::atomic::{AtomicU32, Ordering};

use vave_app::{App, BLOCK_FRAMES, Block, Input, PacketKind, Storage, Time};

const PLAY: u8 = 39;
/// The ticks of the 24 MHz crystal that a block lasts.
const BLOCK_TICKS: u32 = 139_264;

/// A clock that advances by 7 ticks each time it is read.
fn ticks() -> u32 {
    static TICKS: AtomicU32 = AtomicU32::new(0);
    TICKS.fetch_add(7, Ordering::Relaxed)
}

fn new_app() -> App {
    App::new(Box::leak(Box::new(Storage::new())), ticks)
}

fn tap(app: &mut App, number: u8, now: Time) {
    for kind in [PacketKind::Press, PacketKind::Release] {
        let input = Input::from_packet([kind as u8, number, 0, 0]).unwrap();
        app.take(input, now);
    }
}

fn loudest(app: &mut App, blocks: usize) -> u32 {
    let mut block: Block = [[0; 2]; BLOCK_FRAMES];
    let mut loudest = 0;
    for _ in 0..blocks {
        app.render(&mut block);
        let sizes = block.iter().flatten().map(|sample| sample.unsigned_abs());
        loudest = loudest.max(sizes.max().unwrap());
    }
    loudest
}

/// Draws until the picture is complete, and returns the number of its regions.
fn draw(app: &mut App, now: Time) -> usize {
    let mut regions = 0;
    let steps = (0..1_000).take_while(|_| app.draw_next(now, |_| regions += 1));
    assert!(steps.count() < 1_000, "the picture never ends");
    regions
}

#[test]
fn the_song_plays_after_a_scene_is_started_and_not_before() {
    let mut app = new_app();
    assert!(app.has_whole_demo());
    assert_eq!(loudest(&mut app, 100), 0);
    app.play_demo(Time::from_millis(1));
    assert!(loudest(&mut app, 400) > 1 << 18);
    app.take(Input::Volume(0.0), Time::from_millis(2));
    loudest(&mut app, 100);
    assert_eq!(loudest(&mut app, 100), 0);
}

#[test]
fn samples_have_24_bits() {
    let mut app = new_app();
    app.play_demo(Time::from_millis(1));
    assert!(loudest(&mut app, 2_000) < 1 << 23);
}

#[test]
fn a_picture_is_drawn_once_in_40_ms_and_only_where_it_changed() {
    let mut app = new_app();
    assert!(draw(&mut app, Time::from_millis(0)) >= 30);
    assert!(!app.draw_next(Time::from_millis(39), |_| {}));
    assert_eq!(draw(&mut app, Time::from_millis(40)), 0);
}

#[test]
fn the_light_of_play_follows_the_song() {
    let mut app = new_app();
    let is_on = |app: &App| app.lights(Time::from_millis(0))[1] & 1 << (PLAY - 32) != 0;
    assert!(!is_on(&app));
    tap(&mut app, PLAY, Time::from_millis(0));
    loudest(&mut app, 4);
    app.advance(Time::from_millis(10));
    assert!(is_on(&app));
}

#[test]
fn the_load_is_reported_by_the_second() {
    let mut app = new_app();
    app.note_block(BLOCK_TICKS / 2);
    app.note_block(BLOCK_TICKS / 4);
    app.give_way();
    app.advance(Time::from_millis(999));
    assert_eq!(app.take_load().mean_permille, 0);
    app.note_block(BLOCK_TICKS / 4);
    draw(&mut app, Time::from_millis(999));
    app.advance(Time::from_millis(1_000));
    let report = app.take_load();
    assert_eq!((report.mean_permille, report.slowest_permille), (333, 250));
    assert_eq!((report.late_blocks, report.pictures), (1, 1));
    assert_eq!(report.blocks, 3);
    assert_eq!(app.take_load().slowest_permille, 0);

    app.advance(Time::from_millis(2_000));
    let report = app.take_load();
    assert_eq!((report.mean_permille, report.pictures), (0, 0));
    app.note_block(u32::MAX);
    assert_eq!(app.take_load().slowest_permille, 30_840);
}

#[test]
fn the_parts_of_the_main_loop_are_timed() {
    let mut app = new_app();
    assert_eq!(app.take_load().values, [0; 4]);
    tap(&mut app, PLAY, Time::from_millis(0));
    let [input, drawing, ..] = app.take_load().values;
    assert!(input >= 7 && drawing == 0);
    draw(&mut app, Time::from_millis(0));
    let [input, drawing, ..] = app.take_load().values;
    assert!(input == 0 && drawing >= 7);
}

#[test]
fn a_command_returns_the_number_of_blocks() {
    let mut app = new_app();
    for _ in 0..130 {
        app.note_block(1);
    }
    let content = app.take_message(0x40).expect("the command has an answer");
    assert_eq!(content[..6], [0x40, 0, 0, 1, 2, 0]);
    assert_eq!(app.take_message(0x41), None);
}
