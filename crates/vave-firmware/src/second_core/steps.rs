//! The steps of the test of the second processor, CPU1.
//!
//! The ROM of the chip starts CPU1 only once after a reset and only early. A command
//! therefore leaves a mark in RAM and lets the watchdog reset the chip, and the next start
//! removes the mark and carries the step out. CPU1 then plays nothing until the next reset.

use fm1::time::cycles;
use vave_app::{Cores, Job};
use vave_recovery::{
    LastPass, Mailbox, Phase, SecondCoreAnswer, SecondCoreStart, Step, StepMark, StepOutcome,
    StepReport, TICKS_PER_MS, judge_hold, judge_reset,
};

use super::{LOOK_TICKS, Worker, device, fault_values, has_fault, hold_stopped, synchronize, wait};
use crate::{
    flash_reading::read_flash_setting, ram_code, recovery::hold_second_core, retained,
    small_worker, stop::halt_masked,
};

/// The time for which the counter has to stand still after a hold.
const STILL_TICKS: u32 = 10 * TICKS_PER_MS;
/// The longest time that CPU0 waits for a piece of work.
const WORK_TICKS: u32 = 100 * TICKS_PER_MS;
/// The time after the first status answer in which the host has to ask for download mode.
const MESSAGE_TICKS: u32 = 30_000 * TICKS_PER_MS;
/// The time from the main loop's start to the fault, in which the host gets an answer.
const FAULT_DELAY_TICKS: u32 = 1_000 * TICKS_PER_MS;

/// The words that fill the RAM of the small program in the first step.
fn pattern() -> [u32; (Mailbox::END - Mailbox::CODE) / 4] {
    let mut word = 0x9e37_79b1_u32;
    core::array::from_fn(|_| {
        word = word.rotate_left(5).wrapping_mul(0x0101_4b61) ^ 0x5a5a_3c3c;
        word
    })
}

fn counter() -> u32 {
    let [counter] = retained::MAILBOX_COUNTER.read();
    counter
}

/// Returns whether the counter of the mailbox moves.
fn moves() -> bool {
    let before = counter();
    wait(LOOK_TICKS, || counter() != before)
}

fn report(step: Step, outcome: StepOutcome, values: &[u32]) {
    let mut report = StepReport {
        outcome,
        ..StepReport::begun(step)
    };
    for (place, value) in report.values.iter_mut().zip(values) {
        *place = *value;
    }
    retained::STEP_REPORT.write(report.to_words());
}

/// Lets the watchdog reset the chip, and tells the next start to look at what is left.
fn await_reset(step: Step, values: &[u32]) -> ! {
    report(step, StepOutcome::AwaitsReset, values);
    mark(step, Phase::Check);
    synchronize();
    halt_masked()
}

fn mark(step: Step, phase: Phase) {
    retained::STEP_MARK.write(StepMark { step, phase }.to_words());
}

fn clear_mark() {
    retained::STEP_MARK.write([0; StepMark::WORDS]);
}

/// Returns the values that the step before the reset has left.
fn left_values(step: Step) -> Option<[u32; StepReport::VALUES]> {
    let report = StepReport::from_words(retained::STEP_REPORT.read())?;
    (report.step == step && report.outcome == StepOutcome::AwaitsReset).then_some(report.values)
}

/// Returns what the recovery core found at the start, or nothing if the record is damaged.
fn found_at_start() -> Option<SecondCoreStart> {
    SecondCoreStart::from_words(retained::SECOND_CORE_START.read())
}

fn has_window_for_small_worker() -> bool {
    let ends = [Mailbox::CODE, Mailbox::COUNTER].map(u32::try_from);
    matches!(ends, [Ok(start), Ok(end)] if ram_code::windows().allow(start..end))
}

/// Returns whether the last start has told this one to carry out a step.
pub(crate) fn is_told() -> bool {
    StepMark::from_words(retained::STEP_MARK.read()).is_some()
}

