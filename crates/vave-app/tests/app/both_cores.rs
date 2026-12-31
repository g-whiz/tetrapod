use core::cell::Cell;
use core::ops::RangeInclusive;
use std::thread;

use vave_app::{App, BLOCK_FRAMES, BothCores, Cores, Job};
use vave_engine::ReverbPlace;
use vave_kernels::{PlayedSong, SongPlayer};

use crate::app::new_app;

const REPORTS: u32 = 90;
const SONGS: usize = 5;
/// Each song has 5 parts of 3 values each.
const PAIRS: usize = SONGS * 5 * 3;
const ALONE: usize = PAIRS + 4 * 4 * 2;
const WRONG: usize = ALONE + 4;
/// The values of the songs that are divided by instrument: 2 places of the reverb, and 5
/// parts of 3 values each.
const DIVIDED: usize = WRONG + 1;
/// The songs whose tracks change the processor in every block: the wrong blocks, and then each song
/// on 2 processors with 4 tracks of 3 values each.
const MOVED_WRONG: usize = DIVIDED + SONGS * 2 * 5 * 3;
const MOVED: usize = MOVED_WRONG + 1;
/// The time before the first exchange of the demo song, and the times of the reads.
const DEMO: usize = MOVED + SONGS * 2 * 4 * 3;
/// The whole block of each song with 3 values for the fixed division and 3 for the one by the patches,
/// and then the number of the latter for each song.
const WHOLE: usize = DEMO + 4;
const KEPT: usize = WHOLE + SONGS * 2 * 3;
/// The block of the demo song that takes longest before its first exchange, and the time and the
/// number of the longest one after its start.
const LONGEST: usize = KEPT + SONGS;
/// The same for the songs that only compare these two divisions.
const COMPARED: usize = LONGEST + 3;
const COMPARED_KEPT: usize = COMPARED + PlayedSong::COMPARED.len() * 2 * 3;
/// The joins of the demo song, which the measurement plays before the first song.
const DEMO_JOINS: u32 = 1024;
const ROUNDS: u32 = 8;
/// Each piece of work takes as long as one read of the clock.
const THERE_TICKS: u32 = 5;
const HERE_TICKS: u32 = 7;

/// Runs the work of the second processor on a thread.
struct Threads {
    joins: u32,
    /// The join from which on the second processor never finishes.
    lost_at: Option<u32>,
    /// The joins in which the second processor says that it has finished, but does nothing.
    idle: RangeInclusive<u32>,
}

impl Threads {
    const WORKING: Self = Self {
        joins: 0,
        lost_at: None,
        idle: 0..=0,
    };
}

impl Cores<Job<'_, '_>> for Threads {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_, '_>) -> bool {
        self.joins += 1;
        if self.lost_at.is_some_and(|lost| self.joins >= lost) {
            here();
            return false;
        }
        if self.idle.contains(&self.joins) {
            here();
            return true;
        }
        thread::scope(|scope| {
            scope.spawn(|| {
                let ticks = Cell::new(0);
                there.run(|| ticks.replace(ticks.get() + THERE_TICKS));
            });
            here();
        });
        true
    }
}

fn values(app: &mut App) -> (u32, Vec<u32>) {
    let mut rounds = 0;
    let mut values = Vec::new();
    for number in 0_u32..REPORTS {
        let report = app.take_load();
        let [head, first, second, third] = report.values;
        assert_eq!(head & 0xff, number);
        rounds = head >> 8;
        let last = u32::from(report.mean_permille) << 14 | u32::from(report.slowest_permille);
        values.extend([first, second, third, report.blocks, last]);
    }
    (rounds, values)
}

fn run(app: &mut App, cores: &mut impl for<'a, 'b> Cores<Job<'a, 'b>>) -> BothCores {
    assert!(app.begin_split());
    loop {
        match app.step_split(cores) {
            BothCores::Runs => {}
            other => return other,
        }
    }
}

