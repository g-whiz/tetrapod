//! The words that the image shares with the emulator.

#![cfg_attr(
    target_os = "none",
    expect(
        unsafe_code,
        reason = "the emulator changes the words behind the back of the compiler"
    )
)]

use vave_store_check::{ANSWER, Answer, Command, DETAIL, FLAGS, MAILBOX};

fn read(address: u32) -> u32 {
    #[cfg(target_os = "none")]
    {
        let word = core::ptr::with_exposed_provenance::<u32>(address as usize);
        // SAFETY: The word is aligned RAM above the stacks, which nothing else uses.
        unsafe { word.read_volatile() }
    }
    #[cfg(not(target_os = "none"))]
    {
        let _ = address;
        0
    }
}

fn write(address: u32, value: u32) {
    #[cfg(target_os = "none")]
    {
        let word = core::ptr::with_exposed_provenance_mut::<u32>(address as usize);
        // SAFETY: As in `read`.
        unsafe { word.write_volatile(value) };
    }
    #[cfg(not(target_os = "none"))]
    let _ = (address, value);
}

pub(crate) fn has_flag(flag: u32) -> bool {
    read(FLAGS) & flag != 0
}

/// Returns the next command, or nothing if there is none yet.
pub(crate) fn command() -> Option<Command> {
    Command::from_word(read(MAILBOX))
}

pub(crate) fn answer(answer: Answer, detail: u32) {
    write(DETAIL, detail);
    write(ANSWER, answer as u32);
    write(MAILBOX, 0);
}
