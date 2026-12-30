use core::sync::atomic::AtomicU32;

use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, ProjectFlash, SectorIndex, crc32,
};

use crate::{
    Refusal,
    reports::Reports,
    routine::{self, DONE, Facts, Job, Look, Request},
    store_range::{self, PROBES, STORE},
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
    /// Makes the cache of the window forget a flash place.
    fn discard(&mut self, place: FlashPlace);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Nothing is written until the next start.
    Off(Refusal),
    Closed,
    Open,
}

/// What the last look at the flash chip has found. A part that the look did not reach is 0.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The identifier.
    pub identifier: [u8; 3],
    /// Both status registers.
    pub status: [u8; 2],
    /// The control word of the controller of the window, before the look.
    pub control: u32,
    /// The CRC-32 of the first 256 bytes of each place, one after the other, as the chip gave
    /// them without the window.
    pub pages_crc: u32,
    /// One bit for each place whose first 256 bytes are erased.
    pub blank_places: u8,
    /// How long the look took, in ticks of the 24 MHz crystal.
    pub ticks: u32,
    /// One bit for each of the four places of the application where a read without the window
    /// has given what the window shows, and nothing that also stands at another of them. Only
    /// [`StoreFlash::prove_addresses`] sets it.
    pub address_matches: u8,
}

