//! Commands of the host that only a test build obeys.

use fm1::time::{Timers, cycles};
use vave_recovery::{
    FailingStarts, MESSAGE_BYTES, Phase, Record, StartFailure, Step, StepMark, StepReport,
    TestCommand,
};

use crate::{retained, stop};

/// Obeys the commands among the messages that the main loop takes.
#[derive(Debug)]
pub(crate) struct TestCommands {
    audio_reports: bool,
    plays_demo: bool,
    times_instructions: bool,
}

impl TestCommands {
    pub(crate) const fn new() -> Self {
        Self {
            audio_reports: true,
            plays_demo: false,
            times_instructions: false,
        }
    }

    /// Returns whether the audio path still reports its progress.
    pub(crate) const fn audio_reports(&self) -> bool {
        self.audio_reports
    }

    /// Returns whether the host has asked for the demo song since the last call.
    pub(crate) const fn take_demo(&mut self) -> bool {
        core::mem::replace(&mut self.plays_demo, false)
    }

    /// Returns whether the host has asked for the times of the instructions since the last call.
    pub(crate) const fn take_instructions(&mut self) -> bool {
        core::mem::replace(&mut self.times_instructions, false)
    }

    #[expect(clippy::panic, reason = "one command asks for a panic")]
    pub(crate) fn take(&mut self, message: [u8; MESSAGE_BYTES]) {
        let Some(command) = TestCommand::from_message(message) else {
            return;
        };
        match command {
            TestCommand::StopMainLoop => stop::halt(),
            TestCommand::HoldMainLoop => hold(),
            TestCommand::StopAudio => self.audio_reports = false,
            TestCommand::StopMasked => stop::halt_masked(),
            TestCommand::Panic => panic!(),
            TestCommand::FailStartsStopped => fail_starts(StartFailure::Stopped),
            TestCommand::FailStartsWithoutUsb => fail_starts(StartFailure::WithoutUsb),
            TestCommand::PlayDemo => self.plays_demo = true,
            TestCommand::SecondCore(step) => begin(step),
            TestCommand::TimeInstructions => self.times_instructions = true,
        }
    }
}

fn hold() {
    let start = cycles();
    while cycles().wrapping_sub(start) < TestCommand::HOLD_SECONDS * Timers::CRYSTAL_HZ {
        core::hint::spin_loop();
    }
}

/// Makes the next starts fail, unless the failed-boot counter is running.
fn fail_starts(failure: StartFailure) {
    if retained::boot_record().map(Record::count) == Some(0) {
        store(FailingStarts {
            failure,
            left: FailingStarts::MAX_STARTS,
        });
        stop::halt_masked();
    }
}

/// Tells the next start to carry out a step with the second processor, unless the failed-boot
/// counter is running. The planned resets would otherwise add to earlier ones.
fn begin(step: Step) {
    if retained::boot_record().map(Record::count) == Some(0) {
        retained::STEP_REPORT.write(StepReport::begun(step).to_words());
        retained::STEP_MARK.write(
            StepMark {
                step,
                phase: Phase::Begin,
            }
            .to_words(),
        );
        stop::halt_masked();
    }
}

fn store(starts: FailingStarts) {
    retained::FAILING_STARTS.write(starts.to_words());
}

/// Stops the image when it was told to stop at this start, and returns whether
/// it was told to run without its USB device.
pub(crate) fn fail_start_if_told() -> bool {
    let found = FailingStarts::from_words(retained::FAILING_STARTS.read());
    let Some(FailingStarts {
        failure,
        left: left @ 1..,
    }) = found
    else {
        return false;
    };
    store(FailingStarts {
        failure,
        left: left - 1,
    });
    match failure {
        StartFailure::Stopped => stop::halt_masked(),
        StartFailure::WithoutUsb => true,
    }
}
