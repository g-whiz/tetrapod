//! Writes the one sector of the flash that a build of the second step may write, once after
//! each command of the host.
//!
//! The command resets the chip, because the second processor must not run while the flash is
//! written, and it starts only at the start of the image.

use fm1::time::cycles;
use vave_hal::{Device, Refusal, StoreFlash, crc32};
use vave_project::{FlashPlace, PAGE_BYTES, PageIndex, ProjectFlash as _, SectorIndex};
use vave_recovery::{Record, SectorAnswer, SectorMark, SectorState, TICKS_PER_MS};

use crate::{recovery::hold_second_core, retained, scanner, stop};

/// The sector `0xd5000..0xd6000`.
const PLACE: u8 = 3;
const SECTOR: u8 = 1;
const PAGES: u8 = 16;
const SECTOR_BYTES: usize = PAGES as usize * PAGE_BYTES;

/// The lowest battery count for a write.
const BATTERY_LIMIT: u16 = 565;
/// The time between two operations. The driver asks for a feed of the watchdog after each one,
/// and learns of it at most 300 ms late.
const PAUSE_TICKS: u32 = 350 * TICKS_PER_MS;

/// Tells the next start to write the sector, unless the failed-boot counter is running.
pub(crate) fn begin() {
    if retained::boot_record().map(Record::count) == Some(0) {
        retained::SECTOR_MARK.write(SectorMark::TOLD);
        stop::halt_masked();
    }
}

/// Returns whether the last start has told this one to write, and holds the second processor
/// then. The next start is not told any more.
///
/// Interrupts are masked. The driver checks the hold before each operation.
pub(crate) fn take_mark() -> bool {
    let is_told = retained::SECTOR_MARK.read() == SectorMark::TOLD;
    retained::SECTOR_MARK.write([0; _]);
    if is_told {
        hold_second_core();
    }
    is_told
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
    pub(crate) fn new(flash: StoreFlash<Device>, is_told: bool) -> Self {
        let state = if is_told {
            SectorState::Waiting
        } else {
            SectorState::Untold
        };
        Self {
            flash,
            answer: SectorAnswer {
                state,
                ..SectorAnswer::default()
            },
            last_end: 0,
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
        self.answer.state = SectorState::Refused;
        self.answer.refusal = refusal as u8;
    }

    /// Erases the sector first, and then programs one page after the other.
    fn write_next(&mut self) {
        let done = self.answer.operations;
        let (Ok(place), Ok(sector)) = (FlashPlace::new(PLACE), SectorIndex::new(SECTOR)) else {
            return;
        };
        let start = cycles();
        let result = match done.checked_sub(1) {
            None => self.flash.erase(place, sector),
            Some(page) => {
                let Ok(index) = PageIndex::new(SECTOR * PAGES + page) else {
                    return;
                };
                let first = usize::from(page) * PAGE_BYTES;
                let bytes = core::array::from_fn(|offset| pattern(first + offset));
                self.flash.program(place, index, &bytes)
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
        if done == PAGES {
            self.flash.close();
            self.compare(place);
        }
    }

    /// Compares the sector with the pattern, through the window.
    fn compare(&mut self, place: FlashPlace) {
        let bytes = self.flash.bytes(place).iter();
        let sector = bytes
            .skip(usize::from(SECTOR) * SECTOR_BYTES)
            .take(SECTOR_BYTES);
        self.answer.crc = crc32(sector.clone());
        let is_same = sector
            .enumerate()
            .all(|(offset, byte)| *byte == pattern(offset));
        self.answer.state = if is_same {
            SectorState::Done
        } else {
            SectorState::Different
        };
    }
}
