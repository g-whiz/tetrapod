extern crate alloc;

use alloc::{collections::BTreeSet, rc::Rc};
use core::{cell::RefCell, time::Duration};
use std::io::ErrorKind;

use vave_recovery::{SecondCoreAnswer, SecondCoreStart, Step, StepOutcome, StepReport};
use vave_unit::{Computer as _, Outcome};

use crate::fake::{ALIVE, Fake, KEEP_ALIVE, STATUS_REQUEST, TEST_STATUS, World};

const DOWNLOAD_MODE: [u8; 6] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];
const HALVES: [[u8; 6]; 2] = [
    [0xf0, 0x7d, 0x56, 0x42, 0x05, 0xf7],
    [0xf0, 0x7d, 0x56, 0x42, 0x07, 0xf7],
];
const FIRST_COMMAND: u8 = 0x18;

/// A unit that carries steps out.
#[derive(Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a way in which a unit can behave by itself"
)]
struct Unit {
    cause: u8,
    count: u8,
    started: Duration,
    /// The uptime at that moment. The count of starts is 0 only after 30 s.
    earlier: Duration,
    answer: SecondCoreAnswer,
    /// How the step ends, and whether the unit starts again for it.
    outcome: StepOutcome,
    restarts: bool,
    counts: bool,
    leaves: bool,
    /// Whether the build knows the request for the state of the second processor.
    has_steps: bool,
    has_failed_hold: bool,
    /// The number of the next report of times, and which status answers get lost.
    next_report: u8,
    loses: fn(u32) -> bool,
    answers: u32,
    /// Which answers about the second processor get lost, by their number and their half.
    loses_half: fn(u32, usize) -> bool,
    /// Which of them arrive damaged.
    damages_half: fn(u32) -> bool,
    halves: u32,
}

impl Unit {
    fn ending(outcome: StepOutcome) -> Self {
        Self {
            cause: 1,
            count: 0,
            started: Duration::ZERO,
            earlier: Duration::from_secs(40),
            answer: SecondCoreAnswer::default(),
            outcome,
            restarts: true,
            counts: true,
            leaves: true,
            has_steps: true,
            has_failed_hold: false,
            next_report: 7,
            loses: |_| false,
            answers: 0,
            loses_half: |_, _| false,
            damages_half: |_| false,
            halves: 0,
        }
    }
}

type Shared = Rc<RefCell<Unit>>;

fn status(uptime: Duration, report: u8) -> [u8; 44] {
    let mut answer = TEST_STATUS;
    let seconds = uptime.as_secs().to_le_bytes()[0];
    answer[12] = 0;
    answer[13] = seconds >> 7;
    answer[14] = seconds & 0x7f;
    answer[27..31].copy_from_slice(&[0, 0, 4, report]);
    answer
}

fn restart(unit: &Shared, world: &mut World, step: Step) {
    let unit = Rc::clone(unit);
    world.after(8_000, |world| world.names.clear());
    world.after(10_000, move |world| {
        world.names = vec!["vave-breaker"];
        let mut unit = unit.borrow_mut();
        unit.started = world.now();
        unit.earlier = Duration::ZERO;
        unit.count = 1;
        unit.answer = SecondCoreAnswer {
            start: Some(SecondCoreStart::default()),
            report: Some(StepReport {
                outcome: unit.outcome,
                ..StepReport::begun(step)
            }),
            has_mailbox: true,
            has_failed_hold: unit.has_failed_hold,
        };
    });
}