/// The flash with the projects, as [`Store`](vave_project::Store) uses it.
///
/// Reading needs nothing else. Before the first step of a save or a deletion, the caller stops
/// playback, holds the second processor or lets it wait in RAM (see [`Facts::parking`]), fills
/// the audio buffer with zeros, checks the battery, and calls [`open`](Self::open). After the last step, it calls [`close`](Self::close). Only
/// between the two, the routine that writes lies in RAM.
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
    /// When the last operation since the flash was opened ended, or when it was opened.
    last_end: Option<u32>,
    found: Found,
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
            found: Found::default(),
        };
        flash.hardware.remove_writer();
        flash.look_again();
        flash
    }

    /// Refuses every write until the next start, because the caller has found a fault that the
    /// driver cannot see.
    pub const fn turn_off(&mut self, refusal: Refusal) {
        self.state = State::Off(refusal);
        self.refusal = Some(refusal);
    }

    /// Makes the checks of [`new`](Self::new) once more, unless one has failed already. The second
    /// processor may run by now, if it waits in RAM as [`Facts::parking`] says.
    pub fn look_again(&mut self) {
        if self.fault().is_none()
            && let Err(refusal) = self.check()
        {
            self.state = State::Off(refusal);
            self.refusal = Some(refusal);
        }
    }

    /// Reads four places of the application without the window, and compares them with what
    /// the window shows, under the conditions of [`new`](Self::new). The addresses differ so
    /// that one that goes wrong on the bus gives other bytes. If one differs, the store cannot
    /// be used.
    pub fn prove_addresses(&mut self) {
        if self.fault().is_none()
            && let Err(refusal) = self.compare_addresses()
        {
            self.state = State::Off(refusal);
            self.refusal = Some(refusal);
        }
    }

    fn compare_addresses(&mut self) -> Result<(), Refusal> {
        const ALL: u8 = (1 << PROBES) - 1;
        let [_, size, ..] = self.hardware.application_header();
        let mut look = self.empty_look();
        look.probes = store_range::probes(size).ok_or(Refusal::Application)?;
        into_result(self.hardware.look(&mut look))?;
        let (pages, _) = look.pages.split_at(PROBES);
        let is_unlike_others = |index: usize| {
            pages
                .get(index)
                .is_some_and(|page| pages.iter().filter(|other| *other == page).count() == 1)
        };
        self.found.address_matches = (0..PROBES)
            .filter(|index| look.matches >> index & 1 != 0 && is_unlike_others(*index))
            .fold(0, |matches, index| matches | 1 << index);
        if self.found.address_matches == ALL {
            Ok(())
        } else {
            Err(Refusal::Addresses)
        }
    }

    const fn empty_look(&self) -> Look {
        Look {
            facts: self.facts,
            control: 0,
            identifier: [0; 3],
            status: [0; 2],
            pages: [[0; PAGE_BYTES]; routine::PLACES],
            probes: [0; PROBES],
            matches: 0,
        }
    }

    /// Returns what the last look at the chip has found.
    #[must_use]
    pub const fn found(&self) -> Found {
        self.found
    }

    /// Returns why the store cannot be used until the next start.
    #[must_use]
    pub const fn fault(&self) -> Option<Refusal> {
        match self.state {
            State::Off(refusal) => Some(refusal),
            State::Closed | State::Open => None,
        }
    }

    /// Returns the reason of the last refusal since the flash was opened, or why it cannot be
    /// used.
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
        self.refusal = None;
        let result = self.await_reports().and_then(|()| self.prepare());
        // The first operation waits until every path has reported once more.
        self.last_end = Some(self.hardware.ticks());
        result.inspect_err(|refusal| self.refuse(*refusal))
    }

    /// Ends a save or a deletion. The function does nothing when the flash is closed.
    pub fn close(&mut self) {
        self.hardware.remove_writer();
        // The time says nothing any more once the counter has come round.
        self.last_end = None;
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
        let mut look = self.empty_look();
        let start = self.hardware.ticks();
        let code = self.hardware.look(&mut look);
        let ticks = self.hardware.ticks().wrapping_sub(start);
        let is_blank = |page: &[u8; PAGE_BYTES]| page.iter().all(|byte| *byte == 0xff);
        self.found = Found {
            identifier: look.identifier,
            status: look.status,
            control: look.control,
            pages_crc: if code == DONE {
                crc32(look.pages.as_flattened())
            } else {
                0
            },
            blank_places: look
                .pages
                .iter()
                .rev()
                .fold(0, |blank, page| blank << 1 | u8::from(is_blank(page))),
            ticks,
            address_matches: 0,
        };
        into_result(code)?;
        for (place, page) in FlashPlace::all().zip(&look.pages) {
            if !self.hardware.window(place).starts_with(page) {
                return Err(Refusal::Window);
            }
        }
        Ok(())
    }

    /// Waits until every path has reported again since the last operation, which held them up.
    ///
    /// The caller has interrupts on, because the paths report from there. After the wait, it may
    /// mask them for [`erase_now`](Self::erase_now) or [`program_now`](Self::program_now).
    ///
    /// # Errors
    ///
    /// Returns [`FlashError::Refused`] if a path does not report in time. The flash is closed then.
    pub fn wait(&mut self) -> Result<(), FlashError> {
        self.await_reports().map_err(|refusal| {
            self.refuse(refusal);
            FlashError::Refused
        })
    }

    /// Erases a sector like [`ProjectFlash::erase`], but does not wait for the reports.
    ///
    /// # Errors
    ///
    /// Returns [`FlashError::Refused`] if a check fails. The flash is closed then.
    pub fn erase_now(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        self.change(Request::Erase, (place.number(), sector.number()), None)
    }

    /// Programs a page like [`ProjectFlash::program`], but does not wait for the reports.
    ///
    /// # Errors
    ///
    /// Returns [`FlashError::Refused`] if a check fails. The flash is closed then.
    pub fn program_now(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let numbers = (place.number(), page.number());
        self.change(Request::Program, numbers, Some(bytes))
    }

    /// Does nothing while the flash is not open, so that the operation gives the reason.
    fn await_reports(&mut self) -> Result<(), Refusal> {
        if self.state != State::Open {
            return Ok(());
        }
        let start = self.hardware.ticks();
        for _ in 0..REPORT_LOOKS {
            let hardware = &mut self.hardware;
            if self.reports.are_fresh(|| hardware.ticks(), self.last_end) {
                return Ok(());
            }
            if self.hardware.ticks().wrapping_sub(start) >= REPORT_WAIT {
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
        let code = self.hardware.write(&mut job);
        self.last_end = Some(self.hardware.ticks());
        into_result(code)
    }

    /// Makes the checks before an operation.
    fn prepare(&mut self) -> Result<(), Refusal> {
        match self.state {
            State::Off(refusal) => Err(refusal),
            State::Closed => Err(Refusal::Closed),
            State::Open => {
                let hardware = &mut self.hardware;
                if !self.reports.are_fresh(|| hardware.ticks(), self.last_end) {
                    return Err(Refusal::Reports);
                }
                let last_feed = &self.reports.watchdog;
                self.hardware.check_before_write(&self.facts, last_feed)?;
                if self.hardware.has_writer() {
                    Ok(())
                } else {
                    Err(Refusal::Routine)
                }
            }
        }
    }

    /// Notes a refusal and closes the flash.
    fn refuse(&mut self, refusal: Refusal) {
        self.refusal = Some(refusal);
        if refusal == Refusal::Bus {
            self.state = State::Off(refusal);
        }
        self.close();
    }

    fn change(
        &mut self,
        request: Request,
        numbers: (u8, u8),
        page: Option<&[u8; PAGE_BYTES]>,
    ) -> Result<(), FlashError> {
        let result = self
            .prepare()
            .and_then(|()| self.call(request, numbers, page));
        result.map_err(|refusal| {
            self.refuse(refusal);
            FlashError::Refused
        })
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

    fn refresh(&mut self, place: FlashPlace) {
        self.hardware.discard(place);
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        self.wait()?;
        self.erase_now(place, sector)
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        self.wait()?;
        self.program_now(place, page, bytes)
    }
}
