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
    registers::{RamWord, Register, Registers, Since, is_in_ram},
    step,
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
pub(crate) const RESET_CORES: u32 = 1 << 4;

const FLASH_CONTROL: u32 = Register::FLASH_CONTROL.address();
const OUTPUT: u32 = Register::PORT_D_OUTPUT.address();
const SPI_CONTROL: u32 = Register::SPI_CONTROL.address();
const SPI_DATA: u32 = Register::SPI_DATA.address();

const SPI_SPEED: u32 = 3;
const SPI_SETTING: u32 = 0x5029;
pub(crate) const SPI_ENABLE: u32 = 1 << 3;
const SPI_RECEIVES: u32 = 1 << 12;
const SPI_CLEAR: u32 = 1 << 14;
pub(crate) const SPI_FINISHED: u32 = 1 << 15;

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
pub(crate) const ERASE_SECTOR: u8 = 0x20;
pub(crate) const PROGRAM_PAGE: u8 = 0x02;
const ENABLE_RESET: u8 = 0x66;
const RESET_CHIP: u8 = 0x99;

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

/// What the writing routine does. The numbers are none that the routine calculates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Request {
    Erase = 1_443,
    Program = 1_739,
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
    /// The step does not fit, so nobody knows what the chip does.
    Lost,
    /// The chip stays busy, or no longer gives its identifier.
    Stuck,
    /// The controller does not take its setting back.
    Unusable,
}

/// A wait that ends by the timer, or by the number of looks if the timer stands still.
struct Wait {
    start: u32,
    looks: u32,
}

impl Wait {
    #[inline(always)]
    fn new(registers: &mut impl Registers, looks: u32) -> Self {
        Self {
            start: registers.read(Register::TIMER4_COUNT),
            looks,
        }
    }

    #[inline(always)]
    fn is_over<const TICKS: u32>(&mut self, registers: &mut impl Registers) -> bool {
        self.looks = self.looks.saturating_sub(1);
        let (now, ticks) = registers.time_and_limit::<TICKS>();
        now.wrapping_sub(self.start) >= ticks || self.looks == 0
    }
}

/// The flash chip, reached over SPI0 while the window is off.
///
/// With `COUNTS`, each transfer checks its [step](crate::step).
struct Chip<'a, R, const COUNTS: bool> {
    registers: &'a mut R,
    /// When the routine began.
    start: u32,
    /// Whether the chip may have begun to change something.
    has_begun: bool,
    step: &'a mut u32,
    /// The time from which [`stop`] counts.
    since: &'a mut Since,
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
    // A jump back into the checks below finds the step of a command that has not ended.
    let mut step = 0;
    registers.begin_steps(&mut step);
    let mut since = Since {
        count: 0,
        inverse: 0,
    };
    note_time(registers, &mut since);
    let result = if registers.processor() == 0 {
        check_before_write(registers, &job.facts, job.last_feed)
            .map_err(Trouble::Refused)
            .and_then(
                #[inline(always)]
                |()| {
                    with_chip::<_, true>(
                        registers,
                        &job.facts,
                        (&mut step, &mut since),
                        #[inline(always)]
                        |chip| chip.carry_out(job),
                    )
                },
            )
    } else {
        Err(Trouble::Refused(Refusal::Processor))
    };
    let code = code_of(&result);
    if code == RESET {
        return RESET;
    }
    if registers.read_at::<FLASH_CONTROL>() & CONTROLLER_ON == 0 {
        stop(registers, &mut since);
        return RESET;
    }
    code
}

/// Closes the gates of the interrupts, runs the writing routine, and opens them again. The routine
/// holds no instruction that sets the gates, because a jump there could open them with a number
/// that is left over in a register.
#[inline(always)]
pub(crate) fn with_closed_gates<R: Registers>(
    registers: &mut R,
    write: impl FnOnce(&mut R) -> u32,
) -> u32 {
    let gates = registers.close_gates();
    let code = write(registers);
    if code != RESET {
        registers.restore_gates_with_window(gates);
    }
    code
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
                        (
                            &mut 0,
                            &mut Since {
                                count: 0,
                                inverse: 0,
                            },
                        ),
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
            (
                &mut 0,
                &mut Since {
                    count: 0,
                    inverse: 0,
                },
            ),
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
            (
                &mut 0,
                &mut Since {
                    count: 0,
                    inverse: 0,
                },
            ),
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
    let code = code_of(&result);
    if code != RESET {
        registers.restore_gates(gates);
    }
    code
}

