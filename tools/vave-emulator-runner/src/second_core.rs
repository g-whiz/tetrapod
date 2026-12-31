//! The scenarios in which a test build carries out the steps with the second processor, and
//! the ones in which the chip does not do what a step expects.

use core::ops::RangeInclusive;

use crate::{
    cpu1::{Cpu1, Rules},
    recovery::{
        AFTER_MASKING, AT_ONCE, Images, MASK_AND_STOP, MESSAGE, NO_REASON, PANIC, QUICK_TO_CLEAR,
        Scenario, enters_download_mode, starts_again,
    },
    unit::{StepReport, Unit},
};

/// A step, by its place in the order of the test. Its command is that many above the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Retention,
    Hold,
    Reset,
    EndlessWork,
    Fault,
    BothCores,
}

const FIRST_COMMAND: u8 = 0x18;

const RUNS: u8 = 2;
const PASSED: u8 = 3;
const WRONG_SETTING: u8 = 5;
const NO_ANSWER: u8 = 6;
const STOPPED_BY_ITSELF: u8 = 8;
const HOLD_LOST: u8 = 9;
const MOVED_AFTER_HOLD: u8 = 10;
const RAM_LOST: u8 = 11;
const RAN_ON: u8 = 13;
const HELD_LATER: u8 = 14;
const STOPPED_BEFORE: u8 = 15;
const LATE: u8 = 18;
const NO_FAULT: u8 = 19;
const NO_MESSAGE: u8 = 20;

/// A word of the RAM that the first step fills.
const PATTERN_WORD: u32 = 0x01c7_f640;
/// The songs take longer than this at the clock of the emulator.
const DURING_THE_SONGS: u64 = 1_000;
/// The longest time for all songs at the clock of the emulator.
const SONG_SECONDS: u32 = 60;
/// The watchdog has its last feed at the start, some time before the step stops.
const AFTER_THE_STEP: RangeInclusive<u64> = 7_700..=8_100;

