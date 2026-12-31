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
use vave_project::{
    FlashPlace, PAGE_BYTES, PageIndex, ProjectFlash as _, SectorIndex, StoredCopy, crc32,
};
use vave_recovery::{Record, SectorAnswer, SectorMark, SectorState};

use crate::{
    flash_store::{self, PAUSE_TICKS, in_the_dark},
    recovery::hold_second_core,
    retained, stop,
};

/// The sector that the driver lets this build write.
const PLACE: FlashPlace = match FlashPlace::new(3) {
    Ok(place) => place,
    Err(_) => panic!("there are five places"),
};
const SECTOR: SectorIndex = match SectorIndex::new(1) {
    Ok(sector) => sector,
    Err(_) => panic!("a place has four sectors"),
};
const _: () = assert!(
    matches!(
        store_range::address(PLACE.number() as u32, Unit::Sector, SECTOR.number() as u32),
        Some(address) if address == TEST_SECTOR.start
    ),
    "the driver refuses every other sector"
);
const PAGES: u8 = 16;
/// How often the header of a project is read before its place counts as free.
const PROJECT_READS: u8 = 8;
const SECTOR_BYTES: usize = PAGES as usize * PAGE_BYTES;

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
        let result = if self.holds_project() {
            Err(Refusal::Project)
        } else {
            flash_store::open(&mut self.flash)
        };
        match result {
            Ok(()) => self.answer.state = SectorState::Writing,
            Err(Refusal::Battery) => self.answer.state = SectorState::LowBattery,
            Err(refusal) => self.refuse(refusal),
        }
        self.last_end = cycles();
    }

    /// Returns whether the place of the sector holds a copy of a project. One that can be read
    /// only now and then counts too.
    fn holds_project(&mut self) -> bool {
        (0..PROJECT_READS).any(|_| {
            self.flash.refresh(PLACE);
            StoredCopy::read(self.flash.bytes(PLACE)).is_some()
        })
    }

    fn refuse(&mut self, refusal: Refusal) {
        clear_mark();
        self.answer.state = SectorState::Refused;
        self.answer.refusal = refusal as u8;
    }

    /// Erases the sector first, and then programs one page after the other.
    fn write_next(&mut self) {
        let done = self.answer.operations;
        note_begun(done);
        let start = cycles();
        if self.flash.wait().is_err() {
            self.refuse(self.flash.last_refusal().unwrap_or(Refusal::Bus));
            return;
        }
        let result = match done.checked_sub(1) {
            None => in_the_dark(|| self.flash.erase_now(PLACE, SECTOR)),
            Some(page) => {
                let Ok(index) = PageIndex::new(SECTOR.number() * PAGES + page) else {
                    self.refuse(Refusal::Address);
                    return;
                };
                let first = usize::from(page) * PAGE_BYTES;
                let bytes = core::array::from_fn(|offset| pattern(first + offset));
                in_the_dark(|| self.flash.program_now(PLACE, index, &bytes))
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
            self.compare();
        }
    }

    /// Compares the sector with the pattern, through the window.
    fn compare(&mut self) {
        let (sectors, _) = self.flash.bytes(PLACE).as_chunks::<SECTOR_BYTES>();
        let sector = sectors.get(usize::from(SECTOR.number()));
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
