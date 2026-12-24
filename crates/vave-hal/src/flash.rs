use core::sync::atomic::AtomicU32;

use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, ProjectFlash, SectorIndex,
};

use crate::{
    Refusal,
    reports::Reports,
    routine::{self, ALL_PROTECTED, BOOT_AREA_PROTECTED, DONE, Facts, Job, Look, Request},
    store_range::STORE,
};

/// How long the driver waits for new reports before an operation, 100 ms.
const REPORT_WAIT: u32 = 100 * 24_000;
/// How often it looks for them if the timer stands still.
const REPORT_LOOKS: u32 = 3_000_000;
/// How often the check of the timer looks for a change.
const TIMER_LOOKS: u32 = 10_000;

/// The words after the first one of the header of an installed application, up to its name.
pub const HEADER_WORDS: usize = 7;
const HEADER_ENTRY: u32 = 0x0200_0120;
const HEADER_KIND: u32 = 0x83;
const HEADER_NAME: [u32; 3] = [
    u32::from_le_bytes(*b"app_"),
    u32::from_le_bytes(*b"area"),
    u32::from_le_bytes(*b"_hea"),
];
const HEADER_NAME_END: u32 = u32::from_le_bytes(*b"d\0\0\0");
const HEADER_BYTES: u32 = 0x120;
/// The flash address of the header.
const APPLICATION_START: u32 = 0x4000;

/// The device below the driver, or a simulated one.
///
/// Its functions are safe, because no caller outside this crate can create a [`Look`] or a
/// [`Job`].
pub trait Hardware {
    /// Returns the count of the 24 MHz crystal.
    fn ticks(&mut self) -> u32;
    /// Checks everything outside the flash that a write needs.
    ///
    /// # Errors
    ///
    /// Returns the [`Refusal`] of the first check that failed.
    fn check_before_write(&mut self, facts: &Facts, last_feed: &AtomicU32) -> Result<(), Refusal>;
    /// Runs the reading routine from RAM and removes it again. Returns the code of
    /// [`Refusal::Routine`] when the copy in RAM is not intact.
    fn look(&mut self, look: &mut Look) -> u32;
    /// Copies the writing routine to RAM.
    fn load_writer(&mut self);
    /// Returns whether the copy in RAM equals the original.
    fn has_writer(&mut self) -> bool;
    /// Runs the writing routine from RAM. The driver calls this only after
    /// [`has_writer`](Self::has_writer).
    fn write(&mut self, job: &mut Job<'_>) -> u32;
    /// Fills the place of the writing routine with zeros.
    fn remove_writer(&mut self);
    /// Returns the header of the installed application without its first word.
    fn application_header(&mut self) -> [u32; HEADER_WORDS];
    /// Returns what the window shows of a flash place.
    fn window(&self, place: FlashPlace) -> &[u8; PLACE_BYTES];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Nothing is written until the next start.
    Off(Refusal),
    Closed,
    Open,
}

/// The flash with the projects, as [`Store`](vave_project::Store) uses it.
///
/// Reading needs nothing else. Before the first step of a save or a deletion, the caller stops
/// playback, holds the second processor, fills the audio buffer with zeros, checks the battery,
/// and calls [`open`](Self::open). After the last step, it calls [`close`](Self::close). Between
/// the two, the routine that writes lies in RAM, and the boot area is protected by the chip.
///
/// Every error of the driver is a [`Refusal`] and thus a [`FlashError::Refused`]. After a
/// fault in an operation that has begun, the driver resets the cores.
#[derive(Debug)]
pub struct StoreFlash<H> {
    hardware: H,
    facts: Facts,
    reports: &'static Reports,
    state: State,
    refusal: Option<Refusal>,
    /// When the last operation ended.
    last_end: Option<u32>,
}

impl<H: Hardware> StoreFlash<H> {
    /// Checks the device and makes the store readable. Nothing is erased or programmed.
    ///
    /// The function runs before the second processor and the audio output start. If a check
    /// fails, the firmware goes on without a store: [`fault`](Self::fault) tells why, and
    /// every write is refused.
    pub fn new(hardware: H, facts: Facts, reports: &'static Reports) -> Self {
        let mut flash = Self {
            hardware,
            facts,
            reports,
            state: State::Closed,
            refusal: None,
            last_end: None,
        };
        if let Err(refusal) = flash.check() {
            flash.hardware.remove_writer();
            flash.state = State::Off(refusal);
            flash.refusal = Some(refusal);
        }
        flash
    }

    /// Returns why the store cannot be used until the next start.
    #[must_use]
    pub const fn fault(&self) -> Option<Refusal> {
        match self.state {
            State::Off(refusal) => Some(refusal),
            State::Closed | State::Open => None,
        }
    }

    /// Returns the reason of the last refusal.
    #[must_use]
    pub const fn last_refusal(&self) -> Option<Refusal> {
        self.refusal
    }

    /// Returns the simulated device, for a test.
    #[cfg(feature = "simulated-chip")]
    pub const fn hardware_mut(&mut self) -> &mut H {
        &mut self.hardware
    }

    /// Returns the simulated device at the end of a test.
    #[cfg(feature = "simulated-chip")]
    #[must_use]
    pub fn into_hardware(self) -> H {
        self.hardware
    }

    /// Prepares a save or a deletion.
    ///
    /// # Errors
    ///
    /// Returns the [`Refusal`] of the first check that failed. The flash is closed then.
    pub fn open(&mut self) -> Result<(), Refusal> {
        if self.state == State::Closed {
            self.hardware.load_writer();
            self.state = State::Open;
        }
        self.run(Request::Protect, (0, 0), None)
    }