pub(crate) const SCENARIOS: &[Scenario] = &[
    ("steps 1 to 4 with the second processor", |images| {
        let mut unit = prepared(images, Rules::FIRMWARE)?;
        for step in [Step::Retention, Step::Hold, Step::Reset] {
            let report = carry_out(&mut unit, step, 2)?;
            expect(report, step, PASSED)?;
        }
        Ok(unit)
    }),
    ("RAM that is lost over the reset of step 1", |images| {
        let mut unit = prepared(images, Rules::FIRMWARE)?;
        begin(&mut unit, Step::Retention)?;
        unit.expect_watchdog_reset(AFTER_THE_STEP)?;
        unit.change_word(PATTERN_WORD);
        let report = report_after_start(&mut unit)?;
        expect(report, Step::Retention, RAM_LOST)?;
        Ok(unit)
    }),
    ("second processor that never answers", |images| {
        let rules = Rules {
            never_starts: true,
            ..Rules::FIRMWARE
        };
        ends_without_reset(images, rules, &[Step::Hold, Step::EndlessWork], NO_ANSWER)
    }),
    (
        "second processor that runs on although its hold reads back",
        |images| {
            let rules = Rules {
                ignores_hold: true,
                ..Rules::FIRMWARE
            };
            ends_without_reset(images, rules, &[Step::Hold], MOVED_AFTER_HOLD)
        },
    ),
    ("second processor whose hold does not read back", |images| {
        let mut unit = prepared(images, Rules::FIRMWARE)?;
        begin(&mut unit, Step::Hold)?;
        unit.bus().lost_holds = u32::MAX;
        let report = report_after_start(&mut unit)?;
        expect(report, Step::Hold, HOLD_LOST)?;
        Ok(unit)
    }),
    (
        "second processor that the restored windows stop",
        |images| {
            let rules = Rules {
                stops_with_windows: true,
                ..Rules::FIRMWARE
            };
            let steps = [Step::Hold, Step::Reset, Step::EndlessWork];
            ends_without_reset(images, rules, &steps, STOPPED_BY_ITSELF)
        },
    ),
    ("second processor that runs on through step 4", |images| {
        let rules = Rules {
            runs_through_resets: true,
            ..Rules::FIRMWARE
        };
        ends_after_reset(images, rules, RAN_ON)
    }),
    (
        "second processor that the bootloader holds after step 4",
        |images| {
            let rules = Rules {
                runs_through_resets: true,
                bootloader_holds: true,
                ..Rules::FIRMWARE
            };
            ends_after_reset(images, rules, HELD_LATER)
        },
    ),
    (
        "second processor that stops before the reset of step 4",
        |images| {
            let rules = Rules {
                stops_after: Some(10_000_000),
                ..Rules::FIRMWARE
            };
            ends_after_reset(images, rules, STOPPED_BEFORE)
        },
    ),
    (
        "download message beside endless work of the second processor",
        |images| {
            let mut unit = with_endless_work(images)?;
            let mut last = unit.second_core_counter();
            for _ in 0..3 {
                unit.expect_no_reset(1_000)?;
                let now = unit.second_core_counter();
                if now == last {
                    return Err("the counter of the endless work stands still".to_owned());
                }
                last = now;
            }
            unit.expect_feeding()?;
            unit.send_download();
            unit.expect_download_mode(AT_ONCE, Some(MESSAGE))?;
            starts_again(unit, MESSAGE)
        },
    ),
    ("endless work without a download message", |images| {
        let mut unit = with_endless_work(images)?;
        unit.status()?;
        unit.run_slowly();
        unit.expect_no_reset(27_000)?;
        let counter = unit.second_core_counter();
        unit.expect_no_reset(1_000)?;
        if unit.second_core_counter() == counter {
            return Err("the endless work ended by itself".to_owned());
        }
        unit.expect_no_reset(3_000)?;
        let report = unit.step_report()?;
        expect(report, Step::EndlessWork, NO_MESSAGE)?;
        let counter = unit.second_core_counter();
        unit.expect_no_reset(100)?;
        if unit.second_core_counter() != counter {
            return Err("the endless work goes on after the hold".to_owned());
        }
        unit.send_download();
        enters_download_mode(unit, MESSAGE)
    }),
    (
        "panic of the first processor beside endless work",
        |images| {
            let mut unit = with_endless_work(images)?;
            unit.send_command(PANIC);
            unit.expect_no_reset(1_000)?;
            if !Cpu1::is_held(unit.soc()) {
                return Err("the second processor runs on after the panic".to_owned());
            }
            unit.expect_watchdog_reset(6_700..=7_100)?;
            unit.connect()?;
            Ok(unit)
        },
    ),
    ("fault of the second processor in step 7", |images| {
        let mut unit = prepared(images, Rules::FIRMWARE)?;
        begin(&mut unit, Step::Fault)?;
        unit.connect()?;
        unit.reach_main_loop()?;
        unit.expect_no_reset(1_500)?;
        let report = unit.step_report()?;
        expect(report, Step::Fault, PASSED)?;
        expect_after_reset(report, false)?;
        unit.expect_feeding()?;
        Ok(unit)
    }),
    ("fault in step 7 that reaches both processors", |images| {
        let mut unit = prepared(images, Rules::FIRMWARE)?;
        unit.bus().cpu1_rules.faults_reach_cpu0 = true;
        begin(&mut unit, Step::Fault)?;
        unit.expect_watchdog_reset(8_000..=12_000)?;
        let report = report_after_start(&mut unit)?;
        expect(report, Step::Fault, PASSED)?;
        expect_after_reset(report, true)?;
        Ok(unit)
    }),
    ("second processor that takes no fault in step 7", |images| {
        let mut unit = prepared(images, Rules::FIRMWARE)?;
        unit.bus().cpu1_rules.misses_faults = true;
        begin(&mut unit, Step::Fault)?;
        unit.connect()?;
        unit.reach_main_loop()?;
        unit.expect_no_reset(1_500)?;
        let report = unit.step_report()?;
        expect(report, Step::Fault, NO_FAULT)?;
        Ok(unit)
    }),
    ("songs on both processors", |images| {
        let mut unit = measuring(images, None)?;
        unit.expect_no_reset(DURING_THE_SONGS)?;
        let mut report = unit.step_report()?;
        expect(report, Step::BothCores, RUNS)?;
        for _ in 0..SONG_SECONDS {
            unit.expect_no_reset(1_000)?;
            report = unit.step_report()?;
            if report.outcome != RUNS {
                break;
            }
        }
        expect(report, Step::BothCores, PASSED)?;
        unit.expect_feeding()?;
        Ok(unit)
    }),
    (
        "download message while the second processor computes songs",
        |images| {
            let mut unit = measuring(images, None)?;
            unit.expect_no_reset(DURING_THE_SONGS)?;
            let report = unit.step_report()?;
            expect(report, Step::BothCores, RUNS)?;
            unit.send_download();
            unit.expect_download_mode(AT_ONCE, Some(MESSAGE))?;
            starts_again(unit, MESSAGE)
        },
    ),
    ("second processor that stops in the songs", |images| {
        let mut unit = measuring(images, Some(3_000_000))?;
        unit.expect_no_reset(20_000)?;
        let report = unit.step_report()?;
        expect(report, Step::BothCores, LATE)?;
        Ok(unit)
    }),
    (
        "flash controller with another pause, read mode, or divider before step 8",
        |images| {
            let mut unit = prepared(images, Rules::FIRMWARE)?;
            for setting in [[0x0080_0300, 1], [0x0090_0000, 1], [0x0090_0300, 2]] {
                unit.bus().set_flash_controller(setting);
                let report = carry_out(&mut unit, Step::BothCores, 1)?;
                expect(report, Step::BothCores, WRONG_SETTING)?;
            }
            Ok(unit)
        },
    ),
    (
        "reset command while the second processor computes songs",
        |images| {
            let mut unit = measuring(images, None)?;
            unit.expect_no_reset(DURING_THE_SONGS)?;
            let report = unit.step_report()?;
            expect(report, Step::BothCores, RUNS)?;
            unit.send_command(MASK_AND_STOP);
            unit.expect_watchdog_reset(AFTER_MASKING)?;
            unit.expect_no_reset(500)?;
            unit.expect_record(2, NO_REASON)?;
            Ok(unit)
        },
    ),
];

