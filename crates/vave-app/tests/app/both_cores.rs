use core::cell::Cell;
use std::thread;

use vave_app::{App, BothCores, Cores, Job};

use crate::app::new_app;

const REPORTS: u32 = 20;
/// 4 songs with 5 parts of 3 values each.
const PAIRS: usize = 4 * 5 * 3;
const ALONE: usize = PAIRS + 4 * 4 * 2;
const WRONG: usize = ALONE + 4;
const ROUNDS: u32 = 20;
/// Each piece of work takes as long as one read of the clock.
const THERE_TICKS: u32 = 5;
const HERE_TICKS: u32 = 7;

/// Runs the work of the second processor on a thread.
struct Threads {
    joins: u32,
    /// The join from which on the second processor never finishes.
    lost_at: Option<u32>,
}

impl Threads {
    const WORKING: Self = Self {
        joins: 0,
        lost_at: None,
    };
}

impl Cores<Job<'_, '_>> for Threads {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_, '_>) -> bool {
        self.joins += 1;
        if self.lost_at.is_some_and(|lost| self.joins >= lost) {
            here();
            return false;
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
}

#[test]
fn a_second_processor_that_is_lost_ends_the_measurement() {
    let mut app = new_app();
    let mut cores = Threads {
        lost_at: Some(100),
        ..Threads::WORKING
    };
    assert_eq!(
        run(&mut app, &mut cores),
        BothCores::Ended { wrong_blocks: 0 }
    );
    assert_eq!(cores.joins, 100);
    assert!(!app.begin_split());
}