fn fake(unit: Unit) -> (Fake, Shared) {
    let shared = Rc::new(RefCell::new(unit));
    let unit = Rc::clone(&shared);
    let fake = Fake::new("vave-breaker", move |world, message| {
        let mut state = unit.borrow_mut();
        if message == STATUS_REQUEST {
            let uptime = state.earlier + world.now().saturating_sub(state.started);
            let report = state.next_report;
            state.next_report = (report + 1) % 85;
            state.answers += 1;
            if !(state.loses)(state.answers) {
                world.answer_after(3, &status(uptime, report));
            }
        } else if message == KEEP_ALIVE {
            let mut answer = ALIVE;
            answer[6] = state.cause;
            answer[8] = state.count;
            world.answer_after(3, &answer);
        } else if let Some(half) = HALVES.iter().position(|request| *request == message) {
            state.halves += 1;
            if !state.has_steps || (state.loses_half)(state.halves, half) {
                return;
            }
            if half == 0
                && state.counts
                && let Some(report) = &mut state.answer.report
            {
                report.values[0] += 1;
            }
            let mut answer = state.answer.to_message(half == 1);
            if (state.damages_half)(state.halves) {
                answer[7] = 0x7f;
            }
            world.answer_after(3, &answer);
        } else if message == DOWNLOAD_MODE {
            if state.leaves {
                world.after(40, |world| world.names.clear());
                world.after(1_500, |world| world.downloads = vec!["1-1 9"]);
            }
        } else {
            let step = Step::ALL[usize::from(message[4] - FIRST_COMMAND)];
            if state.restarts {
                drop(state);
                restart(&unit, world, step);
            }
        }
    });
    (fake, shared)
}

#[track_caller]
fn fails(fake: &Fake, step: &str, status: u8, reason: &str) {
    let (result, output) = fake.run(&["step", step]);
    let error = result.expect_err("the step fails");
    assert!(error.to_string().contains(reason), "{error}\n{output}");
    assert_eq!(error.exit_code(), status);
}

#[test]
fn each_step_that_passes_ends_well() {
    for (name, command) in [("1", 0x18), ("3", 0x19), ("4", 0x1a), ("7", 0x1c)] {
        let (fake, _) = fake(Unit::ending(StepOutcome::Passed));
        let (result, output) = fake.run(&["step", name]);
        assert_eq!(result.expect("the step passes"), Outcome::Done);
        assert!(output.contains("step_outcome = Passed\n"), "{output}");
        let commands: Vec<_> = fake
            .sent()
            .into_iter()
            .filter(|message| message[4] >= FIRST_COMMAND)
            .collect();
        assert_eq!(commands, [[0xf0, 0x7d, 0x56, 0x42, command, 0xf7]]);
    }
}

#[test]
fn every_other_end_stops_the_test() {
    for outcome in StepOutcome::ALL {
        let ends = !matches!(
            outcome,
            StepOutcome::Passed | StepOutcome::Begun | StepOutcome::AwaitsReset | StepOutcome::Runs
        );
        if ends {
            let (fake, _) = fake(Unit::ending(outcome));
            fails(&fake, "3", 15, "the step did not pass: ");
        }
    }
    for outcome in [StepOutcome::Begun, StepOutcome::Runs] {
        let (fake, _) = fake(Unit::ending(outcome));
        fails(&fake, "3", 15, "the step did not end in time");
    }
}

#[test]
fn a_unit_that_ignores_the_command_does_not_pass_with_an_old_result() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.restarts = false;
    unit.answer.report = Some(StepReport {
        outcome: StepOutcome::Passed,
        ..StepReport::begun(Step::Hold)
    });
    let (fake, _) = fake(unit);
    fails(&fake, "3", 15, "the step did not end in time");
}

#[test]
fn step_5_watches_the_work_and_then_asks_for_download_mode() {
    let (fake, _) = fake(Unit::ending(StepOutcome::Runs));
    let (result, output) = fake.run(&["step", "5"]);
    result.expect("the step passes");
    assert!(output.ends_with("sent = download-mode\nstate = download-mode\n"));
    let world = fake.world();
    let (asked, _) = world.sent.last().expect("a message was sent");
    let since_start = asked.saturating_sub(Duration::from_secs(10));
    assert!((13..30).contains(&since_start.as_secs()), "{since_start:?}");
}

#[test]
fn step_5_notices_work_that_stops_and_a_unit_that_stays() {
    let mut stopped = Unit::ending(StepOutcome::Runs);
    stopped.counts = false;
    let (fake_unit, _) = fake(stopped);
    fails(&fake_unit, "5", 15, "the endless work stopped");
    assert!(!fake_unit.sent().contains(&DOWNLOAD_MODE.to_vec()));

    let mut staying = Unit::ending(StepOutcome::Runs);
    staying.leaves = false;
    let (fake_unit, _) = fake(staying);
    fails(&fake_unit, "5", 16, "it did not reach download mode");
}

