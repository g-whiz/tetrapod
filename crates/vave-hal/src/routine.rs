//! The two routines that run from RAM while the flash window is off.
//!
//! Everything here is inlined into the two entries of the device, because a call to a function
//! in the window would run whatever the bus returns. The tests run the same code with
//! simulated registers.

use core::{
    hint::black_box,
    ops::Range,
    sync::atomic::{AtomicU32, Ordering},
};

use vave_project::PAGE_BYTES;

use crate::{
    Refusal,
    registers::{RamWord, Register, Registers, is_in_ram},
    store_range::{self, PROBES, STORE, TEST_SECTOR, Unit, window_address},
};

/// The routine has done its work.
pub(crate) const DONE: u32 = 0;
/// The routine has asked for a reset of the cores. Only a simulated chip returns this.
pub(crate) const RESET: u32 = u32::MAX;

pub(crate) const PLACES: usize = vave_project::PLACES;

pub(crate) const TICKS_PER_MS: u32 = 24_000;
/// The time for the chip at each edge of the signal that selects it, a quarter of 1 us.
const EDGE_WAIT: u32 = 6;
/// How long the cache, the controller, or a byte may take.
const SHORT_WAIT: u32 = TICKS_PER_MS;
/// How long everything before an operation may take together.
const EARLY_WAIT: u32 = 10 * TICKS_PER_MS;
const ERASE_WAIT: u32 = 2_000 * TICKS_PER_MS;
const PROGRAM_WAIT: u32 = 50 * TICKS_PER_MS;
const RESET_WAIT: u32 = 20 * TICKS_PER_MS;
/// The oldest feed of the watchdog with which an operation may begin. The longest one masks the
/// interrupts for about 4 s, and the watchdog expires after 8 s.
pub(crate) const FEED_AGE: u32 = 1_000 * TICKS_PER_MS;

// How often a wait looks before it ends without the timer. One that reads the status takes at
// least 1.2 us on the bus, and another one an estimated 8 to 20 cycles of the processor. The
// longest waits end before the watchdog expires.
const EDGE_LOOKS: u32 = 4;
const SHORT_LOOKS: u32 = 50_000;
const PROGRAM_LOOKS: u32 = 60_000;
const ERASE_LOOKS: u32 = 1_500_000;
const RESET_LOOKS: u32 = 1_000_000;
const LAST_LOOKS: u32 = 100_000_000;

const CONTROLLER_ON: u32 = 1;
const CONTROLLER_BUSY: u32 = 1 << 31;
const CACHE_IDLE: u32 = 1 << 14;
const WINDOW_BASE: u32 = 0x4000;
const PINS_OF_CONTROLLER: u32 = 1 << 5;
const CHIP_SELECT: u32 = 1;
const HOLDS_CPU1: u32 = 1 << 1;
const COPY_RUNS: u32 = 1 << 1;
const COPY_DONE: u32 = 1 << 7;
const AUDIO_RUNS: u32 = 1 << 11;
const LONGEST_AUDIO_HALF: u32 = 512;
const RESET_CORES: u32 = 1 << 4;

const SPI_SPEED: u32 = 3;
const SPI_SETTING: u32 = 0x5029;
const SPI_ENABLE: u32 = 1 << 3;
const SPI_RECEIVES: u32 = 1 << 12;
const SPI_CLEAR: u32 = 1 << 14;
const SPI_FINISHED: u32 = 1 << 15;

const DESCRAMBLES: u8 = 1;
const HAS_PLAIN_RANGE: u8 = 1 << 1;
pub(crate) const LINE: u32 = 32;

/// The bits of the first status register.
const CHIP_BUSY: u8 = 1;
const MAY_WRITE: u8 = 1 << 1;

const READ_IDENTIFIER: u8 = 0x9f;
const READ_FIRST_STATUS: u8 = 0x05;
const READ_SECOND_STATUS: u8 = 0x35;
const READ: u8 = 0x03;
const PERMIT_WRITE: u8 = 0x06;
const FORBID_WRITE: u8 = 0x04;
const ERASE_SECTOR: u8 = 0x20;
const PROGRAM_PAGE: u8 = 0x02;
const ENABLE_RESET: u8 = 0x66;
const RESET_CHIP: u8 = 0x99;

/// Which byte the chip expects next, for the routine that writes.
///
/// One word in RAM holds the step while the chip is selected, and each byte moves it on. A
/// processor that jumps by itself into another transfer thus finds a step that does not fit,
/// and sends nothing. A command goes out only if the sum of the step and its code fits, too. The
/// three bytes of an address are added to the step behind them, so that the next transfer sees
/// whether the chip has the right one.
///
/// The steps are further apart than the largest byte, because the difference between two
/// transfers must not look like a byte. Zero stands for a transfer that has not ended.
mod step {
    /// The chip is not selected, or it has no byte yet.
    pub(super) const COMMAND: i32 = -200;
    pub(super) const ANSWER: i32 = 100;
    /// The command is complete.
    pub(super) const END: i32 = 1_300;
    pub(super) const CONTENTS: i32 = 1_000;
    /// The bytes of the address of an erase and of a program.
    pub(super) const ERASE: [i32; 3] = [-1_400, -1_100, -800];
    pub(super) const PROGRAM: [i32; 3] = [-500, 700, 400];
}

