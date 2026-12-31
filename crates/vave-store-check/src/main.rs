//! Saves, deletes, and loads projects in the emulator, as the emulator tells it to.
//!
//! The image holds no recovery core and starts no watchdog, so it must never be flashed.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

#[path = "../../vave-firmware/src/emulator_log.rs"]
mod emulator_log;
#[cfg(target_os = "none")]
mod exception_entry;
mod mailbox;
mod projects;
#[cfg(target_os = "none")]
#[path = "../../vave-firmware/src/no_recovery.rs"]
mod recovery;
mod service;
#[path = "../../vave-firmware/src/stop.rs"]
mod stop;
#[path = "../../vave-firmware/src/vector.rs"]
mod vector;

/// This image never sets up the panel, so it has no lights for [`stop`] to switch off.
mod panel_lines {
    pub(crate) const fn blank() {}
}

use fm1::{Board, entry};
use vave_hal::{Device, Facts, Reporter, Reports, StoreFlash};

use crate::service::handle as handle_service;

entry!(run);

static REPORTS: Reports = Reports::new();

#[expect(
    unsafe_code,
    reason = "the driver has to be told that nothing else uses the flash"
)]
fn run(board: Board) -> ! {
    let facts = Facts {
        exception_entry: vector::enable_exceptions(),
        ..vave_store_check::FACTS
    };
    // SAFETY: This is the first processor, and the function runs once. The entry of exceptions
    // lies in RAM, uses no stack, and does not return. The only DMA is that of the audio
    // output, which reads its buffer in RAM. Nothing uses the memory-copy unit, and `fm1`
    // leaves the flash controller, SPI0, and the pins of the chip alone.
    let device = unsafe { Device::take() };
    REPORTS.note(Reporter::Watchdog, fm1::time::cycles());
    let flash = StoreFlash::new(device, facts, &REPORTS);
    let Ok(stream) = board.audio.into_stream() else {
        emulator_log::write_line("vave-store-check: no audio output");
        stop::halt();
    };
    service::start(board.timer2, stream);
    projects::run(flash)
}