#[test]
fn step_5_notices_a_restart_beside_the_work() {
    let (fake, unit) = fake(Unit::ending(StepOutcome::Runs));
    fake.world().after(22_000, move |world| {
        unit.borrow_mut().started = world.now();
    });
    fails(&fake, "5", 15, "started again beside the endless work");
}

#[test]
fn silence_and_download_mode_without_a_request_are_undecided() {
    let help = "Send nothing more to the unit. Switch it off for at least 10 s, hold REC";
    let (silent, _) = fake(Unit::ending(StepOutcome::Passed));
    silent.world().after(9_000, |world| {
        world.after(2_000, |world| world.names.clear());
    });
    fails(&silent, "4", 16, help);

    let (lost, _) = fake(Unit::ending(StepOutcome::Passed));
    lost.world().after(9_000, |world| {
        world.downloads = vec!["1-1 9"];
    });
    fails(&lost, "4", 16, help);
}

#[test]
fn step_8_prints_the_reports_after_its_end() {
    let (fake, _) = fake(Unit::ending(StepOutcome::Passed));
    let (result, output) = fake.run(&["step", "8"]);
    result.expect("the step passes");
    assert_eq!(reports(&output), (0..85).collect());
}

#[test]
fn step_8_prints_the_times_also_when_it_fails() {
    for (outcome, reason) in [
        (StepOutcome::WrongResult, "did not compute the same"),
        (StepOutcome::Late, "did not finish its work in time"),
    ] {
        let (fake, _) = fake(Unit::ending(outcome));
        let (result, output) = fake.run(&["step", "8"]);
        let failure = result.expect_err("the step fails");
        assert_eq!(failure.exit_code(), 15);
        assert!(failure.to_string().contains(reason), "{failure}");
        assert_eq!(reports(&output), (0..85).collect());

        let mut unit = Unit::ending(outcome);
        unit.loses = |answer| answer.is_multiple_of(2);
        let (lossy, _) = self::fake(unit);
        fails(&lossy, "8", 15, reason);
    }
}

/// Returns the numbers of the reports that the output holds.
fn reports(output: &str) -> BTreeSet<u32> {
    let numbers = output.lines().filter_map(|line| {
        let (first, _) = line.strip_prefix("values = ")?.split_once(' ')?;
        first.parse::<u32>().ok()
    });
    numbers.map(|number| number & 0xff).collect()
}

#[test]
fn step_8_asks_again_for_the_reports_whose_answers_get_lost() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.loses = |answer| answer.is_multiple_of(7);
    let (lossy, _) = fake(unit);
    let (result, output) = lossy.run(&["step", "8"]);
    result.expect("the step passes");
    assert_eq!(reports(&output), (0..85).collect());

    unit.loses = |answer| answer.is_multiple_of(85);
    let (never, _) = fake(unit);
    fails(
        &never,
        "8",
        17,
        "the step passed, but its times are incomplete",
    );
}

#[test]
fn a_failed_hold_stops_every_step() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.has_failed_hold = true;
    let (after, _) = fake(unit);
    fails(&after, "3", 15, "a hold of CPU1 that failed");
    assert!(after.sent().iter().any(|message| message[4] == 0x19));

    unit.answer.has_failed_hold = true;
    let (before, _) = fake(unit);
    fails(&before, "3", 15, "a hold of CPU1 that failed");
    assert!(
        before
            .sent()
            .iter()
            .all(|message| message[4] < FIRST_COMMAND)
    );
}

#[test]
fn a_build_without_steps_gets_no_command() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.has_steps = false;
    let (fake, _) = fake(unit);
    fails(&fake, "3", 8, "this test build has no steps");
    assert!(fake.sent().iter().all(|message| message[4] < FIRST_COMMAND));
}