/// What the writing routine may change.
const WRITABLE: Range<u32> = if cfg!(all(feature = "flash-sector", not(feature = "flash-store"))) {
    TEST_SECTOR
} else {
    STORE
};

const SECTOR_STEP: u32 = Unit::Sector.bytes();
const PAGE_STEP: u32 = Unit::Page.bytes();
const LAST_SECTOR: u32 = WRITABLE.end - SECTOR_STEP;
const LAST_PAGE: u32 = WRITABLE.end - PAGE_STEP;
const _: () = assert!(
    WRITABLE.start.is_multiple_of(SECTOR_STEP) && WRITABLE.end.is_multiple_of(SECTOR_STEP),
    "the check of an address compares the numbers of sectors"
);
/// The last page of the application and of the store. The routines read nothing between the two,
/// where the data of the unit lies.
const LAST_PROBE: u32 = store_range::APPLICATION.1 - PAGE_STEP;
const LAST_STORED: u32 = STORE.end - PAGE_STEP;

/// What is known about the flash of one device.
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller has to state each fact about its device"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The identifier of the flash chip.
    pub identifier: [u8; 3],
    /// The status registers of the chip. Nothing writes them.
    pub status: [u8; 2],
    /// The control word of the controller of the window.
    pub control: u32,
    /// The bits of the control word that always read the same.
    pub stable_control: u32,
    /// The address of the entry of exceptions in RAM.
    pub exception_entry: u32,
    /// The address of a word in RAM that holds [`Facts::PARKED`] as long as the second
    /// processor waits there: it runs only code in RAM, takes no interrupts, and uses nothing
    /// in flash. With 0, the driver works only while that processor is held.
    pub parking: u32,
}

impl Facts {
    /// The word that shows that the second processor waits.
    pub const PARKED: u32 = u32::from_le_bytes(*b"VBPK");

    /// Returns what is known about the FM-1. The control word, the
    /// identifier, and the status were read on one unit. Only the bit that shows a busy
    /// controller has changed there.
    #[must_use]
    pub const fn fm1(exception_entry: u32) -> Self {
        Self {
            identifier: [0xb3, 0x60, 0x14],
            status: [0x00, 0x02],
            control: 0x0098_03b5,
            stable_control: !CONTROLLER_BUSY,
            exception_entry,
            parking: 0,
        }
    }
}

/// What the writing routine does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Request {
    Erase = 1,
    Program = 2,
}

/// The work of one call of the writing routine.
///
/// The numbers are plain words, because the routine checks them again.
#[derive(Debug)]
#[repr(C)]
pub struct Job<'a> {
    pub(crate) request: u32,
    pub(crate) place: u32,
    pub(crate) number: u32,
    pub(crate) facts: Facts,
    pub(crate) last_feed: &'a AtomicU32,
    pub(crate) page: [u8; PAGE_BYTES],
}

/// What the reading routine finds at the start.
#[derive(Debug)]
#[repr(C)]
pub struct Look {
    pub(crate) facts: Facts,
    /// The control word of the controller, as code in RAM reads it.
    pub(crate) control: u32,
    pub(crate) identifier: [u8; 3],
    pub(crate) status: [u8; 2],
    /// The first page of each place, or what the chip holds at each address of `probes`, and
    /// then what the window has shown at the last one of these that was read.
    pub(crate) pages: [[u8; PAGE_BYTES]; PLACES],
    /// The addresses to compare with the window, or zeros for a look at the store.
    pub(crate) probes: [u32; PROBES],
    /// One bit for each of them where the window shows the same bytes.
    pub(crate) matches: u32,
}

/// Why an operation does not come to its end.
#[derive(Clone, Copy)]
enum Trouble {
    /// Nothing has begun, or the chip is ready again.
    Refused(Refusal),
    /// SPI0 does not finish a byte.
    Bus,
    /// The chip stays busy, or no longer gives its identifier.
    Stuck,
    /// The controller does not take its setting back.
    Unusable,
}

/// A wait that ends by the timer, or by the number of looks if the timer stands still.
struct Wait {
    start: u32,
    ticks: u32,
    looks: u32,
}

impl Wait {
    #[inline(always)]
    fn new(registers: &mut impl Registers, ticks: u32, looks: u32) -> Self {
        Self {
            start: registers.read(Register::TIMER4_COUNT),
            ticks,
            looks,
        }
    }

    #[inline(always)]
    fn is_over(&mut self, registers: &mut impl Registers) -> bool {
        self.looks = self.looks.saturating_sub(1);
        let passed = registers
            .read(Register::TIMER4_COUNT)
            .wrapping_sub(self.start);
        passed >= self.ticks || self.looks == 0
    }
}

