//! Commands of the host that make a test build fail on purpose.

use fm1::time::{Timers, cycles};
use vave_recovery::{MESSAGE_BYTES, MESSAGE_HEADER, Record, SysExReader, sysex_bytes};

use crate::stop;

const HOLD_SECONDS: u32 = 4;
const FAILING_STARTS: u32 = 3;

/// Reads the commands from the packets that the main loop takes.
#[derive(Debug)]
pub(crate) struct TestCommands {
    reader: SysExReader,
    audio_reports: bool,
}

impl TestCommands {
    pub(crate) const fn new() -> Self {
        Self {
            reader: SysExReader::new(),
            audio_reports: true,
        }
    }

    /// Returns whether the audio path still reports its progress.
    pub(crate) const fn audio_reports(&self) -> bool {
        self.audio_reports
    }

    pub(crate) fn take(&mut self, packet: [u8; 4]) {
        for &byte in sysex_bytes(&packet) {
            if let Some(message) = self.reader.push(byte) {
                self.obey(message);
            }
        }
    }

    #[expect(clippy::panic, reason = "one command asks for a panic")]
    fn obey(&mut self, message: [u8; MESSAGE_BYTES]) {
        let Some(&[command, 0xf7]) = message.strip_prefix(&MESSAGE_HEADER) else {
            return;
        };
        match command {
            0x10 => stop::halt(),
            0x11 => hold(),
            0x12 => self.audio_reports = false,
            0x13 => stop::halt_masked(),
            0x14 => panic!(),
            0x15 if boot_count() == Some(0) => {
                failing_starts::store(Failure::Stop, FAILING_STARTS);
                stop::halt_masked();
            }
            0x16 if boot_count() == Some(0) => {
                failing_starts::store(Failure::NoUsb, FAILING_STARTS);
                stop::halt_masked();
            }
            _ => {}
        }
    }
}

fn hold() {
    let start = cycles();
    while cycles().wrapping_sub(start) < HOLD_SECONDS * Timers::CRYSTAL_HZ {
        core::hint::spin_loop();
    }
}

/// The way in which a start is told to fail.
#[derive(Clone, Copy, Debug)]
enum Failure {
    Stop,
    NoUsb,
}

/// Stops the image when it was told to stop at this start, and returns whether
/// it was told to run without its USB device.
pub(crate) fn fail_start_if_told() -> bool {
    let Some((failure, starts @ 1..)) = failing_starts::load() else {
        return false;
    };
    failing_starts::store(failure, starts - 1);
    match failure {
        Failure::Stop => stop::halt_masked(),
        Failure::NoUsb => true,
    }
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

/// The number of starts that are still to fail.
mod failing_starts {
    use super::{Failure, retained::FAILING_STARTS};

    const STOP: u32 = u32::from_le_bytes(*b"VBFS");
    const NO_USB: u32 = u32::from_le_bytes(*b"VBNU");
    const CHECK: u32 = 0x3c5a_a5c3;

    const fn words(failure: Failure, starts: u32) -> [u32; 3] {
        let marker = match failure {
            Failure::Stop => STOP,
            Failure::NoUsb => NO_USB,
        };
        [marker, starts, starts.rotate_left(16) ^ CHECK]
    }

    pub(super) fn load() -> Option<(Failure, u32)> {
        let found = FAILING_STARTS.read();
        let [_, starts, _] = found;
        [Failure::Stop, Failure::NoUsb]
            .into_iter()
            .find(|&failure| found == words(failure, starts))
            .map(|failure| (failure, starts))
    }

    pub(super) fn store(failure: Failure, starts: u32) {
        FAILING_STARTS.write(words(failure, starts));
    }
}

/// RAM above the memory of Rust, which keeps its contents over a reset.
mod retained {
    use core::ptr::with_exposed_provenance_mut;

    use vave_recovery::{Record, interface};

    pub(super) const BOOT_RECORD: Words<{ Record::WORDS }> = Words(interface::BOOT_RECORD_ADDRESS);
    pub(super) const FAILING_STARTS: Words<3> = Words(0x01c7_f100);

    /// Words at a fixed address. The constants above are the only values.
    pub(super) struct Words<const N: usize>(usize);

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
        pub(super) fn write(&self, words: [u32; N]) {
            let address = with_exposed_provenance_mut::<[u32; N]>(self.0);
            // SAFETY: As for `read`.
            unsafe { address.write_volatile(words) };
        }
    }
}
