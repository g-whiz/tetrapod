//! The small program for the second processor, which only shows that it runs. It lies in RAM
//! that no other program uses, so it does no harm if a reset leaves it running.

use vave_recovery::Mailbox;

use crate::{retained, second_core};

/// The words of the program, with zeros behind it.
const WORDS: usize = 16;

/// Copies the program into its place and empties its mailbox.
pub(crate) fn install() {
    let mut words = [0; (Mailbox::END - Mailbox::CODE) / 4];
    for (place, word) in words.iter_mut().zip(program()) {
        *place = word;
    }
    retained::MAILBOX.write(words);
    retained::MAILBOX_MARKER.write([Mailbox::MARKER]);
    second_core::synchronize();
}

#[cfg(target_os = "none")]
fn program() -> [u32; WORDS] {
    code::vave_small_worker
}

#[cfg(not(target_os = "none"))]
const fn program() -> [u32; WORDS] {
    [0; WORDS]
}

#[cfg(target_os = "none")]
mod code {
    #![expect(
        unsafe_code,
        reason = "the program is code, which Rust does not see as data"
    )]

    use core::arch::global_asm;

    use super::WORDS;

    // It uses no stack, calls nothing, and takes no interrupt. Each pass raises the counter
    // and stores the present count of TIMER4, and then its control register, behind it.
    global_asm!(
        ".section .text.vave_small_worker,\"ax\",@progbits",
        ".p2align 2",
        ".globl vave_small_worker",
        ".type vave_small_worker, @function",
        "vave_small_worker:",
        "cli",
        "r0 = 0",
        "icfg = r0",
        "r0 = {counter}",
        "r1 = {timer}",
        "r2 = 0",
        "1:",
        "r2 += 1",
        "[r0+0] = r2",
        "r3 = [r1+4]",
        "[r0+4] = r3",
        "r3 = [r1+0]",
        "[r0+{control}] = r3",
        "csync",
        "goto 1b",
        ".org vave_small_worker + 4 * {words}",
        ".size vave_small_worker, . - vave_small_worker",
        counter = const vave_recovery::Mailbox::COUNTER,
        control = const vave_recovery::Mailbox::TIMER_CONTROL - vave_recovery::Mailbox::COUNTER,
        timer = const 0x1_0800,
        words = const WORDS,
    );

    unsafe extern "C" {
        pub(super) safe static vave_small_worker: [u32; WORDS];
    }
}