/// The flash chip, reached over SPI0 while the window is off.
///
/// With `COUNTS`, each transfer checks its [`step`].
struct Chip<'a, R, const COUNTS: bool> {
    registers: &'a mut R,
    /// When the routine began.
    start: u32,
    /// Whether the chip may have begun to change something.
    has_begun: bool,
    step: u32,
}

/// The registers that the routine changes and restores.
struct Saved {
    control: u32,
    owner: u32,
    spi_control: u32,
    spi_speed: u32,
    output: u32,
    direction: u32,
}

impl Saved {
    /// Reads the settings from RAM. They then take no register of the processor during a
    /// transfer, where the address needs them.
    #[inline(always)]
    fn reload(&self, registers: &mut impl Registers) -> Self {
        Self {
            control: registers.load(&self.control),
            owner: registers.load(&self.owner),
            spi_control: registers.load(&self.spi_control),
            spi_speed: registers.load(&self.spi_speed),
            output: registers.load(&self.output),
            direction: registers.load(&self.direction),
        }
    }
}

/// Returns whether the second processor says that it waits in RAM.
#[inline(always)]
fn is_parked(registers: &mut impl Registers, facts: &Facts) -> bool {
    match RamWord::new(facts.parking) {
        Some(word) => registers.read_ram(word) == Facts::PARKED,
        None => false,
    }
}

/// Checks what has to hold while the window is off, except what only a write needs.
#[inline(always)]
fn check_surroundings(registers: &mut impl Registers, facts: &Facts) -> Result<(), Refusal> {
    if registers.read(Register::CPU1_CONTROL) & HOLDS_CPU1 == 0 && !is_parked(registers, facts) {
        return Err(Refusal::SecondProcessor);
    }
    let copy = registers.read(Register::COPY_CONTROL);
    if copy & COPY_RUNS != 0 && copy & COPY_DONE == 0 {
        return Err(Refusal::CopyUnit);
    }
    let entry = registers.read(Register::EXCEPTION_ENTRY);
    if entry != facts.exception_entry || !is_in_ram(entry) {
        return Err(Refusal::ExceptionEntry);
    }
    Ok(())
}

/// Checks everything outside the flash that a write needs.
#[inline(always)]
pub(crate) fn check_before_write(
    registers: &mut impl Registers,
    facts: &Facts,
    last_feed: &AtomicU32,
) -> Result<(), Refusal> {
    check_surroundings(registers, facts)?;
    let fed = last_feed.load(Ordering::Relaxed);
    let now = registers.read(Register::TIMER4_COUNT);
    if fed == 0 || now.wrapping_sub(fed) > FEED_AGE {
        return Err(Refusal::Watchdog);
    }
    if registers.read(Register::AUDIO_CONTROL) & AUDIO_RUNS == 0 {
        return Ok(());
    }
    let start = registers.read(Register::AUDIO_BUFFER);
    let half = registers.read(Register::AUDIO_HALF);
    if half > LONGEST_AUDIO_HALF {
        return Err(Refusal::Sound);
    }
    let mut index = 0;
    while index < 2 * half {
        let Some(word) = RamWord::new(start.wrapping_add(4 * index)) else {
            return Err(Refusal::Sound);
        };
        if registers.read_ram(word) != 0 {
            return Err(Refusal::Sound);
        }
        index += 1;
    }
    Ok(())
}

/// Erases a sector or programs a page, and returns [`DONE`], the code of a [`Refusal`], or
/// [`RESET`].
#[inline(always)]
pub(crate) fn write(registers: &mut impl Registers, job: &Job<'_>) -> u32 {
    let gates = registers.close_gates();
    let result = if registers.processor() == 0 {
        check_before_write(registers, &job.facts, job.last_feed)
            .map_err(Trouble::Refused)
            .and_then(
                #[inline(always)]
                |()| {
                    with_chip::<_, true>(
                        registers,
                        &job.facts,
                        #[inline(always)]
                        |chip| chip.carry_out(job),
                    )
                },
            )
    } else {
        Err(Trouble::Refused(Refusal::Processor))
    };
    let gates = registers.load(&gates);
    finish(registers, gates, result)
}

/// Reads what the checks of the start compare, makes the store the plain range of the window,
/// and returns [`DONE`], the code of a [`Refusal`], or [`RESET`].
#[inline(always)]
pub(crate) fn look(registers: &mut impl Registers, look: &mut Look) -> u32 {
    let gates = registers.close_gates();
    let facts = look.facts;
    look.control = registers.read(Register::FLASH_CONTROL);
    let result = if registers.processor() == 0 {
        check_surroundings(registers, &facts)
            .map_err(Trouble::Refused)
            .and_then(
                #[inline(always)]
                |()| {
                    if look.probes != [0; PROBES] {
                        return compare(registers, &facts, look);
                    }
                    with_chip::<_, false>(
                        registers,
                        &facts,
                        #[inline(always)]
                        |chip| chip.look(look),
                    )
                },
            )
    } else {
        Err(Trouble::Refused(Refusal::Processor))
    };
    finish(registers, gates, result)
}

