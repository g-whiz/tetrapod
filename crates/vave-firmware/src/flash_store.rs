//! The look at the flash chip at the start of a build with the driver of the project store.
//! The linker leaves the routine that writes out of a build that only reads.

use core::sync::atomic::{AtomicU32, Ordering};

use vave_hal::{Device, Facts, Found, Refusal, Reports, StoreFlash};
use vave_recovery::FlashAnswer;
#[cfg(any(feature = "store-sector", feature = "store"))]
use {crate::panel_lines, fm1::time::cycles, vave_hal::Reporter, vave_recovery::TICKS_PER_MS};

use crate::second_core::{PARKING, Player, forget_parking};

/// How often the chip is read. A byte that goes wrong only now and then shows as a difference.
const LOOKS: u8 = 16;
/// How often it is read again while the second processor waits in RAM.
const LOOKS_BESIDE: u32 = 32;

/// The lowest battery count for a write.
#[cfg(any(feature = "store-sector", feature = "store"))]
pub(crate) const BATTERY_LIMIT: u16 = 565;
/// The time between two operations. The driver asks for a feed of the watchdog after each one,
/// and learns of it at most 300 ms late.
#[cfg(any(feature = "store-sector", feature = "store"))]
pub(crate) const PAUSE_TICKS: u32 = 350 * TICKS_PER_MS;

/// The watchdog was fed at most this long ago when the recovery core has just run. It feeds
/// every 250 ms, as long as every path makes progress, or a little later when the bridge to
/// the watchdog is in use.
#[cfg(any(feature = "store-sector", feature = "store"))]
const FEED_LAG_TICKS: u32 = 300 * TICKS_PER_MS;

static REPORTS: Reports = Reports::new();
static ANSWER: [AtomicU32; FlashAnswer::BYTES / 4] =
    [const { AtomicU32::new(0) }; FlashAnswer::BYTES / 4];

/// Reads the chip with the window off, keeps what it has found for the host, and returns the
/// driver. After a refusal, nothing touches the chip any more, and the build goes on.
///
/// # Safety
///
/// - The function runs once, on the first processor, before the second one starts and before
///   anything uses the memory-copy unit or a DMA.
/// - `exception_entry` is the address of an entry of exceptions in RAM that uses no stack and
///   nothing in flash, and does not return.
#[expect(unsafe_code, reason = "the driver takes the flash controller over")]
#[inline(never)]
pub(crate) unsafe fn look(exception_entry: u32) -> StoreFlash<Device> {
    // SAFETY: The caller promises the first three conditions. Nothing else in the image writes
    // the flash controller, SPI0, or the pins of the chip.
    let device = unsafe { Device::take() };
    // The start before this one may have ended while the second processor waited.
    forget_parking();
    let facts = Facts {
        // The build that writes one sector holds the second processor for it.
        parking: if cfg!(feature = "store-sector") {
            0
        } else {
            PARKING
        },
        ..Facts::fm1(exception_entry)
    };
    let mut flash = StoreFlash::new(device, facts, &REPORTS);
    let first = flash.found();
    let mut answer = FlashAnswer {
        controls: [first.control; 2],
        address_matches: u8::MAX,
        ..FlashAnswer::default()
    };
    describe(&mut answer, &first);
    loop {
        let found = flash.found();
        let [always, sometimes] = answer.controls;
        answer.controls = [always & found.control, sometimes | found.control];
        answer.longest_ticks = answer.longest_ticks.max(found.ticks);
        flash.prove_addresses();
        answer.address_matches &= flash.found().address_matches;
        if let Some(refusal) = flash.fault() {
            answer.refusal = refusal as u8;
            describe(&mut answer, &found);
            break;
        }
        let is_same = (
            found.identifier,
            found.status,
            found.pages_crc,
            found.blank_places,
        ) == (
            first.identifier,
            first.status,
            first.pages_crc,
            first.blank_places,
        );
        answer.differences += u8::from(!is_same);
        answer.looks += 1;
        if answer.looks == LOOKS {
            break;
        }
        flash.look_again();
    }
    keep(&answer);
    flash
}

