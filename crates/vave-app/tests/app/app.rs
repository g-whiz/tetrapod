use core::cell::Cell;

use vave_app::{App, BLOCK_FRAMES, Block, Input, PacketKind, Storage, Time};
use vave_kernels::Probes;

const PLAY: u8 = 39;
/// The ticks of the 24 MHz crystal that a block lasts.
const BLOCK_TICKS: u32 = 139_264;

thread_local! {
    static TICKS: Cell<u32> = const { Cell::new(0) };
    /// The ticks that pass between two reads of the clock.
    static PACE: Cell<u32> = const { Cell::new(7) };
}

fn ticks() -> u32 {
    TICKS.set(TICKS.get().wrapping_add(PACE.get()));
    TICKS.get()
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
fn a_knob_that_turns_all_the_time_does_not_stop_the_pictures() {
    const SELECT: u8 = 0;
    const PRESETS: u8 = 1;
    const EDIT: u8 = 33;
    let mut app = new_app();
    let send = |app: &mut App, kind: PacketKind, number: u8, detents: u8, now: Time| {
        let input = Input::from_packet([kind as u8, number, detents, 0]).unwrap();
        app.take(input, now);
    };
    let start = Time::from_millis(0);
    send(&mut app, PacketKind::Turn, SELECT, 1, start);
    tap(&mut app, EDIT, start);
    send(&mut app, PacketKind::Press, 0, 0, start);
    tap(&mut app, EDIT, start);
    send(&mut app, PacketKind::Release, 0, 0, start);
    draw(&mut app, start);
    let mut regions = 0;
    for (turn, detents) in (0..20).zip([1, 0xff].into_iter().cycle()) {
        for step in 0..100 {
            let now = Time::from_millis(100 + 100 * turn + step);
            if step == 0 {
                send(&mut app, PacketKind::Turn, PRESETS, detents, now);
            }
            app.draw_next(now, |_| regions += 1);
        }
    }
    assert!(regions > 100, "{regions} regions in 20 turns");
}

#[test]
fn the_light_of_play_follows_the_song() {
    let mut app = new_app();
    let is_on = |app: &App| app.lights(Time::from_millis(0)).on[1] & 1 << (PLAY - 32) != 0;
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
    let report = app.take_load();
    assert_eq!((report.mean_permille, report.slowest_permille), (0, 500));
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
fn the_longest_input_and_the_longest_step_of_a_picture_are_reported() {
    let mut app = new_app();
    assert_eq!(app.take_load().values, [0; 4]);
    for pace in [100, 7] {
        PACE.set(pace);
        app.take(Input::Volume(0.5), Time::from_millis(0));
    }
    assert_eq!(app.take_load().values, [100, 0, 0, 0]);
    PACE.set(200);
    app.draw_next(Time::from_millis(0), |_| {});
    PACE.set(7);
    draw(&mut app, Time::from_millis(0));
    assert_eq!(app.take_load().values, [0, 200, 0, 0]);
    assert_eq!(app.take_load().values, [0; 4]);
}

#[test]
fn a_late_block_takes_a_voice_from_the_pads() {
    let song = |late: usize| {
        let mut app = new_app();
        app.play_demo(Time::from_millis(1));
        for _ in 0..late {
            app.give_way();
        }
        let mut blocks = vec![[[0; 2]; BLOCK_FRAMES]; 400];
        for block in &mut blocks {
            app.render(block);
        }
        blocks
    };
    let (whole, thinner) = (song(0), song(3));
    assert!(thinner.iter().flatten().any(|frame| *frame != [0; 2]));
    let is_same = whole == thinner;
    assert!(!is_same);
}

/// Lets the application measure for `calls`, with a display if `draws`. Returns the 5 values of
/// each report in one row, after a check of the numbers of the reports.
fn measure(calls: u32, draws: bool) -> (u32, Vec<u32>) {
    const REPORTS: u32 = 109;
    let mut app = new_app();
    app.play_demo(Time::from_millis(1));
    app.play_demo(Time::from_millis(2));
    for call in 0..calls {
        let now = Time::from_millis(3 + call);
        app.advance(now);
        if draws {
            app.draw_next(now, |_| {});
        }
    }
    assert_eq!(loudest(&mut app, 100), 0);
    let reports: Vec<_> = (0..REPORTS).map(|_| app.take_load()).collect();
    let rounds = reports[0].values[0] >> 8;
    let mut values = Vec::new();
    for (number, report) in (0..).zip(&reports) {
        let [first, others @ ..] = report.values;
        assert_eq!((first & 0xff, first >> 8), (number, rounds));
        values.extend(others);
        let times = [report.mean_permille, report.slowest_permille].map(u32::from);
        values.extend([report.blocks, times[0] << 14 | times[1]]);
    }
    assert_eq!(app.take_load().values[0] & 0xff, 0);
    (rounds, values)
}

const VALUES_OF_CASES: usize = 162;

#[test]
fn the_second_demo_measures_songs_and_reports_their_parts_in_turn() {
    const PARTS: usize = 11;
    let (rounds, values) = measure(1_400, true);
    assert!(rounds >= 2);
    let time_of_reads = |reads: u32| [16 * reads, 16 * reads, reads].map(|part| part * PACE.get());
    let (groups, _) = values[..VALUES_OF_CASES].as_chunks::<3>();
    let (songs, others) = groups.split_at(4 * PARTS);
    for song in songs.as_chunks::<PARTS>().0 {
        for (values, reads) in song.iter().zip([2, 6, 8, 1, 1, 1, 1, 1, 1, 1, 1]) {
            assert_eq!(*values, time_of_reads(reads));
        }
    }
    assert_eq!(others[0], time_of_reads(1));
    for stage in &others[1..9] {
        assert_eq!(*stage, [16 * PACE.get(); 3]);
    }
    assert_eq!(others[9], [128 * PACE.get(), 128 * PACE.get(), 0]);
}

#[test]
fn every_case_has_its_own_value_after_those_of_the_songs() {
    const PARTIAL: usize = 16;
    let (_, values) = measure(1_400, true);
    let cases = 2 * Probes::COUNT + Probes::BESIDE_TRANSFER.len() + PARTIAL;
    let (cases, rest) = values[VALUES_OF_CASES..].split_at(cases);
    assert!(cases.iter().all(|value| *value == 16 * PACE.get()));
    assert!(rest.len() < 5 && rest.iter().all(|value| *value == 0));
}

#[test]
fn a_broken_display_leaves_only_the_cases_beside_a_transfer_without_a_time() {
    let (rounds, values) = measure(2_200, false);
    assert!(rounds >= 1);
    let first = VALUES_OF_CASES + Probes::COUNT;
    let missing = first..first + Probes::BESIDE_TRANSFER.len();
    assert!(values[missing.clone()].iter().all(|value| *value == 0));
    assert_ne!((values[missing.start - 1], values[missing.end]), (0, 0));
}