/// Reads each address of `probes` without the window, and compares the bytes with those that
/// the window shows there.
///
/// The controller descrambles the application, and the chip holds the scrambled bytes, so the
/// place is in the plain range of the window for the comparison. The range covers whole
/// sectors, and the cache forgets all of them, because it may fetch more than was read. No code
/// in flash can run in that time. A fault that leaves the range there therefore resets the
/// cores, and so does a window that then shows other bytes than before.
#[inline(always)]
fn compare(registers: &mut impl Registers, facts: &Facts, look: &mut Look) -> Result<(), Trouble> {
    let mut bit = 1;
    let [pages @ .., shown] = &mut look.pages;
    for (address, page) in look.probes.iter().copied().zip(pages) {
        if !store_range::is_probe(address) {
            return Err(Trouble::Refused(Refusal::Address));
        }
        let sector = Unit::Sector.bytes();
        let start = address & !(sector - 1);
        let end = (address + Unit::Page.bytes() + sector - 1) & !(sector - 1);
        for (flash, byte) in (address..).zip(&mut *shown) {
            *byte = registers.read_window(flash);
        }
        with_chip::<_, false>(
            registers,
            facts,
            #[inline(always)]
            |chip| {
                chip.read_page::<{ store_range::APPLICATION.0 }, LAST_PROBE>(address, page)?;
                chip.set_plain_range(start, end);
                chip.discard(start, end - start);
                Ok(())
            },
        )?;
        let mut is_same = true;
        for (flash, byte) in (address..).zip(&*page) {
            is_same &= registers.read_window(flash) == *byte;
        }
        let result = with_chip::<_, false>(
            registers,
            facts,
            #[inline(always)]
            |chip| {
                chip.set_plain_range(STORE.start, STORE.end);
                chip.discard(start, end - start);
                Ok(())
            },
        );
        if let Err(trouble) = result {
            if matches!(trouble, Trouble::Refused(_)) {
                reset(registers);
            }
            return Err(Trouble::Unusable);
        }
        for (flash, byte) in (address..).zip(&*shown) {
            if registers.read_window(flash) != *byte {
                reset(registers);
                return Err(Trouble::Unusable);
            }
        }
        look.matches |= if is_same { bit } else { 0 };
        bit <<= 1;
    }
    Ok(())
}

#[inline(always)]
fn finish(registers: &mut impl Registers, gates: u32, result: Result<(), Trouble>) -> u32 {
    let code = match result {
        Ok(()) => DONE,
        Err(Trouble::Refused(refusal)) => refusal as u32,
        Err(Trouble::Bus | Trouble::Stuck | Trouble::Unusable) => return RESET,
    };
    registers.restore_gates(gates);
    code
}

