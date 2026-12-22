//! The instructions and the control registers of CPU0 that the core needs.

use crate::registers::{ACCESS_KEY, CPU1_CONTROL, FAULTS_CLEAR, FAULTS_ENABLE, WRITE_LIMIT};

const CPU1_HOLD: u32 = 1 << 1;
const CPU1_RUN: u32 = 1 << 3;

const ACCESS_TOGGLE: u32 = 0xe7;
const BUS_FAULTS: u32 = 0x003f_0030;

#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to mask interrupts")
)]
pub(crate) fn mask_interrupts() {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction only changes the interrupt state. Every caller
    // stops for good or resets the chip, so nothing relies on interrupts later.
    unsafe {
        core::arch::asm!("cli", "csync");
    }
}

/// Waits until the writes before it have reached the bus.
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to order bus writes")
)]
pub(crate) fn synchronize() {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction has no effect but the order of memory accesses.
    unsafe {
        core::arch::asm!("csync");
    }
}

fn set_debug_access(open: bool) {
    // A write toggles the access, so a redundant one would undo it.
    if (ACCESS_KEY.read() & 1 != 0) != open {
        ACCESS_KEY.write(ACCESS_TOGGLE);
    }
    synchronize();
}

/// Stops CPU1 if it runs.
pub(crate) fn hold_cpu1() {
    if CPU1_CONTROL.read() & CPU1_RUN == 0 {
        return;
    }
    // The hold can cut off a bus access of CPU1, which would raise a fault.
    let access = ACCESS_KEY.read() & 1 != 0;
    set_debug_access(true);
    let enabled = FAULTS_ENABLE.read();
    FAULTS_ENABLE.write(enabled & !BUS_FAULTS);
    synchronize();

    CPU1_CONTROL.set(CPU1_HOLD);
    CPU1_CONTROL.clear(CPU1_RUN);
    synchronize();

    crate::timer::wait_us(10);
    FAULTS_CLEAR.write(BUS_FAULTS);
    synchronize();
    FAULTS_ENABLE.write(enabled);
    synchronize();
    set_debug_access(access);
}

/// Lets CPU0 write to all of its RAM.
pub(crate) fn release_write_limit() {
    set_debug_access(true);
    WRITE_LIMIT.write(0);
    synchronize();
}