fn keep(answer: &FlashAnswer) {
    let message = answer.to_message();
    let (words, _) = message.as_chunks::<4>();
    for (place, word) in ANSWER.iter().zip(words) {
        place.store(u32::from_le_bytes(*word), Ordering::Relaxed);
    }
}

/// Tells the host why the driver has refused the last write, or that it has not.
pub(crate) fn note_refusal(refusal: Option<Refusal>) {
    if let Some(answer) = FlashAnswer::from_message(answer()) {
        keep(&FlashAnswer {
            refusal: refusal.map_or(0, |refusal| refusal as u8),
            ..answer
        });
    }
}

/// Reads the chip with the window off while the second processor waits in RAM, and lets both
/// processors read the application through the window after each time. If one of them goes
/// wrong, nothing is written until the next start.
///
/// It runs at the start, before anything uses the memory-copy unit or a DMA.
#[inline(never)]
pub(crate) fn look_beside(flash: &mut StoreFlash<Device>, player: &mut Player) {
    if cfg!(feature = "store-sector") || !player.is_running() {
        return;
    }
    for part in 0..LOOKS_BESIDE {
        if flash.fault().is_some() {
            break;
        }
        player.park();
        flash.look_again();
        player.resume();
        if !player.reads_flash(part) {
            flash.turn_off(Refusal::SecondProcessor);
        }
    }
    if flash.fault().is_some() {
        note_refusal(flash.fault());
    }
}

/// Tells the host what one look has read.
fn describe(answer: &mut FlashAnswer, found: &Found) {
    answer.identifier = found.identifier;
    answer.status = found.status;
    answer.pages_crc = found.pages_crc;
    answer.blank_places = found.blank_places;
}

/// Returns the message with what [`look`] has found.
pub(crate) fn answer() -> [u8; FlashAnswer::BYTES] {
    let mut message = [0; FlashAnswer::BYTES];
    let (places, _) = message.as_chunks_mut::<4>();
    for (place, word) in places.iter_mut().zip(&ANSWER) {
        *place = word.load(Ordering::Relaxed).to_le_bytes();
    }
    message
}

/// Notes for the driver that a path has made progress.
#[cfg(any(feature = "store-sector", feature = "store"))]
pub(crate) fn note(path: vave_recovery::Path) {
    use vave_recovery::Path;

    let reporter = match path {
        Path::MainLoop => Reporter::MainLoop,
        Path::Audio => Reporter::Audio,
        Path::Usb => Reporter::Usb,
    };
    REPORTS.note(reporter, cycles());
}

/// Notes for the driver that the recovery core has just run. The time is never later than the
/// last feed of the watchdog as long as every path reports, and the driver writes only then.
#[cfg(any(feature = "store-sector", feature = "store"))]
pub(crate) fn note_feed() {
    REPORTS.note(Reporter::Watchdog, cycles().wrapping_sub(FEED_LAG_TICKS));
}

/// Does the work with interrupts masked and all lights off. The service interrupt switches a
/// column off after its share of the time, so a column would keep its full current for as long
/// as the interrupt waits.
///
/// The main loop calls it, whose interrupts are on.
#[cfg(any(feature = "store-sector", feature = "store"))]
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to mask interrupts")
)]
pub(crate) fn in_the_dark<T>(work: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "none")]
    // SAFETY: The instructions only change the interrupt state, and the ones below restore it.
    unsafe {
        core::arch::asm!("cli", "csync");
    }
    panel_lines::blank();
    let result = work();
    #[cfg(target_os = "none")]
    // SAFETY: As above. The main loop never runs with interrupts masked.
    unsafe {
        core::arch::asm!("sti", "csync");
    }
    result
}