#[test]
fn a_lost_answer_before_the_command_is_not_taken_for_a_build_without_steps() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.loses_half = |number, _| number == 1 || number == 3;
    fake(unit)
        .0
        .run(&["step", "3"])
        .0
        .expect("the third try is answered");

    unit.loses_half = |_, half| half == 1;
    let (fake, _) = fake(unit);
    fails(&fake, "3", 5, "the unit did not answer");
    assert!(fake.sent().iter().all(|message| message[4] < FIRST_COMMAND));
}

#[test]
fn a_damaged_answer_before_the_command_gets_another_try() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.damages_half = |number| number < 5;
    fake(unit)
        .0
        .run(&["step", "3"])
        .0
        .expect("the third try is answered well");

    unit.damages_half = |_| true;
    let (fake, _) = fake(unit);
    fails(&fake, "3", 6, "the answer of the unit is damaged");
    assert!(fake.sent().iter().all(|message| message[4] < FIRST_COMMAND));
}

#[test]
fn a_unit_that_falls_silent_is_not_taken_for_a_build_without_steps() {
    let mut unit = Unit::ending(StepOutcome::Passed);
    unit.has_steps = false;
    unit.loses = |number| number > 1;
    let (fake, _) = fake(unit);
    fails(&fake, "3", 5, "the unit did not answer");
    assert!(fake.sent().iter().all(|message| message[4] < FIRST_COMMAND));
}

#[test]
fn a_failure_of_the_computer_after_the_command_passes_or_leaves_the_step_undecided() {
    let (short, _) = fake(Unit::ending(StepOutcome::Passed));
    let failing = |world: &mut World| world.open_error = Some(ErrorKind::PermissionDenied);
    short.world().after(9_900, failing);
    short.world().after(20_000, |world| world.open_error = None);
    short.run(&["step", "3"]).0.expect("the step passes");

    let (lasting, _) = fake(Unit::ending(StepOutcome::Passed));
    lasting.world().after(9_900, failing);
    fails(&lasting, "3", 16, "cannot open the MIDI device");
}

/// A person switches the unit off for `off` milliseconds.
fn switched_off(off: u64, after: Unit) -> Fake {
    let mut before = Unit::ending(StepOutcome::Passed);
    before.answer.has_mailbox = true;
    let (fake, unit) = fake(before);
    let mut world = fake.world();
    world.after(20_000, |world| world.names.clear());
    world.after(20_000 + off, move |world| {
        world.names = vec!["vave-breaker"];
        let started = world.now();
        *unit.borrow_mut() = Unit {
            started,
            earlier: Duration::ZERO,
            ..after
        };
    });
    drop(world);
    fake
}

#[test]
fn step_9_needs_a_new_start_from_power_on() {
    let mut good = Unit::ending(StepOutcome::Passed);
    good.count = 1;
    let (result, output) = switched_off(12_000, good).run(&["step", "9"]);
    result.expect("the unit starts normally");
    assert!(output.contains("action = switch the unit off"));
    assert!(output.contains("mailbox_marker = no\n"));

    fails(&switched_off(5_000, good), "9", 15, "less than 10 s");
    let kept = Unit {
        answer: SecondCoreAnswer {
            has_mailbox: true,
            ..SecondCoreAnswer::default()
        },
        ..good
    };
    fails(&switched_off(12_000, kept), "9", 15, "the RAM still holds");
    let reset = Unit { cause: 4, ..good };
    fails(&switched_off(12_000, reset), "9", 15, "power-on");
    let counted = Unit { count: 2, ..good };
    fails(&switched_off(12_000, counted), "9", 15, "count of starts");
    let (idle, _) = fake(Unit::ending(StepOutcome::Passed));
    fails(&idle, "9", 12, "nobody switched the unit off");
}

#[test]
fn a_unit_in_download_mode_and_unknown_steps_are_refused() {
    let (fake, _) = fake(Unit::ending(StepOutcome::Passed));
    for step in ["0", "2", "6", "10", "x"] {
        assert_eq!(fake.fail(&["step", step]), 2);
    }
    assert_eq!(fake.fail(&["test", "second-core-3"]), 2);
    fake.world().downloads = vec!["1-1 9"];
    assert_eq!(fake.fail(&["step", "3"]), 10);
    assert_eq!(fake.elapsed(), Duration::ZERO);
}
