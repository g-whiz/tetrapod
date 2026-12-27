use vave_app::{App, Input, PanelLights, Time};
use vave_kernels::Probes;

use crate::app::{PACE, PLAY, draw, loudest, new_app, tap};

const REPORTS: u32 = 109;
/// The parts of a song.
const PARTS: usize = 11;
/// The numbers of the first values that do not belong to a song.
const LOOP: usize = 4 * 3 * PARTS;
const PAIR: usize = LOOP + 27;
const CASES: usize = PAIR + 3;
const BESIDE_TRANSFER: usize = CASES + Probes::COUNT;
const PARTIAL: usize = BESIDE_TRANSFER + Probes::BESIDE_TRANSFER.len();
const SMALLEST: usize = PARTIAL + 16;
const END: usize = SMALLEST + Probes::COUNT;

/// The calls of a round without a display, in which each case beside a transfer waits for
/// 201 calls, and the numbers of some of them.
const ROUND: u32 = LAST_CALLS + 7;
const BLOCK_3_OF_SONG_1: u32 = 9 + 1 + 3;
const LOOP_CALL: u32 = 40;
const FIRST_CASE_CALL: u32 = 41;
const FIRST_WAIT_CALL: u32 = FIRST_CASE_CALL + 180;
const LAST_CALLS: u32 = FIRST_WAIT_CALL + 201 * 5;
const _: () = assert!(Probes::COUNT == 180 && Probes::BESIDE_TRANSFER.len() == 5);

/// Lets an instrument measure. Only one of them can do it in a process, and each test has a
/// process of its own.
fn start(app: &mut App) {
    app.play_demo(Time::from_millis(1));
    app.play_demo(Time::from_millis(2));
}

fn measuring_app() -> App {
    let mut app = new_app();
    start(&mut app);
    app
}

/// Lets the time pass for `calls`. `pace` returns the pace of the clock in each call.
fn advance(app: &mut App, calls: u32, pace: impl Fn(u32) -> u32) {
    for call in 0..calls {
        PACE.set(pace(call));
        app.advance(Time::from_millis(3 + call));
    }
}

/// The same with a display and a steady clock. In the cases beside a transfer, its pace is 50
/// for the first one, 51 for the second one, and so on.
fn advance_and_draw(app: &mut App, calls: u32) {
    let mut cases = (50..).take(Probes::BESIDE_TRANSFER.len()).cycle();
    let mut pace = cases.next().unwrap();
    for call in 0..calls {
        let now = Time::from_millis(3 + call);
        PACE.set(7);
        app.advance(now);
        PACE.set(pace);
        app.draw_next(now, |_| pace = cases.next().unwrap());
    }
    PACE.set(7);
}

/// Returns the finished rounds and the 5 values of each report in one row, after a check of
/// the numbers of the reports.
fn results(app: &mut App) -> (u32, Vec<u32>) {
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
    assert!(values[END..].iter().all(|value| *value == 0));
    (rounds, values)
}

/// Returns the three values of a part of a song.
fn part(values: &[u32], song: usize, part: usize) -> [u32; 3] {
    let (groups, _) = values.as_chunks::<3>();
    groups[song * PARTS + part]
}

#[test]
fn the_second_demo_measures_songs_and_reports_their_parts_in_turn() {
    let mut app = measuring_app();
    advance_and_draw(&mut app, 1_400);
    assert_eq!(loudest(&mut app, 100), 0);
    let (rounds, values) = results(&mut app);
    assert!(rounds >= 2);
    let time_of_reads = |reads: u32| [16 * 7 * reads, 16 * 7 * reads, 7 * reads];
    for song in 0..4 {
        for (number, reads) in [2, 6, 8, 1, 1, 1, 1, 1, 1, 1, 1].into_iter().enumerate() {
            assert_eq!(part(&values, song, number), time_of_reads(reads));
        }
    }
    assert_eq!(values[LOOP..][..3], time_of_reads(1));
    assert!(values[LOOP + 3..PAIR].iter().all(|value| *value == 16 * 7));
    assert_eq!(values[PAIR..CASES], [16 * 7 * 8, 16 * 7 * 8, 0]);
}

