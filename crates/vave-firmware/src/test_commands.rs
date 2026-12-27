//! Commands of the host that only a test build obeys.

use fm1::time::{Timers, cycles};
use vave_recovery::{FailingStarts, MESSAGE_BYTES, Record, StartFailure, TestCommand};

use crate::stop;

/// Obeys the commands among the messages that the main loop takes.
#[derive(Debug)]
pub(crate) struct TestCommands {
    audio_reports: bool,
    plays_demo: bool,
}

impl TestCommands {
    pub(crate) const fn new() -> Self {
        Self {
            audio_reports: true,
            plays_demo: false,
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
    if boot_count() == Some(0) {
        store(FailingStarts {
            failure,
            left: FailingStarts::MAX_STARTS,
        });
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

/// Stores the control register of the second processor in a record in RAM. No start-up code
/// before this call writes it.
pub(crate) fn store_second_core() {
    #[cfg(target_os = "none")]
    retained::SECOND_CORE.write(vave_recovery::SecondCore { control: control() }.to_words());
}

#[cfg(target_os = "none")]
#[expect(unsafe_code, reason = "no safe function reads this register")]
fn control() -> u32 {
    let register = core::ptr::with_exposed_provenance::<u32>(0x01ee_e004);
    // SAFETY: The address is an aligned register of the processor, and reading it changes
    // nothing.
    unsafe { register.read_volatile() }
}

fn boot_count() -> Option<u32> {
    // The service interrupt may replace the record between two reads of a word,
    // and two equal readings show that it did not.
    let words = loop {
        let words = retained::BOOT_RECORD.read();
        if retained::BOOT_RECORD.read() == words {
            break words;
        }
    };
    Record::from_words(words).map(Record::count)
}

/// RAM above the memory of Rust, which keeps its contents over a reset.
pub(crate) mod retained {
    use core::ptr::with_exposed_provenance_mut;

    #[cfg(target_os = "none")]
    use vave_recovery::{CodeWindows, SecondCore};
    use vave_recovery::{FailingStarts, Record, interface};

    pub(super) const BOOT_RECORD: Words<{ Record::WORDS }> = Words(interface::BOOT_RECORD_ADDRESS);
    pub(super) const FAILING_STARTS: Words<{ FailingStarts::WORDS }> =
        Words(FailingStarts::ADDRESS);
    #[cfg(target_os = "none")]
    pub(crate) const CODE_WINDOWS: Words<{ CodeWindows::WORDS }> = Words(CodeWindows::ADDRESS);
    #[cfg(target_os = "none")]
    pub(super) const SECOND_CORE: Words<{ SecondCore::WORDS }> = Words(SecondCore::ADDRESS);

    /// Words at a fixed address. The constants above are the only values.
    pub(crate) struct Words<const N: usize>(usize);

    impl<const N: usize> Words<N> {
        #[expect(unsafe_code, reason = "this RAM lies outside the memory of Rust")]
        pub(super) fn read(&self) -> [u32; N] {
            let address = with_exposed_provenance_mut::<[u32; N]>(self.0);
            // SAFETY: The linker leaves this aligned RAM free, and any words in
            // it are valid, also a mix of two records. Only CPU0 uses it, and the
            // volatile access tolerates an interrupt that writes to it.
            unsafe { address.read_volatile() }
        }

        #[expect(unsafe_code, reason = "this RAM lies outside the memory of Rust")]
        pub(crate) fn write(&self, words: [u32; N]) {
            let address = with_exposed_provenance_mut::<[u32; N]>(self.0);
            // SAFETY: As for `read`.
            unsafe { address.write_volatile(words) };
        }
    }
}
