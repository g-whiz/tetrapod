/// Stops the caller. Interrupts stay as they are.
pub(crate) fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Masks interrupts, switches the lights off, and stops, so that nothing feeds the watchdog
/// any more. A light that the last scan left on would otherwise get its full current until
/// the reset.
pub(crate) fn halt_masked() -> ! {
    mask_and_blank();
    halt()
}

#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to mask interrupts")
)]
fn mask_and_blank() {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction only changes the interrupt state, and nothing runs
    // afterwards that relies on interrupts.
    unsafe {
        core::arch::asm!("cli", "csync");
    }
    crate::panel_lines::blank();
}

#[cfg(all(target_os = "none", feature = "recovery-test"))]
#[expect(
    unsafe_code,
    reason = "Rust has no other way to read the number of the core"
)]
fn is_second_core() -> bool {
    let number: u32;
    // SAFETY: The instruction only reads the number of the core that runs it.
    unsafe { core::arch::asm!("{} = cnum", out(reg) number, options(nomem, nostack)) };
    number != 0
}

/// Stops the image. In a test build, the first processor also holds the second one, which
/// could otherwise run on until the watchdog resets the chip. A panic of the second one
/// touches nothing.
#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    #[cfg(feature = "emulator-log")]
    crate::emulator_log::write_line(concat!(env!("CARGO_BIN_NAME"), ": panic"));
    #[cfg(feature = "recovery-test")]
    {
        if is_second_core() {
            halt()
        }
        mask_and_blank();
        crate::recovery::hold_second_core();
    }
    halt_masked()
}

// The host has a panic handler of its own, so there this may be the only use.
#[cfg(not(target_os = "none"))]
const _: fn() -> ! = halt_masked;