/// Carries out the step that the last start was told to do, if there is one. Returns CPU1
/// when the step goes on in the main loop.
///
/// Interrupts are masked, the watchdog runs, and the clock has its final speed.
pub(crate) fn run_step_if_told() -> Option<SecondCore> {
    let mark = StepMark::from_words(retained::STEP_MARK.read())?;
    clear_mark();
    let StepMark { step, phase } = mark;
    match (step, phase) {
        (Step::Retention, Phase::Begin) => {
            retained::MAILBOX.write(pattern());
            await_reset(step, &[]);
        }
        (Step::Retention, Phase::Check) => check_retention(),
        (Step::Hold | Step::Reset, Phase::Begin) => {
            let (outcome, values) = run_small_worker(step);
            report(step, outcome, &values);
        }
        (Step::Hold | Step::Reset, Phase::Check) => check_reset(step),
        (Step::Fault, Phase::Check) => {
            // The watchdog has reset the chip before the main loop could tell the result.
            let values = fault_values(true);
            let outcome = if has_fault() {
                StepOutcome::Passed
            } else {
                StepOutcome::NoFault
            };
            report(step, outcome, &values);
        }
        (Step::EndlessWork | Step::Fault | Step::BothCores, _) => return begin_work(step),
    }
    None
}

fn check_retention() {
    let record = found_at_start();
    let found = record.unwrap_or_default();
    let words = retained::MAILBOX.read();
    let wrong = words.iter().zip(pattern()).filter(|(a, b)| **a != *b);
    let count = u32::try_from(wrong.count()).unwrap_or(u32::MAX);
    let flash = read_flash_setting();
    let [control, ticks] = found.timer;
    let outcome = if record.is_none() {
        StepOutcome::Unexplained
    } else if !found.is_held() {
        StepOutcome::RanOn
    } else if count > 0 || left_values(Step::Retention).is_none() {
        StepOutcome::RamLost
    } else {
        StepOutcome::Passed
    };
    let values = [
        count,
        flash.control,
        flash.divider,
        flash.is_expected().into(),
        control,
        ticks,
        found.has_cleared_timer().into(),
        has_window_for_small_worker().into(),
    ];
    report(Step::Retention, outcome, &values);
}

/// Starts the small program and stops the chip in the way that `step` asks for. Returns only
/// when something is not as it should be, and then no reset follows.
fn run_small_worker(step: Step) -> (StepOutcome, [u32; 2]) {
    if !has_window_for_small_worker() {
        return (StepOutcome::NoWindow, [0; 2]);
    }
    small_worker::install();
    if let Err(outcome) = device::release(Mailbox::CODE, || counter() != 0) {
        return (outcome, [counter(), 0]);
    }
    // The start has restored everything by now, also the windows that could stop CPU1.
    if !moves() {
        return (hold_stopped(), [counter(), 0]);
    }
    if step == Step::Reset {
        await_reset(step, &[cycles()]);
    }
    if !hold_second_core() {
        return (StepOutcome::HoldLost, [counter(), 0]);
    }
    let held = counter();
    if wait(STILL_TICKS, || counter() != held) {
        return (StepOutcome::MovedAfterHold, [held, counter()]);
    }
    await_reset(step, &[held]);
}

fn check_reset(step: Step) {
    let [count] = retained::MAILBOX_TIME.read();
    let [control] = retained::MAILBOX_TIMER_CONTROL.read();
    let Some([left, ..]) = left_values(step) else {
        report(step, StepOutcome::RamLost, &[]);
        return;
    };
    let Some(found) = found_at_start() else {
        report(step, StepOutcome::Unexplained, &[left, count]);
        return;
    };
    let outcome = if step == Step::Hold {
        judge_hold(found, left)
    } else {
        judge_reset(found, left, LastPass { count, control })
    };
    let [first, second] = found.counters;
    report(step, outcome, &[left, count, first, second, control]);
}

fn begin_work(step: Step) -> Option<SecondCore> {
    if !device::may_run() {
        report(step, StepOutcome::NoWindow, &[]);
        return None;
    }
    retained::MAILBOX.write([0; _]);
    retained::MAILBOX_MARKER.write([Mailbox::MARKER]);
    match Worker::start() {
        Ok(worker) => Some(SecondCore {
            step,
            worker,
            since: None,
            first_status: None,
            is_over: false,
        }),
        Err(outcome) => {
            report(step, outcome, &fault_values(false));
            None
        }
    }
}

/// CPU1 with the program that waits for work, for a step that goes on in the main loop.
#[derive(Debug)]
pub(crate) struct SecondCore {
    step: Step,
    worker: Worker,
    /// When the work of the step began.
    since: Option<u32>,
    first_status: Option<u32>,
    /// Whether CPU1 is held for good.
    is_over: bool,
}