#[test]
fn both_processors_render_the_songs_as_one_does() {
    let mut app = new_app();
    let mut cores = Threads::WORKING;
    let ended = run(&mut app, &mut cores);
    assert_eq!(ended, BothCores::Ended { wrong_blocks: 0 });
    for _ in 0..4 {
        app.step_split(&mut cores);
    }
    let (rounds, values) = values(&mut app);
    assert_eq!(rounds, ROUNDS);
    assert_eq!(values[WRONG], 0);
    for (number, part) in values[..PAIRS].chunks(3).enumerate() {
        let there = number % 5 >= 3;
        let expected = if there { THERE_TICKS } else { HERE_TICKS };
        assert!(part[0] >= 16 * expected, "part {number}: {part:?}");
        assert!(part[1] >= part[0] && 16 * part[2] >= part[1], "{part:?}");
    }
    for (number, pair) in values[PAIRS..ALONE].chunks(2).enumerate() {
        assert!(pair[0] > 0, "pair {number}: {pair:?}");
        assert!(number >= 4 || pair[1] == 0, "pair {number}: {pair:?}");
    }
    assert!(values[ALONE..WRONG].iter().all(|time| *time > 0));
    for (number, part) in values[DIVIDED..MOVED_WRONG].chunks(3).enumerate() {
        let is_reverb_there = number / 5 % 2 == 1;
        let ticks = match number % 5 {
            0 => 7 * HERE_TICKS,
            1 => 3 * HERE_TICKS,
            2 => 3 * THERE_TICKS,
            3 if is_reverb_there => THERE_TICKS,
            _ => HERE_TICKS,
        };
        let ticks = [16 * ticks, 16 * ticks, ticks];
        assert_eq!(part, ticks, "divided part {number}");
    }
    assert_eq!(values[MOVED_WRONG], 0);
    for (number, track) in values[MOVED..DEMO].chunks(3).enumerate() {
        let is_there = number / 4 % 2 == 1;
        let ticks = if is_there { THERE_TICKS } else { HERE_TICKS };
        assert_eq!(track, [16 * ticks, 16 * ticks, ticks], "track {number}");
    }
    let [mean, largest, near, far, ..] = values[DEMO..] else {
        panic!("the last values are missing");
    };
    assert_eq!([mean, largest], [16 * HERE_TICKS, HERE_TICKS]);
    assert_eq!([near, far], [16 * HERE_TICKS; 2]);
    let compared = values[WHOLE..KEPT].chunks(3);
    let compared = compared.chain(values[COMPARED..COMPARED_KEPT].chunks(3));
    for (number, part) in compared.enumerate() {
        if number % 2 == 0 {
            let ticks = 7 * HERE_TICKS;
            assert_eq!(part, [16 * ticks, 16 * ticks, ticks], "fixed part {number}");
        } else {
            assert!(part[0] >= 16 * 4 * HERE_TICKS, "{part:?}");
            assert!(part[1] >= part[0] && 16 * part[2] >= part[1], "{part:?}");
        }
    }
    for (number, song) in values[KEPT..LONGEST].iter().zip(PlayedSong::ON_BOTH_CORES) {
        assert_eq!(*number, SongPlayer::kept_division(song).number().into());
    }
    let [longest, later, place] = values[LONGEST..COMPARED] else {
        panic!("three values belong to the demo song");
    };
    assert!(longest < DEMO_JOINS && (16..DEMO_JOINS).contains(&place));
    assert!(later > 0 && later <= values[DEMO + 1]);
    let kept = PlayedSong::COMPARED.map(|song| SongPlayer::kept_division(song).number().into());
    assert_eq!(
        values[COMPARED_KEPT..],
        [kept[0], kept[1], kept[2], 0, 0, 0, 0]
    );
}

/// Returns the joins of a block of the first song with the division by its patches.
fn joins_of_kept_block() -> u32 {
    let division = SongPlayer::kept_division(PlayedSong::Busy);
    let is_beside = division.reverb() == ReverbPlace::SecondBesideSum;
    let has_tracks = division.are_second().contains(&true);
    u32::from(has_tracks || division.reverb() == ReverbPlace::Second) + u32::from(is_beside)
}