#[inline(always)]
const fn code_of(result: &Result<(), Trouble>) -> u32 {
    match *result {
        Ok(()) => DONE,
        Err(Trouble::Refused(refusal)) => refusal as u32,
        Err(Trouble::Bus | Trouble::Lost | Trouble::Stuck | Trouble::Unusable) => RESET,
    }
}

/// Takes the chip from the controller, does `work`, and gives the chip back or resets the
/// cores.
#[inline(always)]
fn with_chip<R: Registers, const COUNTS: bool>(
    registers: &mut R,
    facts: &Facts,
    (step, since): (&mut u32, &mut Since),
    work: impl FnOnce(&mut Chip<'_, R, COUNTS>) -> Result<(), Trouble>,
) -> Result<(), Trouble> {
    let start = registers.read(Register::TIMER4_COUNT);
    let saved = take::<_, COUNTS>(registers, facts).map_err(Trouble::Refused)?;
    let mut chip = Chip {
        registers,
        start,
        has_begun: false,
        step,
        since,
    };
    let result = match work(&mut chip) {
        Err(Trouble::Bus) if !chip.has_begun => {
            chip.deselect::<{ step::ANSWER.wrapping_add(step::ON_ITS_WAY) }, { step::COMMAND }>();
            Err(Trouble::Refused(Refusal::Bus))
        }
        result => result,
    };
    let result = match result {
        Ok(()) | Err(Trouble::Refused(_)) if COUNTS && !chip.is_step::<{ step::COMMAND }>() => {
            Err(Trouble::Lost)
        }
        result => result,
    };
    if let Err(trouble @ (Trouble::Bus | Trouble::Lost | Trouble::Stuck)) = result {
        chip.give_up(trouble);
        return Err(trouble);
    }
    let saved = if COUNTS {
        saved.reload(chip.registers)
    } else {
        saved
    };
    if give_back::<_, COUNTS>(chip.registers, facts, &saved, chip.step) {
        result
    } else {
        if COUNTS {
            chip.give_up(Trouble::Unusable);
        } else {
            reset(chip.registers);
        }
        Err(Trouble::Unusable)
    }
}

/// Reads the register at an address, which stays in no register of the processor with `COUNTS`.
#[inline(always)]
fn read_at<R: Registers, const COUNTS: bool, const ADDRESS: u32>(registers: &mut R) -> u32 {
    if COUNTS {
        registers.read_at::<ADDRESS>()
    } else {
        registers.read(const { Register::at(ADDRESS) })
    }
}

/// Writes the register at an address, which stays in no register of the processor with `COUNTS`.
#[inline(always)]
fn write_at<R: Registers, const COUNTS: bool, const ADDRESS: u32>(registers: &mut R, word: u32) {
    if COUNTS {
        registers.write_at::<ADDRESS>(word);
    } else {
        registers.write(const { Register::at(ADDRESS) }, word);
    }
}

#[inline(always)]
fn take<R: Registers, const COUNTS: bool>(
    registers: &mut R,
    facts: &Facts,
) -> Result<Saved, Refusal> {
    let mut wait = Wait::new(registers, SHORT_LOOKS);
    while registers.read(Register::CACHE) & CACHE_IDLE == 0 {
        if wait.is_over::<SHORT_WAIT>(registers) {
            return Err(Refusal::Busy);
        }
    }
    let mut wait = Wait::new(registers, SHORT_LOOKS);
    while read_at::<_, COUNTS, FLASH_CONTROL>(registers) & CONTROLLER_BUSY != 0 {
        if wait.is_over::<SHORT_WAIT>(registers) {
            return Err(Refusal::Busy);
        }
    }
    let control = read_at::<_, COUNTS, FLASH_CONTROL>(registers) & !CONTROLLER_BUSY;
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
        spi_control: read_at::<_, COUNTS, SPI_CONTROL>(registers),
        spi_speed: registers.read(Register::SPI_SPEED),
        output: read_at::<_, COUNTS, OUTPUT>(registers),
        direction: registers.read(Register::PORT_D_DIRECTION),
    };
    write_at::<_, COUNTS, OUTPUT>(registers, saved.output | CHIP_SELECT);
    registers.write(Register::PORT_D_DIRECTION, saved.direction & !CHIP_SELECT);
    registers.sync();
    if COUNTS {
        registers.hide_window();
    } else {
        registers.write(Register::FLASH_CONTROL, 0);
    }
    registers.write(Register::PIN_OWNER, saved.owner & !PINS_OF_CONTROLLER);
    write_at::<_, COUNTS, SPI_CONTROL>(registers, 0);
    registers.write(Register::SPI_SPEED, SPI_SPEED);
    write_at::<_, COUNTS, SPI_CONTROL>(registers, SPI_SETTING);
    registers.sync();
    Ok(saved)
}

