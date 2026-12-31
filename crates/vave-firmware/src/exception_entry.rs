//! The entry of processor exceptions, to which `vector.rs` leads.

#![expect(
    unsafe_code,
    reason = "Rust has no interrupt handlers for this processor"
)]

use core::arch::global_asm;

use vave_recovery::{CrashMark, Mailbox, interface::Table};

use crate::{
    panel_lines::{PORT_A_ADDRESS, PORT_A_LIGHTS, PORT_H_ADDRESS, PORT_H_LIGHTS},
    stop::{AUDIO_CONTROL_ADDRESS, AUDIO_RUN},
};

/// The causes of an exception of the second processor.
const SECOND_CAUSES: usize = 0x01ee_f2d4;
/// The place in the table of the recovery core of the function that returns the causes
/// that both processors share.
const SHARED_FAULTS: usize = core::mem::offset_of!(Table, shared_faults);
/// The register that this function reads. A build that turns the flash window off reads it
/// without the core, which lies behind the window. The emulator uses the same address for its
/// log, and an image that holds it whole outside the core is refused as one for the emulator.
const FAULTS: (usize, usize) = (0x01ee_e200, 0x44);

/// The section of the entry of exceptions. The start-up code copies the second one to RAM
/// with the data, for a build that turns the flash window off.
#[cfg(not(any(feature = "store-read", feature = "store")))]
macro_rules! exception_section {
    () => {
        ".section .text.vave_exception_entry,\"ax\",@progbits"
    };
}
#[cfg(any(feature = "store-read", feature = "store"))]
macro_rules! exception_section {
    () => {
        ".section .cpu1.text.vave_exception_entry,\"ax\",@progbits"
    };
}

// An exception may come from a bad stack pointer, so its entry uses no
// stack. Nothing feeds the watchdog any more, so it resets the chip. The
// lights go off first, because a lit one would get its full current until then, and the
// audio output, which would repeat its last two blocks.
// The next start reports where the first processor stopped.
// The second processor stores what it knows and stops, and the first one goes on.
global_asm!(
    exception_section!(),
    ".p2align 1",
    ".globl vave_exception_entry",
    "vave_exception_entry:",
    "cli",
    "csync",
    ".if {starts_second_core}",
    "r0 = cnum",
    "if (r0 == 0) goto 2f",
    "r0 = {fault}",
    "r1 = {causes}",
    "r1 = [r1+0]",
    "[r0+4] = r1",
    "r1 = reti",
    "[r0+8] = r1",
    ".if {turns_window_off}",
    "r0 = {fault_registers}",
    "r0 = [r0+{faults}]",
    ".else",
    "r1 = __recovery_core",
    "r1 = [r1+{shared_faults}]",
    "call r1",
    ".endif",
    "r1 = {fault}",
    "[r1+12] = r0",
    "r0 = r1",
    "csync",
    "r1 = {marker}",
    "[r0+0] = r1",
    "csync",
    "3: goto 3b",
    "2:",
    ".endif",
    "r0 = {crash}",
    "r1 = reti",
    "[r0+8] = r1",
    "r1 = {crash_exception}",
    "[r0+4] = r1",
    "r1 = {crash_marker}",
    "[r0+0] = r1",
    "r0 = {port_a}",
    "r1 = [r0+0]",
    "r2 = {dark_a}",
    "r1 = r1 & r2",
    "[r0+0] = r1",
    "r0 = {port_h}",
    "r1 = [r0+0]",
    "r2 = {dark_h}",
    "r1 = r1 & r2",
    "[r0+0] = r1",
    "r0 = {audio_control}",
    "r1 = [r0+0]",
    "r2 = {audio_stopped}",
    "r1 = r1 & r2",
    "[r0+0] = r1",
    "csync",
    "1: goto 1b",
    starts_second_core = const crate::recovery::STARTS_SECOND_CORE as u32,
    fault = const Mailbox::FAULT,
    causes = const SECOND_CAUSES,
    shared_faults = const SHARED_FAULTS,
    turns_window_off = const cfg!(any(feature = "store-read", feature = "store")) as u32,
    fault_registers = const FAULTS.0,
    faults = const FAULTS.1,
    marker = const Mailbox::FAULT_MARKER,
    crash = const CrashMark::ADDRESS,
    crash_exception = const CrashMark::EXCEPTION,
    crash_marker = const CrashMark::MARKER,
    port_a = const PORT_A_ADDRESS,
    dark_a = const !PORT_A_LIGHTS,
    port_h = const PORT_H_ADDRESS,
    dark_h = const !PORT_H_LIGHTS,
    audio_control = const AUDIO_CONTROL_ADDRESS,
    audio_stopped = const !AUDIO_RUN,
);