/// Returns the joins of the first song in which each block has another division than the one
/// before. In this round, every other one of its 8 blocks leaves nothing to the second processor,
/// and the others have 2 joins and 1 in turn. Once a job did nothing, all later
/// blocks are wrong too.
fn moving_joins() -> RangeInclusive<u32> {
    let before = *DIVIDED_JOINS.end() + 8 * joins_of_kept_block();
    before + 1..=before + 6
}

#[test]
fn a_wrong_block_after_a_change_of_the_processor_has_a_count_of_its_own() {
    let mut app = new_app();
    let mut cores = Threads {
        idle: moving_joins(),
        ..Threads::WORKING
    };
    let ended = run(&mut app, &mut cores);
    assert_eq!(ended, BothCores::Ended { wrong_blocks: 7 });
    let (_, values) = values(&mut app);
    assert_eq!([values[WRONG], values[MOVED_WRONG]], [7, 7]);
}

/// The joins of the first song with its tracks divided by instrument, for both places of the reverb,
/// and then with the fixed division, which are 8 joins for each of the three.
const DIVIDED_JOINS: RangeInclusive<u32> = DEMO_JOINS + 17..=DEMO_JOINS + 40;

#[test]
fn a_wrong_block_counts_also_when_no_track_changes_the_processor() {
    let mut app = new_app();
    let mut cores = Threads {
        idle: DIVIDED_JOINS,
        ..Threads::WORKING
    };
    let ended = run(&mut app, &mut cores);
    assert_eq!(ended, BothCores::Ended { wrong_blocks: 24 });
    let (_, values) = values(&mut app);
    assert_eq!([values[WRONG], values[MOVED_WRONG]], [24, 0]);
}

#[test]
fn a_loss_while_both_processors_mix_ends_the_measurement() {
    assert_loss_ends_the_measurement(DEMO_JOINS + 10);
}

#[test]
fn a_loss_beside_the_reverb_ends_the_measurement() {
    assert_loss_ends_the_measurement(DEMO_JOINS + 20);
}

#[test]
fn a_loss_during_the_reverb_ends_the_measurement() {
    assert_loss_ends_the_measurement(DEMO_JOINS + 28);
}

#[test]
fn a_loss_of_the_tracks_before_the_sum_ends_the_measurement() {
    assert_loss_ends_the_measurement(DEMO_JOINS + 43);
}

#[test]
fn a_loss_beside_the_sum_ends_the_measurement() {
    assert_loss_ends_the_measurement(DEMO_JOINS + 44);
}

#[test]
fn a_loss_in_a_later_song_ends_the_measurement() {
    assert_loss_ends_the_measurement(DEMO_JOINS + 100);
}

#[test]
fn a_loss_after_a_change_of_the_processor_ends_the_measurement() {
    assert_loss_ends_the_measurement(moving_joins().start() + 2);
}

/// Loses the second processor at a join. The measurement starts once in each program, so each
/// join needs a test of its own.
#[track_caller]
fn assert_loss_ends_the_measurement(join: u32) {
    let mut app = new_app();
    let mut cores = Threads {
        lost_at: Some(join),
        ..Threads::WORKING
    };
    assert_eq!(
        run(&mut app, &mut cores),
        BothCores::Ended { wrong_blocks: 0 }
    );
    assert_eq!(cores.joins, join);
    assert!(!app.begin_split());
    let mut second = new_app();
    assert!(!second.begin_split(), "a program measures once");
}

#[test]
fn nobody_hears_the_demo_song_of_the_measurement() {
    let mut app = new_app();
    let mut cores = Threads::WORKING;
    assert!(app.begin_split());
    for _ in 0..200 {
        assert_eq!(app.step_split(&mut cores), BothCores::Runs);
        let mut block = [[1; 2]; BLOCK_FRAMES];
        app.render(&mut block, &mut cores);
        assert_eq!(block, [[0; 2]; BLOCK_FRAMES]);
    }
    assert_eq!(cores.joins, 200, "only the measurement plays blocks");
}