/// Turns the window on again, and returns whether the controller has taken the setting.
#[inline(always)]
fn give_back<R: Registers, const COUNTS: bool>(
    registers: &mut R,
    facts: &Facts,
    saved: &Saved,
    step: &u32,
) -> bool {
    write_at::<_, COUNTS, SPI_CONTROL>(registers, 0);
    registers.write(Register::SPI_SPEED, saved.spi_speed);
    registers.write(Register::PIN_OWNER, saved.owner);
    write_at::<_, COUNTS, SPI_CONTROL>(registers, saved.spi_control);
    registers.sync();
    let mut tries = 0;
    loop {
        if COUNTS {
            registers.show_window::<{ step::COMMAND }>(step, saved.control);
        } else {
            registers.write(Register::FLASH_CONTROL, saved.control);
        }
        registers.sync();
        let control = read_at::<_, COUNTS, FLASH_CONTROL>(registers);
        if (control ^ facts.control) & facts.stable_control & !CONTROLLER_BUSY == 0 {
            break;
        }
        tries += 1;
        if tries == 3 {
            return false;
        }
    }
    let output = read_at::<_, COUNTS, OUTPUT>(registers);
    write_at::<_, COUNTS, OUTPUT>(
        registers,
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

/// Ends the present command, waits as long as the chip may need for it, and resets the cores.
/// The time counts from `since`, when no operation of this call had begun, or from the end of the
/// command. Without the timer, only the watchdog resets the cores.
#[inline(always)]
fn stop(registers: &mut impl Registers, since: &mut Since) {
    loop {
        if registers.read_at::<OUTPUT>() & CHIP_SELECT == 0 {
            release::<_, true>(registers);
            note_time(registers, since);
        }
        if registers.reset_after::<ERASE_WAIT>(since) {
            return;
        }
    }
}

#[inline(always)]
fn note_time(registers: &mut impl Registers, since: &mut Since) {
    let now = registers.read(Register::TIMER4_COUNT);
    registers.store(&mut since.count, now);
    registers.store(&mut since.inverse, !now);
}

/// Sets chip select high, which ends a command.
#[inline(always)]
fn release<R: Registers, const COUNTS: bool>(registers: &mut R) {
    let output = read_at::<_, COUNTS, OUTPUT>(registers);
    set_output::<_, COUNTS>(registers, output | CHIP_SELECT);
}

#[inline(always)]
fn set_output<R: Registers, const COUNTS: bool>(registers: &mut R, output: u32) {
    write_at::<_, COUNTS, OUTPUT>(registers, output);
    registers.sync();
    pause::<EDGE_WAIT>(registers, EDGE_LOOKS);
}

#[inline(always)]
fn pause<const TICKS: u32>(registers: &mut impl Registers, looks: u32) {
    let mut wait = Wait::new(registers, looks);
    while !wait.is_over::<TICKS>(registers) {}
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
    fn select<const HERE: u32>(&mut self) -> Result<(), Trouble> {
        let output = read_at::<_, COUNTS, OUTPUT>(self.registers);
        if COUNTS && (output & CHIP_SELECT == 0 || !self.is_step::<HERE>()) {
            return Err(Trouble::Lost);
        }
        set_output::<_, COUNTS>(self.registers, output & !CHIP_SELECT);
        Ok(())
    }

    /// Ends a command at the step `HERE`, which is `NEXT` then. After another step, the word stays
    /// as it is, and the routine stops at the next command.
    #[inline(always)]
    fn deselect<const HERE: u32, const NEXT: u32>(&mut self) {
        release::<_, COUNTS>(self.registers);
        if COUNTS {
            self.registers.end_command::<HERE, NEXT>(self.step);
        }
    }

    #[inline(always)]
    fn is_step<const HERE: u32>(&mut self) -> bool {
        self.registers.is_step::<HERE>(self.step)
    }

    /// Exchanges a byte. Before anything has begun, all waits together are limited too.
    #[inline(always)]
    fn exchange<const HERE: u32, const NEXT: u32, const VALUE: u8>(
        &mut self,
        receives: bool,
    ) -> Result<u8, Trouble> {
        self.prepare(receives);
        if !COUNTS {
            self.registers.write(Register::SPI_DATA, VALUE.into());
        } else if !self.registers.send::<HERE, NEXT, VALUE>(self.step) {
            return Err(Trouble::Lost);
        }
        self.finish_byte(receives)
    }

    /// Sends a byte of a page.
    #[inline(always)]
    fn send_content(&mut self, byte: u8) -> Result<(), Trouble> {
        self.prepare(false);
        if !self
            .registers
            .send_any::<{ step::CONTENTS }>(self.step, byte.into())
        {
            return Err(Trouble::Lost);
        }
        self.finish_byte(false).map(|_| ())
    }

    /// Sets SPI0 up for one byte. With `COUNTS`, it also forgets the end of an earlier byte.
    #[inline(always)]
    fn prepare(&mut self, receives: bool) {
        let control = read_at::<_, COUNTS, SPI_CONTROL>(self.registers);
        let direction = if receives { SPI_RECEIVES } else { 0 };
        let clear = if COUNTS { SPI_CLEAR } else { 0 };
        write_at::<_, COUNTS, SPI_CONTROL>(
            self.registers,
            (control & !SPI_RECEIVES) | SPI_ENABLE | direction | clear,
        );
    }

    /// Waits for the end of a byte, and returns the answer to it.
    #[inline(always)]
    fn finish_byte(&mut self, receives: bool) -> Result<u8, Trouble> {
        self.registers.sync();
        let mut wait = Wait::new(self.registers, SHORT_LOOKS);
        while read_at::<_, COUNTS, SPI_CONTROL>(self.registers) & SPI_FINISHED == 0 {
            if wait.is_over::<SHORT_WAIT>(self.registers) {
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
            read_at::<_, COUNTS, SPI_DATA>(self.registers).to_le_bytes()
        } else {
            [0; 4]
        };
        if COUNTS {
            self.registers.finish_step(self.step);
        }
        let control = read_at::<_, COUNTS, SPI_CONTROL>(self.registers);
        write_at::<_, COUNTS, SPI_CONTROL>(self.registers, (control | SPI_CLEAR) & !SPI_ENABLE);
        Ok(answer)
    }

    #[inline(always)]
    fn send_command<const CODE: u8>(&mut self) -> Result<(), Trouble> {
        self.exchange::<{ step::COMMAND }, { step::ANSWER }, CODE>(false)
            .map(|_| ())
    }

    #[inline(always)]
    fn receive(&mut self) -> Result<u8, Trouble> {
        self.exchange::<{ step::ANSWER }, { step::ANSWER }, 0xff>(true)
    }

    /// Sends a command of one byte between `HERE` and the same step again, with `END` behind the
    /// byte.
    #[inline(always)]
    fn command<const HERE: u32, const END: u32, const CODE: u8>(&mut self) -> Result<(), Trouble> {
        self.select::<HERE>()?;
        self.exchange::<HERE, END, CODE>(false)?;
        self.deselect::<END, HERE>();
        Ok(())
    }

    /// Sends the three bytes of an address between `FIRST` and `LAST` for a read.
    ///
    /// The compiler may keep the address on the stack while the bus works, where a fault can
    /// change it. Each byte is therefore taken from an address that was checked after its last
    /// load, and the inverse shows a change to another address in the limits. Otherwise the
    /// command ends before the chip has a whole address, so the chip ignores it.
    #[inline(always)]
    fn send_read_address<const FIRST: u32, const LAST: u32>(
        &mut self,
        address: u32,
        inverse: u32,
    ) -> Result<(), Trouble> {
        self.send_read_part::<FIRST, LAST, 16>(address, inverse)?;
        self.send_read_part::<FIRST, LAST, 8>(address, inverse)?;
        self.send_read_part::<FIRST, LAST, 0>(address, inverse)
    }

    #[inline(always)]
    fn send_read_part<const FIRST: u32, const LAST: u32, const SHIFT: u32>(
        &mut self,
        address: u32,
        inverse: u32,
    ) -> Result<(), Trouble> {
        self.prepare(false);
        let (address, inverse) = self.registers.hold(address, inverse);
        let byte = address >> SHIFT & 0xff;
        if address != !inverse || address < FIRST || address > LAST {
            release::<_, COUNTS>(self.registers);
            return Err(Trouble::Refused(Refusal::Address));
        }
        self.registers.send_held(byte);
        self.finish_byte(false).map(|_| ())
    }

    /// Sends one byte of the address of an erase or a program, which lies in [`WRITABLE`] up to
    /// `LAST` and is a multiple of `STEP`. The step has to be `HERE` and is `NEXT` then.
    ///
    /// The checks are those of a read, and two more. The byte itself is compared with a second
    /// copy of the address, so that one wrong step of its calculation is seen. The bytes before
    /// it have to be those of the same address, because a mixture of two addresses between the
    /// limits can lie outside them. The step holds the last one.
    #[inline(always)]
    fn send_write_part<
        const LAST: u32,
        const STEP: u32,
        const SHIFT: u32,
        const HERE: u32,
        const NEXT: u32,
    >(
        &mut self,
        address: u32,
        inverse: u32,
    ) -> Result<(), Trouble> {
        self.prepare(false);
        let taken = self.registers.take_step(self.step);
        let (address, inverse) = self.registers.hold(address, inverse);
        let byte = address >> SHIFT & 0xff;
        let [address, inverse, byte, taken] =
            self.registers.hold_all([address, inverse, byte, taken]);
        let is_wrong = address != !inverse
            || self.is_outside::<{ WRITABLE.start }, LAST>(address)
            || !address.is_multiple_of(STEP)
            || byte != !inverse >> SHIFT & 0xff;
        // The byte that the chip has got last. In front of the first one, this is the part of the
        // address that has to be zero.
        let before = address >> SHIFT >> 8 & 0xff;
        let is_sent = !is_wrong
            && self
                .registers
                .send_held_counted::<HERE, NEXT>(self.step, taken, before, byte);
        if !is_sent {
            // The chip ignores the command if it has less than a whole address, which the step
            // says.
            self.registers.forget_byte::<HERE>(self.step);
            self.deselect::<HERE, { step::COMMAND }>();
            return Err(if self.is_step::<{ step::COMMAND }>() {
                Trouble::Refused(Refusal::Address)
            } else {
                Trouble::Lost
            });
        }
        self.finish_byte(false).map(|_| ())
    }

    /// Returns whether an address lies outside a range. Both ends of the range lie between two
    /// sectors, so the number of the sector says the same as the address, and the comparison
    /// needs fewer registers.
    #[inline(always)]
    fn is_outside<const FIRST: u32, const LAST: u32>(&mut self, address: u32) -> bool {
        let sector = self.registers.sector(address);
        sector.wrapping_sub(FIRST / SECTOR_STEP) > (LAST - FIRST) / SECTOR_STEP
    }

    /// Sends the address of an erase or a program. After a refusal, the chip takes no write, and
    /// it has to say that it has begun none.
    #[inline(always)]
    fn send_write_address<
        const LAST: u32,
        const STEP: u32,
        const FIRST_BYTE: u32,
        const SECOND_BYTE: u32,
        const THIRD_BYTE: u32,
        const NEXT: u32,
    >(
        &mut self,
        address: u32,
        inverse: u32,
    ) -> Result<(), Trouble> {
        let result = self
            .send_write_part::<LAST, STEP, 16, FIRST_BYTE, SECOND_BYTE>(address, inverse)
            .and_then(
                #[inline(always)]
                |()| {
                    self.send_write_part::<LAST, STEP, 8, SECOND_BYTE, THIRD_BYTE>(address, inverse)
                },
            )
            .and_then(
                #[inline(always)]
                |()| self.send_write_part::<LAST, STEP, 0, THIRD_BYTE, NEXT>(address, inverse),
            );
        if let Err(Trouble::Refused(_)) = result {
            self.command::<{ step::COMMAND }, { step::ANSWER }, FORBID_WRITE>()?;
            if self.read_status::<READ_FIRST_STATUS>()? & CHIP_BUSY != 0 {
                return Err(Trouble::Lost);
            }
        }
        result
    }

    #[inline(always)]
    fn read_status<const CODE: u8>(&mut self) -> Result<u8, Trouble> {
        self.select::<{ step::COMMAND }>()?;
        self.send_command::<CODE>()?;
        let status = self.receive()?;
        self.deselect::<{ step::ANSWER }, { step::COMMAND }>();
        Ok(status)
    }

    #[inline(always)]
    fn read_identifier(&mut self) -> Result<[u8; 3], Trouble> {
        let mut identifier = [0; 3];
        self.select::<{ step::COMMAND }>()?;
        self.send_command::<READ_IDENTIFIER>()?;
        for byte in &mut identifier {
            *byte = self.receive()?;
        }
        self.deselect::<{ step::ANSWER }, { step::COMMAND }>();
        Ok(identifier)
    }

    #[inline(always)]
    fn read_both(&mut self) -> Result<[u8; 2], Trouble> {
        Ok([
            self.read_status::<READ_FIRST_STATUS>()?,
            self.read_status::<READ_SECOND_STATUS>()?,
        ])
    }

    /// Waits for the end of an operation, and takes the permission to write away.
    #[inline(always)]
    fn await_ready(&mut self, unit: Unit) -> Result<(), Trouble> {
        let looks = match unit {
            Unit::Sector => ERASE_LOOKS,
            Unit::Page => PROGRAM_LOOKS,
        };
        let mut wait = Wait::new(self.registers, looks);
        loop {
            self.select::<{ step::WORKING }>()?;
            self.exchange::<{ step::WORKING }, { step::TOLD }, READ_FIRST_STATUS>(false)?;
            let status = self.exchange::<{ step::TOLD }, { step::TOLD }, 0xff>(true)?;
            self.deselect::<{ step::TOLD }, { step::WORKING }>();
            if status & CHIP_BUSY == 0 {
                break;
            }
            let is_over = match unit {
                Unit::Sector => wait.is_over::<ERASE_WAIT>(self.registers),
                Unit::Page => wait.is_over::<PROGRAM_WAIT>(self.registers),
            };
            if is_over {
                return Err(Trouble::Stuck);
            }
        }
        self.command::<{ step::WORKING }, { step::TOLD }, FORBID_WRITE>()
    }

    /// Reads the identifier behind an operation. The step goes on only with the first two bytes,
    /// so that nothing turns the window on before the chip has told them.
    #[inline(always)]
    fn expect_identifier(&mut self, [first, second, third]: [u8; 3]) -> Result<(), Trouble> {
        const FIRST: u32 = step::IDENTITY[0];
        const SECOND: u32 = step::IDENTITY[1];
        self.select::<{ step::WORKING }>()?;
        self.exchange::<{ step::WORKING }, { step::TOLD }, READ_IDENTIFIER>(false)?;
        let found = self.exchange::<{ step::TOLD }, FIRST, 0xff>(true)?;
        self.compare_answer(found, first);
        let found = self.exchange::<FIRST, SECOND, 0xff>(true)?;
        self.compare_answer(found, second);
        let found = self.exchange::<SECOND, SECOND, 0xff>(true)?;
        self.compare_answer(found, third);
        self.deselect::<SECOND, { step::COMMAND }>();
        Ok(())
    }

    /// Adds the difference between an answer and the right one to the step.
    #[inline(always)]
    fn compare_answer(&mut self, found: u8, right: u8) {
        let distance = u32::from(found).wrapping_sub(right.into());
        self.registers.move_step(self.step, distance);
    }

    /// Ends whatever the chip does, and gives it time to recover.
    #[inline(always)]
    fn reset_chip(&mut self) -> Result<(), Trouble> {
        self.command::<{ step::WORKING }, { step::TOLD }, ENABLE_RESET>()?;
        self.command::<{ step::WORKING }, { step::TOLD }, RESET_CHIP>()?;
        pause::<RESET_WAIT>(self.registers, RESET_LOOKS);
        Ok(())
    }

    /// Resets the cores with the window still off, because the chip may be at work.
    #[inline(always)]
    fn give_up(&mut self, trouble: Trouble) {
        if COUNTS {
            if matches!(trouble, Trouble::Stuck) {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "the cores are reset whether the chip takes the commands or not"
                )]
                let _ = self.reset_chip();
            }
            stop(self.registers, self.since);
        } else {
            release::<_, false>(self.registers);
            pause::<ERASE_WAIT>(self.registers, LAST_LOOKS);
            reset(self.registers);
        }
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
        self.select::<{ step::COMMAND }>()?;
        self.send_command::<READ>()?;
        self.send_read_address::<FIRST, LAST>(address, black_box(!address))?;
        for byte in page {
            *byte = self.receive()?;
        }
        self.deselect::<{ step::ANSWER }, { step::COMMAND }>();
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

    /// Changes the step to `READY`, but only if the job asks for the `request` and the address, and
    /// if the window is still off. Any other step sends nothing.
    #[inline(always)]
    fn get_ready<const READY: u32>(
        &mut self,
        job: &Job<'_>,
        (request, unit): (Request, Unit),
        address: u32,
    ) {
        let asked = self.registers.load(&job.request);
        let place = self.registers.load(&job.place);
        let number = self.registers.load(&job.number);
        let expected = store_range::address_within(&WRITABLE, place, unit, number).unwrap_or(0);
        let distance = READY
            .wrapping_sub(step::COMMAND)
            .wrapping_add(asked.wrapping_sub(request as u32))
            .wrapping_add(expected.wrapping_sub(address))
            .wrapping_add(self.registers.read_at::<FLASH_CONTROL>() & CONTROLLER_ON);
        self.registers.move_step(self.step, distance);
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
        self.command::<{ step::COMMAND }, { step::ANSWER }, PERMIT_WRITE>()?;
        if self.read_status::<READ_FIRST_STATUS>()? != usual | MAY_WRITE {
            self.command::<{ step::COMMAND }, { step::ANSWER }, FORBID_WRITE>()?;
            return Err(Trouble::Refused(Refusal::Status));
        }
        self.has_begun = true;
        self.select::<{ step::COMMAND }>()?;
        match unit {
            Unit::Sector => {
                self.get_ready::<{ step::ERASE_READY }>(job, (Request::Erase, unit), address);
                self.exchange::<{ step::ERASE_READY }, { step::ERASE[0] }, ERASE_SECTOR>(false)?;
                self.send_write_address::<LAST_SECTOR, SECTOR_STEP, { step::ERASE[0] }, { step::ERASE[1] }, { step::ERASE[2] }, { step::TOLD }>(
                    address, inverse,
                )?;
                self.deselect::<{ step::TOLD }, { step::WORKING }>();
            }
            Unit::Page => {
                self.get_ready::<{ step::PROGRAM_READY }>(job, (Request::Program, unit), address);
                self.exchange::<{ step::PROGRAM_READY }, { step::PROGRAM[0] }, PROGRAM_PAGE>(
                    false,
                )?;
                self.send_write_address::<LAST_PAGE, PAGE_STEP, { step::PROGRAM[0] }, { step::PROGRAM[1] }, { step::PROGRAM[2] }, { step::CONTENTS }>(
                    address, inverse,
                )?;
                // A jump into the loop with a wrong index ends it.
                let mut index = 0;
                while let Some(byte) = job.page.get(black_box(index)) {
                    self.send_content(*byte)?;
                    index += 1;
                }
                self.deselect::<{ step::CONTENTS }, { step::WORKING }>();
            }
        }
        self.await_ready(unit)?;
        self.expect_identifier(job.facts.identifier)?;
        self.discard(address, unit.bytes());
        Ok(())
    }
}
