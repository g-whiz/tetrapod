//! The way into the download mode of the chip's ROM.

use vave_recovery::{Hold, Reason, Record};

use crate::{
    boot_record, cpu, p33,
    registers::{AUDIO_CONTROL, CORE_RESET, ROM_REQUEST, USB_CONTROL_0, USB_CONTROL_1, USB_PADS},
    timer,
};

const PADS_DETACHED: u32 = 0x0c;

const AUDIO_RUN: u32 = 1 << 11;

const DOWNLOAD_MODE: &[u8; 16] = b"usb_update_mode\0";

const RESET_CORES: u32 = 1 << 4;

/// Asks the ROM for download mode and resets the chip. It holds CPU1 before its first long
/// wait, in which CPU1 could still write.
pub(crate) fn enter(reason: Reason) -> ! {
    cpu::mask_interrupts();
    // The waits below need the counter, and faulty firmware may have stopped it.
    timer::start();
    let hold = cpu::hold_cpu1();

    USB_CONTROL_0.write(0);
    USB_CONTROL_1.write(0);
    USB_PADS.write(PADS_DETACHED);
    cpu::synchronize();
    timer::wait_us(30_000);

    AUDIO_CONTROL.clear(AUDIO_RUN);
    cpu::release_write_limit();

    let has_failed_before = boot_record::read().is_some_and(|old| old.hold().has_failed);
    let record = Record::entering_download_mode(reason).with_hold(Hold {
        has_failed: hold.has_failed || has_failed_before,
        ..hold
    });
    // Nothing can be done about a record that does not read back here.
    drop(boot_record::write(record));
    for (word, bytes) in ROM_REQUEST.iter().zip(DOWNLOAD_MODE.as_chunks::<4>().0) {
        word.write(u32::from_le_bytes(*bytes));
    }
    cpu::synchronize();
    p33::stop_watchdog();

    CORE_RESET.set(RESET_CORES);
    cpu::synchronize();
    timer::wait_us(100_000);
    p33::reset_chip();
    timer::wait_us(100_000);

    drop(p33::start_watchdog());
    loop {
        core::hint::spin_loop();
    }
}