/// The command of a step that a build refuses while its counter of failed starts runs.
pub(crate) const HOLD_STEP: u8 = command(Step::Hold);

const fn command(step: Step) -> u8 {
    FIRST_COMMAND + step as u8
}

/// Returns a connected unit whose counter of failed starts is 0.
fn prepared(images: &Images<'_>, rules: Rules) -> Result<Unit, String> {
    let mut unit = images.connected(QUICK_TO_CLEAR)?;
    unit.bus().cpu1_rules = rules;
    wait_until_cleared(&mut unit)?;
    Ok(unit)
}

fn wait_until_cleared(unit: &mut Unit) -> Result<(), String> {
    unit.exchange()?;
    unit.reach_main_loop()?;
    unit.expect_no_reset(1_000)?;
    unit.expect_record(0, NO_REASON)
}

/// Sends the command of a step and runs until the start that carries it out.
fn begin(unit: &mut Unit, step: Step) -> Result<(), String> {
    unit.send_command(command(step));
    unit.expect_watchdog_reset(AFTER_MASKING)
}

/// Returns the report once the main loop runs.
fn report_after_start(unit: &mut Unit) -> Result<StepReport, String> {
    unit.connect()?;
    unit.reach_main_loop()?;
    unit.step_report()
}

/// Carries a step out that needs `resets`, and returns its report.
fn carry_out(unit: &mut Unit, step: Step, resets: u32) -> Result<StepReport, String> {
    begin(unit, step)?;
    for _ in 1..resets {
        unit.expect_watchdog_reset(AFTER_THE_STEP)?;
    }
    let report = report_after_start(unit)?;
    wait_until_cleared(unit)?;
    Ok(report)
}

/// Checks the report of a step that did not enter download mode, which alone may leave the
/// mark of a failed hold.
fn expect(report: StepReport, step: Step, outcome: u8) -> Result<(), String> {
    if report.has_report
        && !report.has_failed_hold
        && report.step == step as u8
        && report.outcome == outcome
    {
        Ok(())
    } else {
        Err(format!(
            "expected the outcome {outcome} of {step:?}, found {report:?}"
        ))
    }
}

/// Expects a report about a fault from before a reset, or from before none.
fn expect_after_reset(report: StepReport, is_after_reset: bool) -> Result<(), String> {
    if report.values[3] == u32::from(is_after_reset) {
        Ok(())
    } else {
        Err(format!("the report names the wrong start, {report:?}"))
    }
}

/// Expects that each of the steps ends with the same outcome and that no reset follows.
fn ends_without_reset(
    images: &Images<'_>,
    rules: Rules,
    steps: &[Step],
    outcome: u8,
) -> Result<Unit, String> {
    let mut unit = prepared(images, rules)?;
    for step in steps {
        let report = carry_out(&mut unit, *step, 1)?;
        expect(report, *step, outcome)?;
        unit.expect_feeding()?;
    }
    Ok(unit)
}

fn ends_after_reset(images: &Images<'_>, rules: Rules, outcome: u8) -> Result<Unit, String> {
    let mut unit = prepared(images, rules)?;
    let report = carry_out(&mut unit, Step::Reset, 2)?;
    expect(report, Step::Reset, outcome)?;
    Ok(unit)
}

fn with_endless_work(images: &Images<'_>) -> Result<Unit, String> {
    let mut unit = prepared(images, Rules::FIRMWARE)?;
    let report = carry_out(&mut unit, Step::EndlessWork, 1)?;
    expect(report, Step::EndlessWork, RUNS)?;
    if !report.has_mailbox {
        return Err("the marker of the mailbox is missing".to_owned());
    }
    Ok(unit)
}

/// Returns a unit that has begun to time the songs on both processors.
fn measuring(images: &Images<'_>, stops_after: Option<u64>) -> Result<Unit, String> {
    let rules = Rules {
        stops_after,
        ..Rules::FIRMWARE
    };
    let mut unit = prepared(images, rules)?;
    begin(&mut unit, Step::BothCores)?;
    unit.run_in_time();
    unit.connect()?;
    unit.expect_no_reset(100)?;
    Ok(unit)
}