    /// Ends a save or a deletion. The function does nothing when the flash is closed.
    pub fn close(&mut self) {
        if self.state == State::Open {
            // After a refusal, the flash is closed as well.
            let _is_released = self.run(Request::Release, (0, 0), None).is_ok();
        }
        self.shut();
    }

    fn shut(&mut self) {
        self.hardware.remove_writer();
        if self.state == State::Open {
            self.state = State::Closed;
        }
    }

    /// Makes the checks of the start.
    fn check(&mut self) -> Result<(), Refusal> {
        let first = self.hardware.ticks();
        let runs = (0..TIMER_LOOKS).any(|_| self.hardware.ticks() != first);
        if !runs {
            return Err(Refusal::Timer);
        }
        let [entry, size, kind, name @ .., name_end] = self.hardware.application_header();
        let is_header = entry == HEADER_ENTRY
            && kind & 0xff == HEADER_KIND
            && name == HEADER_NAME
            && name_end & 0xffff == HEADER_NAME_END;
        if !is_header || size <= HEADER_BYTES || size > STORE.start - APPLICATION_START {
            return Err(Refusal::Application);
        }
        let mut look = Look {
            facts: self.facts,
            identifier: [0; 3],
            status: [0; 2],
            pages: [[0; PAGE_BYTES]; routine::PLACES],
        };
        into_result(self.hardware.look(&mut look))?;
        if look.identifier != self.facts.identifier {
            return Err(Refusal::Chip);
        }
        let [first, second] = look.status;
        let [usual, expected] = self.facts.status;
        let is_left_over = first == BOOT_AREA_PROTECTED || first == ALL_PROTECTED;
        if second != expected || first != usual && !is_left_over {
            return Err(Refusal::Status);
        }
        for (place, page) in FlashPlace::all().zip(&look.pages) {
            if !self.hardware.window(place).starts_with(page) {
                return Err(Refusal::Window);
            }
        }
        if first != usual {
            self.hardware.load_writer();
            self.call(Request::Release, (0, 0), None)?;
            self.hardware.remove_writer();
        }
        Ok(())
    }

    /// Waits until every path has reported again since the last operation, which held them up.
    fn await_reports(&mut self) -> Result<(), Refusal> {
        let start = self.hardware.ticks();
        for _ in 0..REPORT_LOOKS {
            let now = self.hardware.ticks();
            if self.reports.are_fresh(now, self.last_end) {
                return Ok(());
            }
            if now.wrapping_sub(start) >= REPORT_WAIT {
                break;
            }
        }
        Err(Refusal::Reports)
    }

    /// Calls the writing routine, which is in RAM.
    fn call(
        &mut self,
        request: Request,
        (place, number): (u8, u8),
        page: Option<&[u8; PAGE_BYTES]>,
    ) -> Result<(), Refusal> {
        let mut job = Job {
            request: request as u32,
            place: place.into(),
            number: number.into(),
            facts: self.facts,
            last_feed: &self.reports.watchdog,
            page: page.copied().unwrap_or([0xff; PAGE_BYTES]),
        };
        if !self.hardware.has_writer() {
            return Err(Refusal::Routine);
        }
        let code = self.hardware.write(&mut job);
        self.last_end = Some(self.hardware.ticks());
        into_result(code)
    }

    /// Makes the checks before an operation and calls the writing routine. After a refusal,
    /// the flash is closed.
    fn run(
        &mut self,
        request: Request,
        numbers: (u8, u8),
        page: Option<&[u8; PAGE_BYTES]>,
    ) -> Result<(), Refusal> {
        let result = match self.state {
            State::Off(refusal) => Err(refusal),
            State::Closed => Err(Refusal::Closed),
            State::Open => self.await_reports().and_then(|()| {
                let last_feed = &self.reports.watchdog;
                self.hardware.check_before_write(&self.facts, last_feed)?;
                self.call(request, numbers, page)
            }),
        };
        let Err(refusal) = result else {
            return Ok(());
        };
        self.refusal = Some(refusal);
        let mut last = Err(refusal);
        if self.state == State::Open && refusal != Refusal::Bus && request != Request::Release {
            // The protection ends too if the reason of the refusal lets it. Otherwise it stays
            // until the next save, the next start, or a loss of power.
            last = self.call(Request::Release, (0, 0), None);
        }
        if last == Err(Refusal::Bus) {
            self.state = State::Off(Refusal::Bus);
        }
        self.shut();
        Err(refusal)
    }

    fn change(
        &mut self,
        request: Request,
        numbers: (u8, u8),
        page: Option<&[u8; PAGE_BYTES]>,
    ) -> Result<(), FlashError> {
        let result = self.run(request, numbers, page);
        result.map_err(|_refusal| FlashError::Refused)
    }
}

const fn into_result(code: u32) -> Result<(), Refusal> {
    if code == DONE {
        return Ok(());
    }
    Err(match Refusal::from_code(code) {
        Some(refusal) => refusal,
        None => Refusal::Bus,
    })
}

impl<H: Hardware> ProjectFlash for StoreFlash<H> {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        self.hardware.window(place)
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        self.change(Request::Erase, (place.number(), sector.number()), None)
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let numbers = (place.number(), page.number());
        self.change(Request::Program, numbers, Some(bytes))
    }
}
