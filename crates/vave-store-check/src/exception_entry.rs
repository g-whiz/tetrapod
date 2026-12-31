//! The entry of processor exceptions, to which `vector.rs` leads.

#![expect(
    unsafe_code,
    reason = "Rust has no interrupt handlers for this processor"
)]

use core::arch::global_asm;

// The start-up code copies this section to RAM with the data. There, the entry can be
// fetched while the flash window is off.
global_asm!(
    ".section .cpu1.text.vave_exception_entry,\"ax\",@progbits",
    ".p2align 2",
    ".globl vave_exception_entry",
    "vave_exception_entry:",
    "cli",
    "csync",
    "1: goto 1b",
);