impl SecondCore {
    /// Holds CPU1 for good and reports why.
    fn give_up(&mut self, outcome: StepOutcome, values: &[u32]) {
        self.is_over = true;
        let is_held = device::hold_beside_interrupts();
        let outcome = if is_held {
            outcome
        } else {
            StepOutcome::HoldLost
        };
        report(self.step, outcome, values);
        if !is_held && self.step == Step::BothCores {
            // CPU1 may still write to the memory that it was lent.
            halt_masked();
        }
    }

    /// Goes on with the step. The main loop calls it in each pass, and it takes at most the
    /// time that CPU0 waits for a piece of work.
    pub(crate) fn run(&mut self) {
        if self.is_over {
            return;
        }
        match self.step {
            Step::EndlessWork => self.run_endless_work(),
            Step::Fault => self.run_fault(),
            Step::Retention | Step::Hold | Step::Reset | Step::BothCores => {}
        }
    }

    /// Notes that the host has asked for the status.
    pub(crate) fn note_status(&mut self) {
        if self.since.is_some() {
            self.first_status.get_or_insert_with(cycles);
        }
    }

    fn run_endless_work(&mut self) {
        if self.since.is_none() {
            self.since = Some(cycles());
            self.worker.submit(device::Work::Endless);
            if wait(WORK_TICKS, || self.worker.is_done()) || !moves() {
                self.give_up(StepOutcome::StoppedByItself, &fault_values(false));
            } else {
                report(self.step, StepOutcome::Runs, &[counter()]);
            }
        } else if !device::stack_is_whole() {
            self.give_up(StepOutcome::StackDamaged, &[]);
        } else if self
            .first_status
            .is_some_and(|start| cycles().wrapping_sub(start) >= MESSAGE_TICKS)
        {
            self.give_up(StepOutcome::NoMessage, &[counter()]);
        }
    }

    fn run_fault(&mut self) {
        let start = *self.since.get_or_insert_with(cycles);
        if cycles().wrapping_sub(start) < FAULT_DELAY_TICKS {
            return;
        }
        // If the fault reaches CPU0 too, nothing after this line runs, and the next start
        // reports it.
        mark(self.step, Phase::Check);
        synchronize();
        self.worker.submit(device::Work::Fault);
        wait(WORK_TICKS, || has_fault() || self.worker.is_done());
        let outcome = if has_fault() {
            StepOutcome::Passed
        } else {
            StepOutcome::NoFault
        };
        self.give_up(outcome, &fault_values(false));
        clear_mark();
    }

    /// Returns whether both processors may be timed beside each other. The report then says
    /// that the measurement runs.
    pub(crate) fn may_measure(&mut self, has_supplies: bool) -> bool {
        if self.step != Step::BothCores || self.is_over {
            return false;
        }
        let flash = read_flash_setting();
        if has_supplies && flash.is_expected() {
            report(self.step, StepOutcome::Runs, &[]);
            true
        } else {
            let values = [has_supplies.into(), flash.control, flash.divider];
            self.give_up(StepOutcome::WrongSetting, &values);
            false
        }
    }

    /// Notes that the measurement has ended, and in how many blocks its result was wrong.
    pub(crate) fn note_end(&mut self, wrong_blocks: u32) {
        if !self.is_over {
            let outcome = if wrong_blocks == 0 {
                StepOutcome::Passed
            } else {
                StepOutcome::WrongResult
            };
            self.give_up(outcome, &[wrong_blocks]);
        }
    }
}

impl Cores<Job<'_, '_>> for SecondCore {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_, '_>) -> bool {
        if self.is_over {
            here();
            return false;
        }
        let step = self.step;
        let report = |outcome| report(step, outcome, &fault_values(false));
        let note_loss = || report(StepOutcome::HoldLost);
        match self.worker.join(WORK_TICKS, here, there, note_loss) {
            Ok(()) => true,
            Err(outcome) => {
                self.is_over = true;
                report(outcome);
                false
            }
        }
    }
}

/// Returns what the image tells the host about the test.
pub(crate) fn answer() -> SecondCoreAnswer {
    let mut report = StepReport::from_words(retained::STEP_REPORT.read());
    if let Some(StepReport {
        step: Step::EndlessWork,
        outcome: StepOutcome::Runs,
        values: [now, ..],
    }) = &mut report
    {
        *now = counter();
    }
    let [marker] = retained::MAILBOX_MARKER.read();
    SecondCoreAnswer {
        start: SecondCoreStart::from_words(retained::SECOND_CORE_START.read()),
        report,
        has_mailbox: marker == Mailbox::MARKER,
        has_failed_hold: retained::boot_record().is_some_and(|record| record.hold().has_failed),
    }
}