/// Takes the chip from the controller, does `work`, and gives the chip back or resets the
/// cores.
#[inline(always)]
fn with_chip<R: Registers, const COUNTS: bool>(
    registers: &mut R,
    facts: &Facts,
    work: impl FnOnce(&mut Chip<'_, R, COUNTS>) -> Result<(), Trouble>,
) -> Result<(), Trouble> {
    let start = registers.read(Register::TIMER4_COUNT);
    let saved = take(registers, facts).map_err(Trouble::Refused)?;
    let mut chip = Chip {
        registers,
        start,
        has_begun: false,
        step: step::COMMAND.cast_unsigned(),
    };
    let result = match work(&mut chip) {
        Err(Trouble::Bus) if !chip.has_begun => {
            chip.deselect();
            Err(Trouble::Refused(Refusal::Bus))
        }
        result => result,
    };
    if let Err(trouble @ (Trouble::Bus | Trouble::Stuck)) = result {
        chip.give_up(trouble);
        return Err(trouble);
    }
    let saved = if COUNTS {
        saved.reload(registers)
    } else {
        saved
    };
    if give_back(registers, facts, &saved) {
        result
    } else {
        reset(registers);
        Err(Trouble::Unusable)
    }
}

#[inline(always)]
fn take(registers: &mut impl Registers, facts: &Facts) -> Result<Saved, Refusal> {
    let mut wait = Wait::new(registers, SHORT_WAIT, SHORT_LOOKS);
    while registers.read(Register::CACHE) & CACHE_IDLE == 0 {
        if wait.is_over(registers) {
            return Err(Refusal::Busy);
        }
    }
    let mut wait = Wait::new(registers, SHORT_WAIT, SHORT_LOOKS);
    while registers.read(Register::FLASH_CONTROL) & CONTROLLER_BUSY != 0 {
        if wait.is_over(registers) {
            return Err(Refusal::Busy);
        }
    }
    let control = registers.read(Register::FLASH_CONTROL) & !CONTROLLER_BUSY;
    let has_known_mode = control & CONTROLLER_ON != 0 && (control >> 8) & 0xf <= 3;
    if !has_known_mode
        || (control ^ facts.control) & facts.stable_control != 0
        || registers.read(Register::FLASH_BASE) != WINDOW_BASE
    {
        return Err(Refusal::Controller);
    }
    let saved = Saved {
        control,
        owner: registers.read(Register::PIN_OWNER),
        spi_control: registers.read(Register::SPI_CONTROL),
        spi_speed: registers.read(Register::SPI_SPEED),
        output: registers.read(Register::PORT_D_OUTPUT),
        direction: registers.read(Register::PORT_D_DIRECTION),
    };
    registers.write(Register::PORT_D_OUTPUT, saved.output | CHIP_SELECT);
    registers.write(Register::PORT_D_DIRECTION, saved.direction & !CHIP_SELECT);
    registers.sync();
    registers.write(Register::FLASH_CONTROL, 0);
    registers.write(Register::PIN_OWNER, saved.owner & !PINS_OF_CONTROLLER);
    registers.write(Register::SPI_CONTROL, 0);
    registers.write(Register::SPI_SPEED, SPI_SPEED);
    registers.write(Register::SPI_CONTROL, SPI_SETTING);
    registers.sync();
    Ok(saved)
}

/// Turns the window on again, and returns whether the controller has taken the setting.
#[inline(always)]
fn give_back(registers: &mut impl Registers, facts: &Facts, saved: &Saved) -> bool {
    registers.write(Register::SPI_CONTROL, 0);
    registers.write(Register::SPI_SPEED, saved.spi_speed);
    registers.write(Register::PIN_OWNER, saved.owner);
    registers.write(Register::SPI_CONTROL, saved.spi_control);
    registers.sync();
    let mut tries = 0;
    loop {
        registers.write(Register::FLASH_CONTROL, saved.control);
        registers.sync();
        let control = registers.read(Register::FLASH_CONTROL);
        if (control ^ facts.control) & facts.stable_control & !CONTROLLER_BUSY == 0 {
            break;
        }
        tries += 1;
        if tries == 3 {
            return false;
        }
    }
    let output = registers.read(Register::PORT_D_OUTPUT);
    registers.write(
        Register::PORT_D_OUTPUT,
        (output & !CHIP_SELECT) | (saved.output & CHIP_SELECT),
    );
    let direction = registers.read(Register::PORT_D_DIRECTION);
    registers.write(
        Register::PORT_D_DIRECTION,
        (direction & !CHIP_SELECT) | (saved.direction & CHIP_SELECT),
    );
    registers.sync();
    true
}

#[inline(always)]
fn reset(registers: &mut impl Registers) {
    let cores = registers.read(Register::CORE_RESET);
    registers.write(Register::CORE_RESET, cores | RESET_CORES);
    registers.sync();
    registers.await_reset();
}

impl<R: Registers, const COUNTS: bool> Chip<'_, R, COUNTS> {
    #[inline(always)]
    fn select(&mut self) -> Result<(), Trouble> {
        let output = self.registers.read(Register::PORT_D_OUTPUT);
        if COUNTS
            && (output & CHIP_SELECT == 0
                || self.registers.load(&self.step) != step::COMMAND.cast_unsigned())
        {
            return Err(Trouble::Bus);
        }
        self.set_output(output & !CHIP_SELECT);
        Ok(())
    }

    #[inline(always)]
    fn deselect(&mut self) {
        let output = self.registers.read(Register::PORT_D_OUTPUT);
        self.set_output(output | CHIP_SELECT);
        if COUNTS {
            self.registers
                .store(&mut self.step, step::COMMAND.cast_unsigned());
        }
    }

    #[inline(always)]
    fn set_output(&mut self, output: u32) {
        self.registers.write(Register::PORT_D_OUTPUT, output);
        self.registers.sync();
        let mut wait = Wait::new(self.registers, EDGE_WAIT, EDGE_LOOKS);
        while !wait.is_over(self.registers) {}
    }

    /// Exchanges a byte. Before anything has begun, all waits together are limited too.
    #[inline(always)]
    fn exchange<const HERE: i32, const NEXT: i32, const VALUE: u8>(
        &mut self,
        receives: bool,
    ) -> Result<u8, Trouble> {
        self.prepare(receives);
        if COUNTS {
            let step = self.take_step();
            let step = self.registers.send::<HERE, NEXT, VALUE>(step);
            self.registers.store(&mut self.step, step);
        } else {
            self.registers.write(Register::SPI_DATA, VALUE.into());
        }
        self.finish_byte(receives)
    }

    /// Sends a byte of a page.
    #[inline(always)]
    fn send_content(&mut self, byte: u8) -> Result<(), Trouble> {
        self.prepare(false);
        let step = self.take_step();
        let step = self
            .registers
            .send_any::<{ step::CONTENTS }>(step, byte.into());
        self.registers.store(&mut self.step, step);
        self.finish_byte(false).map(|_| ())
    }

    /// Returns the step, and leaves none until the transfer has ended.
    #[inline(always)]
    fn take_step(&mut self) -> u32 {
        let step = self.registers.load(&self.step);
        self.registers.store(&mut self.step, 0);
        step
    }

    /// Sets SPI0 up for one byte.
    #[inline(always)]
    fn prepare(&mut self, receives: bool) {
        let control = self.registers.read(Register::SPI_CONTROL);
        let direction = if receives { SPI_RECEIVES } else { 0 };
        self.registers.write(
            Register::SPI_CONTROL,
            (control & !SPI_RECEIVES) | SPI_ENABLE | direction,
        );
    }

    /// Waits for the end of a byte, and returns the answer to it.
    #[inline(always)]
    fn finish_byte(&mut self, receives: bool) -> Result<u8, Trouble> {
        self.registers.sync();
        let mut wait = Wait::new(self.registers, SHORT_WAIT, SHORT_LOOKS);
        while self.registers.read(Register::SPI_CONTROL) & SPI_FINISHED == 0 {
            if wait.is_over(self.registers) {
                return Err(Trouble::Bus);
            }
        }
        if !self.has_begun {
            let now = self.registers.read(Register::TIMER4_COUNT);
            if now.wrapping_sub(self.start) >= EARLY_WAIT {
                return Err(Trouble::Bus);
            }
        }
        let [answer, ..] = if receives {
            self.registers.read(Register::SPI_DATA).to_le_bytes()
        } else {
            [0; 4]
        };
        let control = self.registers.read(Register::SPI_CONTROL);
        self.registers
            .write(Register::SPI_CONTROL, (control | SPI_CLEAR) & !SPI_ENABLE);
        Ok(answer)
    }

    #[inline(always)]
    fn send_command<const CODE: u8, const NEXT: i32>(&mut self) -> Result<(), Trouble> {
        self.exchange::<{ step::COMMAND }, NEXT, CODE>(false)
            .map(|_| ())
    }

    #[inline(always)]
    fn receive(&mut self) -> Result<u8, Trouble> {
        self.exchange::<{ step::ANSWER }, { step::ANSWER }, 0xff>(true)
    }

    /// Sends a command of one byte.
    #[inline(always)]
    fn command<const CODE: u8>(&mut self) -> Result<(), Trouble> {
        self.select()?;
        self.send_command::<CODE, { step::END }>()?;
        self.deselect();
        Ok(())
    }

    /// Sends the three bytes of an address between `FIRST` and `LAST` that is a multiple of
    /// `STEP`.
    ///
    /// The compiler may keep the address on the stack while the bus works, where a fault can
    /// change it. Each byte is therefore taken from an address that was checked after its last
    /// load, and the inverse shows a change to another address in the limits. Otherwise the
    /// command ends before the chip has a whole address, so the chip ignores it.
    ///
    /// An erase and a program have a `STEP` above 1. For them, the byte itself is compared with
    /// a second copy of the address too, so that one wrong step of its calculation is seen. The
    /// bytes before it have to be those of the same address, because a mixture of two addresses
    /// between the limits can lie outside them.
    #[inline(always)]
    fn send_address<const FIRST: u32, const LAST: u32, const STEP: u32>(
        &mut self,
        address: u32,
        inverse: u32,
    ) -> Result<(), Trouble> {
        let sent = self.send_part::<FIRST, LAST, STEP, 16>(address, inverse, 0)?;
        let sent = self.send_part::<FIRST, LAST, STEP, 8>(address, inverse, sent)?;
        self.send_part::<FIRST, LAST, STEP, 0>(address, inverse, sent)
            .map(|_| ())
    }

    /// Sends one byte of an address whose bytes in `sent` the chip already has, and returns them
    /// with it.
    #[inline(always)]
    fn send_part<const FIRST: u32, const LAST: u32, const STEP: u32, const SHIFT: u32>(
        &mut self,
        address: u32,
        inverse: u32,
        sent: u32,
    ) -> Result<u32, Trouble> {
        self.prepare(false);
        let mut step = if COUNTS { self.take_step() } else { 0 };
        let (mut address, mut inverse) = self.registers.hold(address, inverse);
        let mut byte = address >> SHIFT & 0xff;
        let mut follows = true;
        if STEP > 1 {
            follows = COUNTS || SHIFT == 16 || address >> SHIFT >> 8 == sent;
            [address, inverse, byte, step] =
                self.registers.hold_all([address, inverse, byte, step]);
        }
        if !follows
            || address != !inverse
            || COUNTS && self.is_outside::<FIRST, LAST>(address)
            || !COUNTS && address < FIRST
            || !COUNTS && address > LAST
            || address % STEP != 0
            || STEP > 1 && byte != !inverse >> SHIFT & 0xff
        {
            self.deselect();
            return Err(Trouble::Refused(Refusal::Address));
        }
        if COUNTS {
            // The byte that the chip has got last. In front of the first one, this is the part of
            // the address that has to be zero.
            let before = address >> SHIFT >> 8 & 0xff;
            let step = match (STEP == SECTOR_STEP, SHIFT) {
                (true, 16) => {
                    self.send_counted::<{ step::ERASE[0] }, { step::ERASE[1] }>(step, before, byte)
                }
                (true, 8) => {
                    self.send_counted::<{ step::ERASE[1] }, { step::ERASE[2] }>(step, before, byte)
                }
                (true, _) => {
                    self.send_counted::<{ step::ERASE[2] }, { step::END }>(step, before, byte)
                }
                (false, 16) => self
                    .send_counted::<{ step::PROGRAM[0] }, { step::PROGRAM[1] }>(step, before, byte),
                (false, 8) => self
                    .send_counted::<{ step::PROGRAM[1] }, { step::PROGRAM[2] }>(step, before, byte),
                (false, _) => self
                    .send_counted::<{ step::PROGRAM[2] }, { step::CONTENTS }>(step, before, byte),
            };
            self.registers.store(&mut self.step, step);
            if step == 0 {
                self.deselect();
                return Err(Trouble::Refused(Refusal::Address));
            }
        } else {
            self.registers.send_held(byte);
        }
        self.finish_byte(false)?;
        Ok(if COUNTS { 0 } else { address >> SHIFT })
    }

    /// Returns whether an address lies outside a range. Both ends of the range lie between two
    /// sectors, so the number of the sector says the same as the address, and the comparison
    /// needs fewer registers.
    #[inline(always)]
    fn is_outside<const FIRST: u32, const LAST: u32>(&mut self, address: u32) -> bool {
        let sector = self.registers.sector(address);
        sector.wrapping_sub(FIRST / SECTOR_STEP) > (LAST - FIRST) / SECTOR_STEP
    }

    #[inline(always)]
    fn send_counted<const HERE: i32, const NEXT: i32>(
        &mut self,
        step: u32,
        before: u32,
        byte: u32,
    ) -> u32 {
        self.registers
            .send_held_counted::<HERE, NEXT>(step, before, byte)
    }

    /// Sends the address of an erase or a program. After a refusal, the chip takes no write.
    #[inline(always)]
    fn send_write_address<const LAST: u32, const STEP: u32>(
        &mut self,
        address: u32,
        inverse: u32,
    ) -> Result<(), Trouble> {
        let result = self.send_address::<{ WRITABLE.start }, LAST, STEP>(address, inverse);
        if let Err(Trouble::Refused(_)) = result {
            self.command::<FORBID_WRITE>()?;
        }
        result
    }

    #[inline(always)]
    fn read_status<const CODE: u8>(&mut self) -> Result<u8, Trouble> {
        self.select()?;
        self.send_command::<CODE, { step::ANSWER }>()?;
        let status = self.receive()?;
        self.deselect();
        Ok(status)
    }

    #[inline(always)]
    fn read_identifier(&mut self) -> Result<[u8; 3], Trouble> {
        let mut identifier = [0; 3];
        self.select()?;
        self.send_command::<READ_IDENTIFIER, { step::ANSWER }>()?;
        for byte in &mut identifier {
            *byte = self.receive()?;
        }
        self.deselect();
        Ok(identifier)
    }

    #[inline(always)]
    fn read_both(&mut self) -> Result<[u8; 2], Trouble> {
        Ok([
            self.read_status::<READ_FIRST_STATUS>()?,
            self.read_status::<READ_SECOND_STATUS>()?,
        ])
    }

    #[inline(always)]
    fn await_ready(&mut self, ticks: u32, looks: u32) -> Result<(), Trouble> {
        let mut wait = Wait::new(self.registers, ticks, looks);
        while self.read_status::<READ_FIRST_STATUS>()? & CHIP_BUSY != 0 {
            if wait.is_over(self.registers) {
                return Err(Trouble::Stuck);
            }
        }
        Ok(())
    }

    #[inline(always)]
    fn pause(&mut self, ticks: u32, looks: u32) {
        let mut wait = Wait::new(self.registers, ticks, looks);
        while !wait.is_over(self.registers) {}
    }

    /// Ends whatever the chip does, and gives it time to recover.
    #[inline(always)]
    fn reset_chip(&mut self) -> Result<(), Trouble> {
        self.command::<ENABLE_RESET>()?;
        self.command::<RESET_CHIP>()?;
        self.pause(RESET_WAIT, RESET_LOOKS);
        Ok(())
    }

    /// Resets the cores with the window still off, because the chip may be at work.
    #[inline(always)]
    fn give_up(&mut self, trouble: Trouble) {
        let has_reset = matches!(trouble, Trouble::Stuck) && self.reset_chip().is_ok();
        if !has_reset {
            self.deselect();
            self.pause(ERASE_WAIT, LAST_LOOKS);
        }
        reset(self.registers);
    }

    #[inline(always)]
    fn look(&mut self, look: &mut Look) -> Result<(), Trouble> {
        look.identifier = self.read_identifier()?;
        look.status = self.read_both()?;
        if look.identifier != look.facts.identifier {
            return Err(Trouble::Refused(Refusal::Chip));
        }
        let [first, second] = look.status;
        let [usual, expected] = look.facts.status;
        // A reset between the permission to write and the write leaves the permission behind.
        if second != expected || first & !MAY_WRITE != usual {
            return Err(Trouble::Refused(Refusal::Status));
        }
        for (place, page) in (0..).zip(&mut look.pages) {
            let address = store_range::address(place, Unit::Page, 0);
            let address = address.ok_or(Trouble::Refused(Refusal::Address))?;
            self.read_page::<{ STORE.start }, LAST_STORED>(address, page)?;
        }
        self.set_plain_range(STORE.start, STORE.end);
        self.discard(STORE.start, STORE.end - STORE.start);
        Ok(())
    }

    #[inline(always)]
    fn read_page<const FIRST: u32, const LAST: u32>(
        &mut self,
        address: u32,
        page: &mut [u8; PAGE_BYTES],
    ) -> Result<(), Trouble> {
        self.select()?;
        self.send_command::<READ, { step::ANSWER }>()?;
        self.send_address::<FIRST, LAST, 1>(address, black_box(!address))?;
        for byte in page {
            *byte = self.receive()?;
        }
        self.deselect();
        Ok(())
    }

    /// Lets the controller show this part of the flash as the chip holds it.
    #[inline(always)]
    fn set_plain_range(&mut self, start: u32, end: u32) {
        let setting = self.registers.descrambling() & !HAS_PLAIN_RANGE;
        self.registers.set_descrambling(setting);
        let (first, end) = (window_address(start), window_address(end));
        self.registers.write(Register::PLAIN_FIRST, first);
        self.registers.write(Register::PLAIN_LAST, end - 1);
        let setting = setting | HAS_PLAIN_RANGE | DESCRAMBLES;
        self.registers.set_descrambling(setting);
    }

    #[inline(always)]
    fn discard(&mut self, flash: u32, bytes: u32) {
        let mut line = window_address(flash);
        let end = line + bytes;
        while line < end {
            self.registers.discard(line);
            line += LINE;
        }
        self.registers.sync();
    }

    #[inline(always)]
    fn carry_out(&mut self, job: &Job<'_>) -> Result<(), Trouble> {
        if job.request == Request::Erase as u32 {
            self.change(job, Unit::Sector)
        } else if job.request == Request::Program as u32 {
            self.change(job, Unit::Page)
        } else {
            Err(Trouble::Refused(Refusal::Address))
        }
    }

    /// Erases a sector or programs a page.
    ///
    /// The chip ignores the command for its identifier while it works. A bus that always
    /// answers 0 thus cannot pass for a chip that is ready.
    #[inline(always)]
    fn change(&mut self, job: &Job<'_>, unit: Unit) -> Result<(), Trouble> {
        let Some(address) = store_range::address_within(&WRITABLE, job.place, unit, job.number)
        else {
            return Err(Trouble::Refused(Refusal::Address));
        };
        let inverse = black_box(!address);
        if self.read_identifier()? != job.facts.identifier {
            return Err(Trouble::Refused(Refusal::Chip));
        }
        let [first, second] = self.read_both()?;
        let [usual, expected] = job.facts.status;
        if first & !MAY_WRITE != usual || second != expected {
            return Err(Trouble::Refused(Refusal::Status));
        }
        self.command::<PERMIT_WRITE>()?;
        if self.read_status::<READ_FIRST_STATUS>()? != usual | MAY_WRITE {
            self.command::<FORBID_WRITE>()?;
            return Err(Trouble::Refused(Refusal::Status));
        }
        self.has_begun = true;
        self.select()?;
        match unit {
            Unit::Sector => {
                self.send_command::<ERASE_SECTOR, { step::ERASE[0] }>()?;
                self.send_write_address::<LAST_SECTOR, SECTOR_STEP>(address, inverse)?;
                self.deselect();
                self.await_ready(ERASE_WAIT, ERASE_LOOKS)?;
            }
            Unit::Page => {
                self.send_command::<PROGRAM_PAGE, { step::PROGRAM[0] }>()?;
                self.send_write_address::<LAST_PAGE, PAGE_STEP>(address, inverse)?;
                for byte in &job.page {
                    self.send_content(*byte)?;
                }
                self.deselect();
                self.await_ready(PROGRAM_WAIT, PROGRAM_LOOKS)?;
            }
        }
        self.command::<FORBID_WRITE>()?;
        if self.read_identifier()? != job.facts.identifier {
            return Err(Trouble::Stuck);
        }
        self.discard(address, unit.bytes());
        Ok(())
    }
}
