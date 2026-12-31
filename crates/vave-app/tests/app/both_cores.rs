use core::cell::Cell;
use core::ops::RangeInclusive;
use std::thread;

use vave_app::{App, BothCores, Cores, Job};

use crate::app::new_app;

const REPORTS: u32 = 44;
/// 4 songs with 5 parts of 3 values each.
const PAIRS: usize = 4 * 5 * 3;
const ALONE: usize = PAIRS + 4 * 4 * 2;
const WRONG: usize = ALONE + 4;
/// The values of the songs that are divided as in the firmware: 4 songs, 2 places of the
/// reverb, and 5 parts of 3 values each.
const DIVIDED: usize = WRONG + 1;
const ROUNDS: u32 = 20;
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
    for (number, part) in values[DIVIDED..][..4 * 2 * 5 * 3].chunks(3).enumerate() {
        let is_reverb_there = number / 5 % 2 == 1;
        let ticks = match number % 5 {
            0 => 4 * HERE_TICKS,
            2 => THERE_TICKS,
            3 if is_reverb_there => THERE_TICKS,
            _ => HERE_TICKS,
        };
        let ticks = [16 * ticks, 16 * ticks, ticks];
        assert_eq!(part, ticks, "divided part {number}");
    }
}

/// The joins of the first song in which the tracks and the reverb are where the firmware has
/// them, with 8 joins for each place of the reverb.
const DIVIDED_JOINS: RangeInclusive<u32> = 17..=32;

#[test]
fn a_wrong_block_counts_also_when_it_is_divided_as_in_the_firmware() {
    let mut app = new_app();
    let mut cores = Threads {
        idle: DIVIDED_JOINS,
        ..Threads::WORKING
    };
    let ended = run(&mut app, &mut cores);
    assert_eq!(ended, BothCores::Ended { wrong_blocks: 16 });
    let (_, values) = values(&mut app);
    assert_eq!(values[WRONG], 16);
}

#[test]
fn a_loss_while_both_processors_mix_ends_the_measurement() {
    assert_loss_ends_the_measurement(10);
}

#[test]
fn a_loss_beside_the_reverb_ends_the_measurement() {
    assert_loss_ends_the_measurement(20);
}

#[test]
fn a_loss_during_the_reverb_ends_the_measurement() {
    assert_loss_ends_the_measurement(28);
}

#[test]
fn a_loss_in_a_later_song_ends_the_measurement() {
    assert_loss_ends_the_measurement(100);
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
}
