//! The look at the flash chip at the start of a build with the driver of the project store.
//! The linker leaves the routine that writes out of a build that only reads.

use core::sync::atomic::{AtomicU32, Ordering};

use vave_hal::{Device, Facts, Found, Reports, StoreFlash};
use vave_recovery::FlashAnswer;
#[cfg(feature = "store-sector")]
use {fm1::time::cycles, vave_hal::Reporter};

/// How often the chip is read. A byte that goes wrong only now and then shows as a difference.
const LOOKS: u8 = 16;

/// The watchdog was fed at most this long ago when the recovery core has just run. It feeds
/// every 250 ms, as long as every path makes progress, or a little later when the bridge to
/// the watchdog is in use.
#[cfg(feature = "store-sector")]
const FEED_LAG_TICKS: u32 = 300 * vave_recovery::TICKS_PER_MS;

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
    let mut flash = StoreFlash::new(device, Facts::fm1(exception_entry), &REPORTS);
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
    let message = answer.to_message();
    let (words, _) = message.as_chunks::<4>();
    for (place, word) in ANSWER.iter().zip(words) {
        place.store(u32::from_le_bytes(*word), Ordering::Relaxed);
    }
    flash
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
#[cfg(feature = "store-sector")]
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
#[cfg(feature = "store-sector")]
pub(crate) fn note_feed() {
    REPORTS.note(Reporter::Watchdog, cycles().wrapping_sub(FEED_LAG_TICKS));
}