#[test]
fn mean_slowest_and_largest_times_are_told_apart() {
    let mut app = measuring_app();
    advance(&mut app, 2 * ROUND, |call| {
        match (call / ROUND, call % ROUND) {
            (0, BLOCK_3_OF_SONG_1) => 20,
            (_, BLOCK_3_OF_SONG_1) => 31,
            (0, LOOP_CALL) => 5,
            (_, LOOP_CALL) => 12,
            _ => 7,
        }
    });
    let (rounds, values) = results(&mut app);
    assert_eq!(rounds, 2);
    let (steady, slow) = (16 * 7, 16 * 51 / 2);
    assert_eq!(part(&values, 1, 2), [7 * steady + slow, 8 * slow, 8 * 31]);
    assert_eq!(part(&values, 1, 3), [(7 * steady + slow) / 8, slow, 31]);
    assert_eq!(part(&values, 0, 3), [steady, steady, 7]);
    assert_eq!(part(&values, 2, 3), [steady, steady, 7]);
    assert_eq!(values[LOOP..][..3], [16 * 17 / 2, 16 * 5, 12]);
}

#[test]
fn every_case_has_its_mean_and_its_smallest_time_at_its_place() {
    let mut app = measuring_app();
    let case = |call: u32| {
        (FIRST_CASE_CALL..FIRST_WAIT_CALL)
            .contains(&call)
            .then(|| call - FIRST_CASE_CALL)
    };
    advance(&mut app, 2 * ROUND, |call| match case(call % ROUND) {
        Some(case) => 10 + case + 5 * (call / ROUND),
        None => 7,
    });
    let (rounds, values) = results(&mut app);
    assert_eq!(rounds, 2);
    for (case, place) in (0..).zip(0..Probes::COUNT) {
        assert_eq!(values[CASES + place], 16 * (10 + case) + 40);
        assert_eq!(values[SMALLEST + place], 16 * (10 + case));
    }
    assert!(
        values[PARTIAL..SMALLEST]
            .iter()
            .all(|value| *value == 16 * 7)
    );
}

#[test]
fn every_case_beside_a_transfer_has_its_own_time_also_after_a_whole_picture() {
    let mut app = new_app();
    draw(&mut app, Time::from_millis(0));
    start(&mut app);
    advance_and_draw(&mut app, 700);
    let (rounds, values) = results(&mut app);
    assert!(rounds >= 1);
    assert_eq!(values[BESIDE_TRANSFER..PARTIAL], [800, 816, 832, 848, 864]);
}

#[test]
fn a_broken_display_leaves_only_the_cases_beside_a_transfer_without_a_time() {
    let mut app = measuring_app();
    advance(&mut app, ROUND, |_| 7);
    let (rounds, values) = results(&mut app);
    assert_eq!(rounds, 1);
    assert!(
        values[BESIDE_TRANSFER..PARTIAL]
            .iter()
            .all(|value| *value == 0)
    );
    assert_eq!(
        [BESIDE_TRANSFER - 1, PARTIAL].map(|place| values[place]),
        [16 * 7; 2]
    );
}

#[test]
fn an_instrument_that_measures_takes_no_input_and_shows_no_light() {
    let mut app = measuring_app();
    advance(&mut app, 50, |_| 7);
    let now = Time::from_millis(100);
    app.play_demo(now);
    tap(&mut app, PLAY, now);
    app.take(Input::Volume(1.0), now);
    assert_eq!(app.lights(now), PanelLights::default());
    assert_eq!(loudest(&mut app, 100), 0);
    advance(&mut app, ROUND - 50, |_| 7);
    assert_eq!(results(&mut app).0, 1);
}

#[test]
fn a_second_instrument_plays_on_when_it_cannot_measure() {
    let _measuring = measuring_app();
    let mut app = measuring_app();
    assert_eq!(app.take_load().values, [0; 4]);
    assert!(loudest(&mut app, 400) > 1 << 18);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn the_results_stay_after_400_rounds() {
    let mut app = measuring_app();
    advance(&mut app, 400 * ROUND, |_| 7);
    let (rounds, values) = results(&mut app);
    assert_eq!(rounds, 400);
    advance(&mut app, 2 * ROUND, |_| 100);
    assert_eq!(results(&mut app), (rounds, values));
    assert!(!app.draw_next(Time::from_millis(0), |_| {}));
}
