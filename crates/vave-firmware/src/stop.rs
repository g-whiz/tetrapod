pub(crate) fn halt() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    #[cfg(feature = "emulator-log")]
    crate::emulator_log::write_line(concat!(env!("CARGO_BIN_NAME"), ": panic"));
    halt()
}
