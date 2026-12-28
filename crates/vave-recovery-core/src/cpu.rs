//! The instructions and the control registers of CPU0 that the core needs.

use vave_recovery::{Hold, SecondCoreStart};

use crate::registers::{
    ACCESS_KEY, CPU1_CONTROL, FAULTS, FAULTS_CLEAR, FAULTS_ENABLE, MAILBOX_COUNTER,
    SECOND_CORE_START, TIMER4_CONTROL, TIMER4_COUNT, WRITE_LIMIT,
};

const CPU1_HOLD: u32 = 1 << 1;
const CPU1_RUN: u32 = 1 << 3;
const HOLD_ATTEMPTS: usize = 3;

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

/// Opens or closes the access to the debug registers, and returns whether it was open.
pub(crate) fn set_debug_access(open: bool) -> bool {
    // A write toggles the access, so a redundant one would undo it.
    let was_open = ACCESS_KEY.read() & 1 != 0;
    if was_open != open {
        ACCESS_KEY.write(ACCESS_TOGGLE);
    }
    synchronize();
    was_open
}

pub(crate) fn shared_faults() -> u32 {
    FAULTS.read()
}

pub(crate) fn clear_shared_faults(faults: u32) {
    FAULTS_CLEAR.write(faults);
    synchronize();
}

fn cpu1_is_held() -> bool {
    CPU1_CONTROL.read() & CPU1_HOLD != 0
}

/// Holds CPU1, unless it is held already, as it is until something starts it. Returns
/// whether it ran and whether the hold failed.
///
/// The run bit cannot decide this, because on the chip it reads 0 even while CPU1
/// runs. The caller goes on when the hold does not read back, because a request
/// for download mode beside a running CPU1 is better than none.
pub(crate) fn hold_cpu1() -> Hold {
    if cpu1_is_held() {
        return Hold::default();
    }
    // The hold can cut off a bus access of CPU1, which would raise a fault.
    let access = set_debug_access(true);
    let enabled = FAULTS_ENABLE.read();
    FAULTS_ENABLE.write(enabled & !BUS_FAULTS);
    synchronize();

    for _ in 0..HOLD_ATTEMPTS {
        CPU1_CONTROL.set(CPU1_HOLD);
        CPU1_CONTROL.clear(CPU1_RUN);
        synchronize();
        crate::timer::wait_us(10);
        if cpu1_is_held() {
            break;
        }
    }
    clear_shared_faults(BUS_FAULTS);
    FAULTS_ENABLE.write(enabled);
    synchronize();
    set_debug_access(access);
    Hold {
        has_failed: !cpu1_is_held(),
        found_running: true,
    }
}

/// What the start finds of TIMER4, which the core restarts.
pub(crate) fn timer_before_start() -> [u32; 2] {
    [TIMER4_CONTROL.read(), TIMER4_COUNT.read()]
}

/// Looks at CPU1 twice, with 1 ms of the running timer between, and stores what it found.
pub(crate) fn record_cpu1(timer: [u32; 2]) {
    let look = || (CPU1_CONTROL.read(), MAILBOX_COUNTER.read());
    let first = look();
    crate::timer::wait_us(1_000);
    let second = look();
    let found = SecondCoreStart {
        controls: [first.0, second.0],
        counters: [first.1, second.1],
        timer,
    };
    for (word, value) in SECOND_CORE_START.into_iter().zip(found.to_words()) {
        word.write(value);
    }
    synchronize();
}

/// Lets CPU0 write to all of its RAM.
pub(crate) fn release_write_limit() {
    set_debug_access(true);
    WRITE_LIMIT.write(0);
    synchronize();
}
