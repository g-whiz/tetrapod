//! RAM above the memory of Rust, which keeps its contents over a reset.

use core::ptr::with_exposed_provenance_mut;

#[cfg(target_os = "none")]
use vave_recovery::CodeWindows;
#[cfg(feature = "recovery-test")]
use vave_recovery::{FailingStarts, SecondCoreStart, StepMark, StepReport};
use vave_recovery::{Mailbox, Record, interface};

const BOOT_RECORD: Words<{ Record::WORDS }> = Words(interface::BOOT_RECORD_ADDRESS);
#[cfg(feature = "recovery-test")]
pub(crate) const FAILING_STARTS: Words<{ FailingStarts::WORDS }> = Words(FailingStarts::ADDRESS);
#[cfg(target_os = "none")]
pub(crate) const CODE_WINDOWS: Words<{ CodeWindows::WORDS }> = Words(CodeWindows::ADDRESS);
#[cfg(feature = "recovery-test")]
pub(crate) const SECOND_CORE_START: Words<{ SecondCoreStart::WORDS }> =
    Words(SecondCoreStart::ADDRESS);
#[cfg(feature = "recovery-test")]
pub(crate) const STEP_MARK: Words<{ StepMark::WORDS }> = Words(StepMark::ADDRESS);
#[cfg(feature = "recovery-test")]
pub(crate) const STEP_REPORT: Words<{ StepReport::WORDS }> = Words(StepReport::ADDRESS);

#[cfg(any(feature = "store-sector", feature = "store"))]
pub(crate) const SECTOR_MARK: Words<{ vave_recovery::SectorMark::WORDS }> =
    Words(vave_recovery::SectorMark::ADDRESS);

/// The code and the words of the small program for the second processor.
#[cfg(feature = "recovery-test")]
pub(crate) const MAILBOX: Words<{ (Mailbox::END - Mailbox::CODE) / 4 }> = Words(Mailbox::CODE);
#[cfg(feature = "recovery-test")]
pub(crate) const MAILBOX_COUNTER: Words<1> = Words(Mailbox::COUNTER);
#[cfg(feature = "recovery-test")]
pub(crate) const MAILBOX_TIME: Words<1> = Words(Mailbox::TIME);
#[cfg(feature = "recovery-test")]
pub(crate) const MAILBOX_TIMER_CONTROL: Words<1> = Words(Mailbox::TIMER_CONTROL);
#[cfg(feature = "recovery-test")]
pub(crate) const MAILBOX_MARKER: Words<1> = Words(Mailbox::MARKER_PLACE);
pub(crate) const FAULT: Words<4> = Words(Mailbox::FAULT);

/// Words at a fixed address. The constants above are the only values.
pub(crate) struct Words<const N: usize>(usize);

impl<const N: usize> Words<N> {
    #[expect(unsafe_code, reason = "this RAM lies outside the memory of Rust")]
    pub(crate) fn read(&self) -> [u32; N] {
        let address = with_exposed_provenance_mut::<[u32; N]>(self.0);
        // SAFETY: The linker leaves this aligned RAM free, and any words in
        // it are valid, also a mix of two records. The volatile access tolerates an
        // interrupt or the second processor that writes to it.
        unsafe { address.read_volatile() }
    }

    #[expect(unsafe_code, reason = "this RAM lies outside the memory of Rust")]
    pub(crate) fn write(&self, words: [u32; N]) {
        let address = with_exposed_provenance_mut::<[u32; N]>(self.0);
        // SAFETY: As for `read`.
        unsafe { address.write_volatile(words) };
    }
}

/// Returns the boot record of the recovery core, if it is valid.
pub(crate) fn boot_record() -> Option<Record> {
    // The service interrupt may replace the record between two reads of a word,
    // and two equal readings show that it did not.
    let words = loop {
        let words = BOOT_RECORD.read();
        if BOOT_RECORD.read() == words {
            break words;
        }
    };
    Record::from_words(words)
}
