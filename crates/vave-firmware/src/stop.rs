/// Stops the caller. Interrupts stay as they are.
pub(crate) fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// Masks interrupts, switches the lights off, and stops, so that nothing feeds the watchdog
/// any more. A light that the last scan left on would otherwise get its full current until
/// the reset.
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to mask interrupts")
)]
pub(crate) fn halt_masked() -> ! {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction only changes the interrupt state, and nothing runs
    // afterwards that relies on interrupts.
    unsafe {
        core::arch::asm!("cli", "csync");
    }
    crate::panel_lines::blank();
    halt()
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    #[cfg(feature = "emulator-log")]
    crate::emulator_log::write_line(concat!(env!("CARGO_BIN_NAME"), ": panic"));
    halt_masked()
}

// The host has a panic handler of its own, so there this may be the only use.
#[cfg(not(target_os = "none"))]
const _: fn() -> ! = halt_masked;
