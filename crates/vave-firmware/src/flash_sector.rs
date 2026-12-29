//! Writes the one sector of the flash that a build with the feature `store-sector` may write,
//! after two commands of the host.
//!
//! The first command resets the chip, because the second processor must not run while the
//! flash is written, and it starts only at the start of the image. The second one orders the
//! write. The order never outlives the start that gets it: a start can end before this code
//! runs, for example in the download mode of the bootloader, and nothing here would notice.

use fm1::time::cycles;
use vave_hal::{
    Device, Refusal, StoreFlash,
    store_range::{self, TEST_SECTOR, Unit},
};
use vave_project::{FlashPlace, PAGE_BYTES, PageIndex, ProjectFlash as _, SectorIndex, crc32};
use vave_recovery::{Record, SectorAnswer, SectorMark, SectorState, TICKS_PER_MS};

use crate::{panel_lines, recovery::hold_second_core, retained, scanner, stop};

/// The sector that the driver lets this build write.
const PLACE: u8 = 3;
const SECTOR: u8 = 1;
const _: () = assert!(
    matches!(
        store_range::address(PLACE as u32, Unit::Sector, SECTOR as u32),
        Some(address) if address == TEST_SECTOR.start
    ),
    "the driver refuses every other sector"
);
const PAGES: u8 = 16;
const SECTOR_BYTES: usize = PAGES as usize * PAGE_BYTES;

/// The lowest battery count for a write.
const BATTERY_LIMIT: u16 = 565;
/// The time between two operations. The driver asks for a feed of the watchdog after each one,
/// and learns of it at most 300 ms late.
const PAUSE_TICKS: u32 = 350 * TICKS_PER_MS;

/// Returns what the last start has left, and clears it, so that no later start finds it.
///
/// It runs directly after the recovery core, before anything else can end the start. A mark
/// that prepares counts only in the first start after it.
pub(crate) fn take_mark() -> Option<SectorMark> {
    let mark = SectorMark::from_words(retained::SECTOR_MARK.read());
    clear_mark();
    mark.filter(|mark| {
        *mark != SectorMark::Prepare || retained::boot_record().map(Record::count) == Some(1)
    })
}

fn clear_mark() {
    retained::SECTOR_MARK.write([0; _]);
}

/// Returns a byte of the pattern. Each page is different, and so are its halves.
fn pattern(offset: usize) -> u8 {
    let [low, high, ..] = offset.to_le_bytes();
    low.wrapping_mul(7) ^ high.wrapping_mul(0x35) ^ 0xa5
}

/// The write of the sector, step by step in the main loop.
#[derive(Debug)]
pub(crate) struct SectorWriter {
    flash: StoreFlash<Device>,
    answer: SectorAnswer,
    last_end: u32,
}

impl SectorWriter {
    /// Holds the second processor for a start that is prepared for a write. The driver checks
    /// the hold before each operation.
    ///
    /// Interrupts are masked, and nothing has started the second processor.
    pub(crate) fn new(flash: StoreFlash<Device>, mark: Option<SectorMark>) -> Self {
        let (state, operations) = match mark {
            None => (SectorState::Untold, 0),
            Some(SectorMark::Prepare) => {
                hold_second_core();
                (SectorState::Prepared, 0)
            }
            Some(SectorMark::Begun { operations }) => (SectorState::Interrupted, operations),
        };
        Self {
            flash,
            answer: SectorAnswer {
                state,
                operations,
                ..SectorAnswer::default()
            },
            last_end: 0,
        }
    }

    /// Obeys the command of the host. A prepared start takes it as the order to write. Any
    /// other one prepares the next start, unless the failed-boot counter is running.
    pub(crate) fn obey(&mut self) {
        match self.answer.state {
            SectorState::Prepared => self.answer.state = SectorState::Waiting,
            SectorState::Waiting | SectorState::Writing => {}
            _ if retained::boot_record().map(Record::count) == Some(0) => {
                retained::SECTOR_MARK.write(SectorMark::Prepare.to_words());
                stop::halt_masked();
            }
            _ => {}
        }
    }

    pub(crate) fn answer(&self) -> [u8; SectorAnswer::BYTES] {
        self.answer.to_message()
    }

    /// Goes on with the write. Returns whether an operation has held up the interrupts.
    pub(crate) fn run(&mut self) -> bool {
        match self.answer.state {
            SectorState::Waiting => {
                if retained::boot_record().map(Record::count) == Some(0) {
                    self.open();
                }
                false
            }
            SectorState::Writing if cycles().wrapping_sub(self.last_end) >= PAUSE_TICKS => {
                self.write_next();
                true
            }
            _ => false,
        }
    }

    fn open(&mut self) {
        if scanner::battery().is_none_or(|count| count < BATTERY_LIMIT) {
            self.answer.state = SectorState::LowBattery;
            return;
        }
        match self.flash.open() {
            Ok(()) => self.answer.state = SectorState::Writing,
            Err(refusal) => self.refuse(refusal),
        }
        self.last_end = cycles();
    }

    fn refuse(&mut self, refusal: Refusal) {
        clear_mark();
        self.answer.state = SectorState::Refused;
        self.answer.refusal = refusal as u8;
    }

    /// Erases the sector first, and then programs one page after the other.
    fn write_next(&mut self) {
        let done = self.answer.operations;
        let (Ok(place), Ok(sector)) = (FlashPlace::new(PLACE), SectorIndex::new(SECTOR)) else {
            return;
        };
        note_begun(done);
        let start = cycles();
        let result = match done.checked_sub(1) {
            None => in_the_dark(|| self.flash.erase(place, sector)),
            Some(page) => {
                let Ok(index) = PageIndex::new(SECTOR * PAGES + page) else {
                    return;
                };
                let first = usize::from(page) * PAGE_BYTES;
                let bytes = core::array::from_fn(|offset| pattern(first + offset));
                in_the_dark(|| self.flash.program(place, index, &bytes))
            }
        };
        self.last_end = cycles();
        let ticks = self.last_end.wrapping_sub(start);
        if result.is_err() {
            self.refuse(self.flash.last_refusal().unwrap_or(Refusal::Bus));
            return;
        }
        if done == 0 {
            self.answer.erase_ticks = ticks;
        } else {
            self.answer.longest_page_ticks = self.answer.longest_page_ticks.max(ticks);
        }
        self.answer.operations = done + 1;
        note_begun(done + 1);
        if done == PAGES {
            self.flash.close();
            self.compare(place);
        }
    }

    /// Compares the sector with the pattern, through the window.
    fn compare(&mut self, place: FlashPlace) {
        let (sectors, _) = self.flash.bytes(place).as_chunks::<SECTOR_BYTES>();
        let sector = sectors.get(usize::from(SECTOR));
        self.answer.crc = sector.map_or(0, |bytes| crc32(bytes));
        let is_same = sector.is_some_and(|bytes| {
            let mut bytes = bytes.iter().enumerate();
            bytes.all(|(offset, byte)| *byte == pattern(offset))
        });
        clear_mark();
        self.answer.state = if is_same {
            SectorState::Done
        } else {
            SectorState::Different
        };
    }
}

/// Tells the next start how far the write has come, in case this one does not end it.
fn note_begun(operations: u8) {
    retained::SECTOR_MARK.write(SectorMark::Begun { operations }.to_words());
}

/// Does the work with interrupts masked and all lights off. The service interrupt switches a
/// column off after its share of the time, so a column would keep its full current for as long
/// as the interrupt waits.
///
/// The main loop calls it, whose interrupts are on.
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to mask interrupts")
)]
fn in_the_dark<T>(work: impl FnOnce() -> T) -> T {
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
