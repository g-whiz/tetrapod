//! The parts of the board that the flash driver uses and that the emulator models too simply.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::ops::Range;

use crate::{
    board::APPLICATION_START,
    bus::FLASH_CONTROL,
    clock::RAM,
    cpu1::{CPU1_CONTROL, EXCEPTION_VECTOR},
    emulator_package::record,
    machine::{ENTRY_OFFSET, FLASH_WINDOW},
    package::{AREA_ATTRIBUTE, AREA_NAME, RECORD_BYTES},
    unit::TIMER4_COUNT,
};
use fm1_core::{Bus as _, Cpu};
use fm1_soc::Soc;
use vave_hal::{
    Facts,
    simulated::{
        CHIP_BYTES, Command, Extent, FlashPort, Variant, fill_with_an_old_update, fill_with_noise,
        find_misuse,
    },
    store_range::{STORE, TEST_SECTOR, window_address},
};

pub(crate) const FLASH_BASE: u32 = 0x4_020c;
pub(crate) const CACHE: u32 = 0x01ee_e008;
pub(crate) const DESCRAMBLING: u32 = 0x4_0300;
const PLAIN_LAST: u32 = 0x4_0308;
const PLAIN_FIRST: u32 = 0x4_030c;
pub(crate) const SPI: Range<u32> = 0x1_1c00..0x1_1c0c;
pub(crate) const PORT_D_OUTPUT: u32 = 0x5_00c0;

const CACHE_IDLE: u32 = 1 << 14;
/// The bit of the control word of SPI0 that shows the end of a byte.
pub(crate) const BYTE_IS_SENT: u32 = 1 << 15;
/// How long SPI0 takes for a byte at 13.3 MHz, 0.6 us.
pub(crate) const BYTE_CYCLES: u64 = CYCLES_PER_MS * 6 / 10_000;

const WINDOW: Range<u32> = FLASH_WINDOW..FLASH_WINDOW + 0x0100_0000;
const SHOWN: Range<u32> = window_address(STORE.start)..window_address(STORE.end);
/// The part of the window in front of the store, with the application and the data of the unit.
const APPLICATION: Range<u32> = FLASH_WINDOW..SHOWN.start;
const LINE: u32 = 32;
pub(crate) const CYCLES_PER_MS: u64 = 240_000;
/// How many cycles pass at each read of the timer while the image waits for nothing, 40 us.
const HOPELESS_CYCLES: u64 = 9_600;
/// Returns what the image reads in place of the control register of SPI0.
pub(crate) type SpiFault = fn(u32) -> u32;
/// After so many looks at the timer without a write, a routine waits for a reset. Each wait for the
/// chip ends sooner.
const LOOKS_OF_A_LONG_WAIT: u32 = 1_000;
/// Longer than the work between two looks at the chip, 5 ms at 240 MHz.
const PAUSE_CYCLES: u64 = 1_200_000;
/// The key of no unit.
pub(crate) const KEY: u8 = 0x5a;

/// Makes the cache forget the line whose address is in the register of the lowest bits.
const FLUSHINV: u16 = 0x0230;

/// A chip that erases in 200 us and programs in 50 us, which is short, so that the check does
/// not take long. The driver reads the end from the status. After its reset, the chip needs the
/// time that its datasheet gives at most.
pub(crate) const VARIANT: Variant = Variant {
    recovery_time: RECOVERY_CYCLES,
    ..Variant::new(CYCLES_PER_MS / 5, CYCLES_PER_MS / 20)
};
pub(crate) const RECOVERY_CYCLES: u64 = 12 * CYCLES_PER_MS;

pub(crate) type Checked<T = ()> = Result<T, String>;

/// The name of a scenario and its steps with an image.
pub(crate) type Scenario = (&'static str, fn(&[u8]) -> Checked);

pub(crate) fn ensure(is_right: bool, reason: impl FnOnce() -> String) -> Checked {
    if is_right { Ok(()) } else { Err(reason()) }
}

/// A word of the board that reads wrong for a while.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WrongControl {
    /// The bits that read wrong.
    pub(crate) bits: u32,
    /// How many reads after each start of the controller are wrong.
    pub(crate) reads: u32,
}

/// The only commands of a build that reads: the bytes at an address, both status registers, and
/// the identifier.
pub(crate) const READING_COMMANDS: [u8; 4] = [READ, 0x05, 0x35, 0x9f];
/// The only further commands of a build while it may write: the permission and its end, the
/// erase of a sector, the program of a page, and the two that reset the chip.
pub(crate) const WRITING_COMMANDS: [u8; 6] = [0x02, 0x04, 0x06, 0x20, 0x66, 0x99];

const READ: u8 = 0x03;
/// The bytes of the command itself and of its address.
const COMMAND_BYTES: usize = 4;
/// What other firmware may have left in the store: nothing in order, or an update.
pub(crate) const OLD_DATA: [fn(&mut [u8]); 2] = [fill_with_noise, fill_with_an_old_update];
/// The end of the application area.
pub(crate) const APPLICATION_AREA_END: u32 = include!("../../../scripts/application-area-end.txt");

/// Returns whether a read with so many bytes stays in the application area or in the store.
fn is_readable(address: u32, bytes: usize) -> bool {
    let start = index(address);
    let end = start + bytes.saturating_sub(COMMAND_BYTES);
    [
        APPLICATION_START..index(APPLICATION_AREA_END),
        store_places(),
    ]
    .into_iter()
    .any(|part| part.contains(&start) && end <= part.end)
}

/// What an image may do with the flash chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    /// It writes whenever it wants to.
    Saves,
    /// It reads at its start, after it has set the entry of exceptions, and leaves the chip
    /// alone from the first pause of [`PAUSE_CYCLES`] on.
    ReadsAtStart,
    /// The same, and it writes [`TEST_SECTOR`] once a scenario expects that.
    WritesSector,
    /// It reads at its start, and it writes the store once a scenario expects that.
    SavesProjects,
}

/// The chip and its memory right after an erase or a program has begun.
pub(crate) struct Beginning {
    port: FlashPort,
    memory: Vec<u8>,
    now: u64,
}

impl Beginning {
    /// Returns what the chip holds if the power fails then, after this part of the operation.
    pub(crate) fn cut_power(&self, extent: Extent) -> Vec<u8> {
        let mut memory = self.memory.clone();
        self.port.clone().cut_power(self.now, &mut memory, extent);
        memory
    }
}

/// The flash chip with its bus, the controller of the window, and what the window shows of the
/// store.
///
/// The window shows the bytes of the chip through a cache, which holds each line until the
/// image discards it, and with a key, unless the image has made the line a plain one.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a fault or a state of its own, and they are independent"
)]
pub(crate) struct StoreBoard {
    pub(crate) facts: Facts,
    use_of_chip: Use,
    /// Whether the image can use the chip now, so that every instruction has to be looked at.
    /// An image that looks at its start sets the entry of exceptions first, and once more later,
    /// when it does not look any more.
    is_watching: bool,
    /// Whether the image may write now. A reset ends this.
    may_write: bool,
    /// Whether it was ever allowed to.
    has_saved: bool,
    /// When the image has last set the entry of exceptions, written a register of the driver, or
    /// looked at the second processor from flash, as the driver does before each routine in RAM.
    last_use: u64,
    /// The time of the last instruction that was looked at or pass of the emulator.
    now: u64,
    /// What the chip held at first.
    first: Vec<u8>,
    pub(crate) port: FlashPort,
    pub(crate) memory: Vec<u8>,
    pub(crate) log: Vec<Command>,
    /// Registers that read as these words, whatever the image writes.
    pub(crate) fixed: BTreeMap<u32, u32>,
    pub(crate) wrong_control: Option<WrongControl>,
    pub(crate) spi_fault: Option<SpiFault>,
    pub(crate) ignores_plain_range: bool,
    /// How often the count of the crystal reads the same after the image has set the entry of
    /// exceptions. It does so just before it starts the driver.
    pub(crate) stopped_timer_reads: u32,
    /// The chip and its memory right after this erase or program has begun, counted from 1.
    pub(crate) cut_in: Option<u32>,
    pub(crate) cut: Option<(FlashPort, Vec<u8>, u64)>,
    /// Whether the board notes the chip at the beginning of each operation.
    pub(crate) keeps_beginnings: bool,
    pub(crate) beginnings: Vec<Beginning>,
    /// The addresses in RAM from which code of the image has run.
    pub(crate) ram_code: Range<u32>,
    pub(crate) has_bus_fault: bool,
    /// How many looks at the second processor find it held, before one finds it running.
    pub(crate) held_looks: Option<u32>,
    /// How many looks at the timer came since the last write to a register.
    looks_at_timer: u32,
    shown: Vec<u8>,
    control: u32,
    wrong_reads: u32,
    /// When SPI0 has sent the last byte.
    byte_ends: u64,
    /// The mode and the speed of the bus when the image turned the window off.
    bus_settings: [u32; 2],
    descrambling: u8,
    plain: Range<u32>,
    /// The lines of the application that the cache holds without the descrambling.
    plain_lines: BTreeSet<u32>,
    /// The cycle in which each erase and program has begun.
    pub(crate) begun_at: Vec<u64>,
    /// Whether the emulator may skip up to 20 us of a waiting loop at a time, which it must not
    /// do while the window is off.
    skips_waits: bool,
    is_in_ram: bool,
    exception_entry: u32,
    exception_is_set: bool,
    misuse: Option<String>,
}

pub(crate) fn index(address: u32) -> usize {
    usize::try_from(address).unwrap_or(usize::MAX)
}

pub(crate) fn store_places() -> Range<usize> {
    index(STORE.start)..index(STORE.end)
}

/// Returns the places of the sector that a silent build may write.
pub(crate) fn test_places() -> Range<usize> {
    index(TEST_SECTOR.start)..index(TEST_SECTOR.end)
}

fn pattern(address: usize) -> u8 {
    let [low, middle, high, ..] = address.to_le_bytes();
    low ^ middle.rotate_left(3) ^ high.wrapping_mul(0x35)
}

/// Returns a chip with the application and an empty store. All else holds a pattern.
pub(crate) fn chip(image: &[u8], size: u32) -> Vec<u8> {
    let mut memory: Vec<u8> = (0..CHIP_BYTES).map(pattern).collect();
    let mut header = [0xff; ENTRY_OFFSET as usize];
    let entry = index(FLASH_WINDOW + u32::from(ENTRY_OFFSET));
    header[..RECORD_BYTES].copy_from_slice(&record(AREA_NAME, entry, index(size), AREA_ATTRIBUTE));
    let application = &mut memory[APPLICATION_START..];
    application[..header.len()].copy_from_slice(&header);
    application[header.len()..][..image.len()].copy_from_slice(image);
    let used = header.len() + image.len();
    for byte in &mut application[..used] {
        *byte ^= KEY;
    }
    memory[store_places()].fill(0xff);
    memory
}

pub(crate) fn size_of_image(image: &[u8]) -> u32 {
    u32::try_from(image.len()).unwrap_or(u32::MAX) + u32::from(ENTRY_OFFSET)
}

impl StoreBoard {
    pub(crate) fn new(facts: Facts, use_of_chip: Use, port: FlashPort, memory: Vec<u8>) -> Self {
        assert_eq!(memory.len(), CHIP_BYTES);
        let mut board = Self {
            facts,
            use_of_chip,
            is_watching: use_of_chip == Use::Saves,
            may_write: use_of_chip == Use::Saves,
            has_saved: false,
            last_use: 0,
            now: 0,
            first: memory.clone(),
            port,
            memory,
            log: Vec::new(),
            fixed: BTreeMap::from([(FLASH_BASE, 0x4000), (CACHE, CACHE_IDLE)]),
            wrong_control: None,
            spi_fault: None,
            ignores_plain_range: false,
            stopped_timer_reads: 0,
            cut_in: None,
            cut: None,
            keeps_beginnings: false,
            beginnings: Vec::new(),
            ram_code: 0..0,
            has_bus_fault: false,
            held_looks: None,
            looks_at_timer: 0,
            shown: vec![0; index(STORE.end - STORE.start)],
            control: facts.control,
            wrong_reads: 0,
            byte_ends: 0,
            bus_settings: [0; 2],
            descrambling: 1,
            plain: 0..0,
            plain_lines: BTreeSet::new(),
            begun_at: Vec::new(),
            skips_waits: true,
            is_in_ram: false,
            exception_entry: 0,
            exception_is_set: false,
            misuse: None,
        };
        board.discard_all();
        board
    }

    fn discard_all(&mut self) {
        SHOWN
            .step_by(index(LINE))
            .for_each(|line| self.discard(line));
    }

    /// Resets the parts of the processor. The chip keeps its power and goes on.
    pub(crate) fn reset(&mut self, soc: &mut Soc) {
        self.port.reset_processor();
        self.control = self.facts.control;
        self.descrambling = 1;
        self.plain = 0..0;
        self.plain_lines.clear();
        self.may_write = self.use_of_chip == Use::Saves;
        self.is_watching = self.may_write;
        self.exception_is_set = false;
        self.discard_all();
        Self::set_pins(soc);
    }

    /// Returns whether the emulator has to show each instruction, and must compile none.
    pub(crate) const fn is_watching(&self) -> bool {
        self.is_watching
    }

    /// Returns whether the chip holds something else than at first, apart from the places that
    /// the image may write.
    pub(crate) fn has_changed(&self) -> bool {
        let written = match self.use_of_chip {
            Use::WritesSector => test_places(),
            Use::SavesProjects if self.has_saved => store_places(),
            Use::Saves | Use::ReadsAtStart | Use::SavesProjects => 0..0,
        };
        self.memory[..written.start] != self.first[..written.start]
            || self.memory[written.end..] != self.first[written.end..]
    }

    /// Takes the power away after a part of the operation that was cut, or else of the present one,
    /// and returns the chip as the next start finds it.
    pub(crate) fn lose_power(
        &mut self,
        now: u64,
        variant: Variant,
        extent: Extent,
    ) -> (FlashPort, Vec<u8>) {
        let (mut port, mut memory, now) = match self.cut.take() {
            Some(cut) => cut,
            None => (self.port.clone(), self.memory.clone(), now),
        };
        port.set_variant(variant);
        port.cut_power(now, &mut memory, extent);
        (port, memory)
    }

    /// Lets an image write its sector or the store until the next reset.
    pub(crate) fn allow_writes(&mut self) {
        assert!(matches!(
            self.use_of_chip,
            Use::WritesSector | Use::SavesProjects
        ));
        self.may_write = true;
        self.has_saved = true;
        self.is_watching = self.use_of_chip == Use::WritesSector;
    }

    /// Returns the sector that an image may write by itself.
    pub(crate) fn test_sector(&self) -> &[u8] {
        &self.memory[test_places()]
    }

    /// Lets the time pass evenly also while the image waits.
    pub(crate) const fn keep_time(&mut self) {
        self.skips_waits = false;
    }

    /// Changes the control word that the bootloader leaves.
    pub(crate) const fn set_control(&mut self, control: u32) {
        self.control = control;
        self.facts.control = control;
    }

    /// Changes a byte of the chip by itself, and not as a write of the image.
    pub(crate) fn change_byte(&mut self, address: u32, byte: u8) {
        self.memory[index(address)] = byte;
        self.first[index(address)] = byte;
    }

    /// Returns whether the image has turned the window off.
    pub(crate) const fn is_window_off(&self) -> bool {
        self.control == 0
    }

    /// Lets an image that saves projects find an unknown chip. Its demo song then stays, which
    /// it replaces with an empty project otherwise.
    pub(crate) fn keep_song(&mut self) {
        if self.use_of_chip == Use::SavesProjects {
            self.port.set_variant(Variant {
                identifier: [0; 3],
                ..VARIANT
            });
        }
    }

    /// Returns whether the driver works while the second processor waits in RAM.
    pub(crate) fn lets_second_processor_wait(&self) -> bool {
        self.use_of_chip == Use::SavesProjects && self.is_window_off()
    }

    /// Prepares the pins of the chip as the bootloader leaves them.
    pub(crate) fn set_up(&mut self, soc: &mut Soc) {
        self.skips_waits = soc.periph.skip_idle;
        Self::set_pins(soc);
    }

    fn set_pins(soc: &mut Soc) {
        soc.write32(PORT_D_OUTPUT, 0b1101);
        soc.write32(PORT_D_OUTPUT + 8, 0);
    }

    /// Lets the time pass faster at a read of the timer when the image can only wait for the end
    /// of its limit.
    pub(crate) fn pass_time(&mut self, soc: &mut Soc, address: u32) {
        if address != TIMER4_COUNT || self.control != 0 && self.wrong_control.is_none() {
            return;
        }
        self.looks_at_timer += 1;
        let is_hopeless = self.looks_at_timer > LOOKS_OF_A_LONG_WAIT
            || self.port.has_failed()
            || self.port.is_busy(u64::MAX)
            || self
                .port
                .stuck_answer()
                .is_some_and(|answer| answer & 1 != 0);
        if is_hopeless {
            soc.add_ticks(HOPELESS_CYCLES);
        }
    }

    /// Notes a reset of the cores, after which the start reads the chip.
    pub(crate) fn note_core_reset(&mut self, now: u64) {
        if self.port.is_recovering(now) {
            self.report("the cores are reset while the chip still recovers".to_owned());
        }
    }

    /// Returns whether the window works again as before the first use of the driver.
    pub(crate) const fn has_window(&self) -> bool {
        (self.control ^ self.facts.control) & self.facts.stable_control == 0
    }

    pub(crate) fn misuse(&self) -> Option<String> {
        self.misuse.clone()
    }

    fn report(&mut self, misuse: String) {
        self.misuse.get_or_insert(misuse);
    }

    /// Fetches a line of the store again.
    fn discard(&mut self, address: u32) {
        let line = address & !(LINE - 1);
        let is_plain =
            self.descrambling & 2 != 0 && self.plain.contains(&line) && !self.ignores_plain_range;
        if APPLICATION.contains(&line) {
            if is_plain {
                self.plain_lines.insert(line);
            } else {
                self.plain_lines.remove(&line);
            }
            return;
        }
        if !SHOWN.contains(&line) {
            self.report(format!("the image discards the line {line:#010x}"));
            return;
        }
        let key = if is_plain { 0 } else { KEY };
        let place = index(line - SHOWN.start);
        let flash = index(STORE.start) + place;
        for offset in 0..index(LINE) {
            self.shown[place + offset] = self.memory[flash + offset] ^ key;
        }
    }

    /// Checks the next instruction, and carries it out if it discards a line.
    pub(crate) fn check_instruction(&mut self, soc: &mut Soc, cpu: &Cpu) {
        self.now = soc.periph.cycles;
        if !self.is_watching {
            return;
        }
        if (!self.may_write || self.use_of_chip == Use::SavesProjects)
            && self.exception_is_set
            && self.control != 0
            && soc.periph.cycles - self.last_use > PAUSE_CYCLES
        {
            self.is_watching = false;
            return;
        }
        self.is_in_ram = RAM.contains(&cpu.pc);
        if self.is_in_ram && cpu.pc != self.exception_entry {
            let end = cpu.pc + 2;
            self.ram_code = if self.ram_code.is_empty() {
                cpu.pc..end
            } else {
                self.ram_code.start.min(cpu.pc)..self.ram_code.end.max(end)
            };
        }
        let instruction = soc.read16(cpu.pc);
        if instruction & 0xfff0 == FLUSHINV {
            self.discard(cpu.regs[usize::from(instruction & 0xf)]);
        }
        if self.control != 0 {
            let has_plain_code = self.descrambling & 2 != 0 && self.plain.start < APPLICATION.end;
            if !self.is_in_ram && (has_plain_code || !self.plain_lines.is_empty()) {
                self.report("code in flash runs while a part of it is scrambled".to_owned());
            }
            return;
        }
        if !self.is_in_ram {
            self.report(format!(
                "code at {:#010x} runs while the flash window is off",
                cpu.pc
            ));
        } else if cpu.ie {
            self.report("interrupts are enabled while the flash window is off".to_owned());
        }
    }

    /// Lets the code from `entry` on run without being part of the routines.
    pub(crate) const fn set_exception_entry(&mut self, entry: u32) {
        self.exception_entry = entry;
    }

    /// Reads a word that this board and not the emulator answers.
    pub(crate) fn read(&mut self, address: u32, bytes: u32) -> Option<u32> {
        if WINDOW.contains(&address) && self.control == 0 {
            self.report(format!(
                "the image reads flash at {address:#010x} while the window is off"
            ));
        }
        if SHOWN.contains(&address) {
            let place = index(address - SHOWN.start);
            let shown = self.shown.get(place..place + index(bytes))?;
            let word = shown.iter().rev();
            return Some(word.fold(0, |word, byte| word << 8 | u32::from(*byte)));
        }
        if APPLICATION.contains(&address) && self.plain_lines.contains(&(address & !(LINE - 1))) {
            let place = index(address - window_address(0));
            let stored = self.memory.get(place..place + index(bytes))?;
            let word = stored.iter().rev();
            return Some(word.fold(0, |word, byte| word << 8 | u32::from(*byte)));
        }
        if address == CPU1_CONTROL && self.may_write && self.use_of_chip == Use::SavesProjects {
            self.is_watching = true;
            self.last_use = self.now;
        }
        if address == CPU1_CONTROL
            && let Some(looks) = &mut self.held_looks
        {
            if *looks == 0 {
                return Some(0);
            }
            *looks -= 1;
        }
        if let Some(value) = self.fixed.get(&address) {
            return Some(*value);
        }
        match address {
            FLASH_CONTROL => {
                let wrong = self.wrong_control.filter(|_| self.wrong_reads > 0);
                self.wrong_reads = self.wrong_reads.saturating_sub(1);
                Some(self.control ^ wrong.map_or(0, |wrong| wrong.bits))
            }
            DESCRAMBLING => Some(self.descrambling.into()),
            TIMER4_COUNT if self.exception_is_set && self.stopped_timer_reads > 0 => {
                self.stopped_timer_reads -= 1;
                Some(0)
            }
            _ if SPI.contains(&address) => {
                let word = self.port.read(address - SPI.start);
                let is_sending = address == SPI.start && self.now < self.byte_ends;
                let word = if is_sending {
                    word & !BYTE_IS_SENT
                } else {
                    word
                };
                let fault = self.spi_fault.filter(|_| address == SPI.start);
                Some(fault.map_or(word, |fault| fault(word)))
            }
            _ => None,
        }
    }

    /// Notes that an erase or a program has begun.
    fn note_beginning(&mut self, now: u64) {
        self.begun_at.push(now);
        if self
            .cut_in
            .is_some_and(|number| index(number) == self.begun_at.len())
        {
            self.cut = Some((self.port.clone(), self.memory.clone(), now));
        }
        if self.keeps_beginnings {
            self.beginnings.push(Beginning {
                port: self.port.clone(),
                memory: self.memory.clone(),
                now,
            });
        }
    }

    /// Checks a write to the controller of the window, which turns the window on or off.
    fn set_window(&mut self, value: u32, now: u64) {
        if !self.is_in_ram {
            self.report("code in flash writes the flash controller".to_owned());
        }
        if value != 0 && self.port.is_busy(now) {
            self.report("the flash window comes back while the chip works".to_owned());
        }
        if value != 0 && self.control == 0 {
            self.wrong_reads = self.wrong_control.map_or(0, |wrong| wrong.reads);
        }
        if (value == 0) != (self.control == 0) {
            let settings = [0, 4].map(|offset| self.port.read(offset));
            if value == 0 {
                self.bus_settings = settings;
            } else if settings != self.bus_settings {
                self.report(format!(
                    "the window comes back with the bus settings {settings:x?} and not {:x?}",
                    self.bus_settings
                ));
            }
        }
        self.control = value;
    }

    /// Returns whether an address lies in a register of the driver that takes whole words only.
    pub(crate) fn takes_words_only(address: u32) -> bool {
        matches!(address & !3, FLASH_CONTROL | PLAIN_FIRST | PLAIN_LAST) || SPI.contains(&address)
    }

    /// Puts bytes on the chip as if it had held them from the beginning.
    pub(crate) fn hold(&mut self, start: usize, bytes: &[u8]) {
        for memory in [&mut self.first, &mut self.memory] {
            memory[start..][..bytes.len()].copy_from_slice(bytes);
        }
    }

    /// Takes a write, and returns whether the emulator does not need it.
    pub(crate) fn write(&mut self, soc: &mut Soc, address: u32, value: u32) -> bool {
        let now = soc.periph.cycles;
        self.looks_at_timer = 0;
        if self.fixed.contains_key(&address) {
            if address != EXCEPTION_VECTOR {
                self.report(format!("the image writes the register {address:#07x}"));
            }
            return true;
        }
        let is_driver = matches!(
            address,
            FLASH_CONTROL | DESCRAMBLING | PLAIN_FIRST | PLAIN_LAST
        ) || SPI.contains(&address);
        if is_driver && !self.is_watching {
            self.report(format!(
                "the image writes the register {address:#07x} outside its look at the flash chip"
            ));
            return true;
        }
        if is_driver || address == EXCEPTION_VECTOR {
            self.last_use = now;
        }
        match address {
            FLASH_CONTROL => {
                self.set_window(value, now);
                soc.periph.skip_idle = value != 0 && self.skips_waits;
            }
            EXCEPTION_VECTOR => {
                self.is_watching |= !self.exception_is_set;
                self.exception_is_set = true;
                return false;
            }
            DESCRAMBLING => self.descrambling = value.to_le_bytes()[0],
            PLAIN_FIRST => self.plain.start = value,
            PLAIN_LAST => self.plain.end = value + 1,
            PORT_D_OUTPUT => {
                let is_selected = value & 1 == 0;
                if is_selected && self.control != 0 {
                    self.report("the image selects the chip while the window is on".to_owned());
                }
                let command = self.port.select(is_selected, now, &mut self.memory);
                if let Some(command) = command {
                    let is_allowed = READING_COMMANDS.contains(&command.code)
                        || self.may_write && WRITING_COMMANDS.contains(&command.code);
                    if !is_allowed {
                        self.report(format!(
                            "the image sends the command {:#04x}, which it may not send now",
                            command.code
                        ));
                    }
                    if let Some(address) = command.address
                        && command.code == READ
                        && !self.port.has_address_fault()
                        && !is_readable(address, command.bytes)
                    {
                        self.report(format!(
                            "the image reads outside the application area: {command:x?}"
                        ));
                    }
                    if self.use_of_chip == Use::WritesSector
                        && command.has_effect
                        && !command
                            .address
                            .is_some_and(|address| TEST_SECTOR.contains(&address))
                    {
                        self.report(format!("the image writes outside its sector: {command:x?}"));
                    }
                    self.log.push(command);
                    if command.has_effect {
                        self.note_beginning(now);
                    }
                }
                return false;
            }
            _ if SPI.contains(&address) => {
                if address == SPI.end - 4 {
                    self.byte_ends = now + BYTE_CYCLES;
                }
                self.port
                    .write(address - SPI.start, value, now, &mut self.memory);
            }
            _ => {
                if WINDOW.contains(&address) {
                    self.report(format!("the image writes to the window at {address:#010x}"));
                }
                return false;
            }
        }
        true
    }

    /// Returns the log since the last call.
    ///
    /// # Errors
    ///
    /// Returns a description of a command that the driver must not send.
    pub(crate) fn take_log(&mut self) -> Result<Vec<Command>, String> {
        let log = core::mem::take(&mut self.log);
        match find_misuse(&log, self.has_bus_fault) {
            None => Ok(log),
            Some((index, reason)) => Err(format!("command {index}, {:x?}: {reason}", log[index])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;

    const SPI_CONTROL: u32 = SPI.start;
    const SPI_SPEED: u32 = SPI.start + 4;
    const SPI_DATA: u32 = SPI.start + 8;
    const CLEAR: u32 = 1 << 14;
    const ENABLE: u32 = 1 << 3;
    const MODE: u32 = 0x21;

    /// Sends a command with an address, as a routine in RAM would, and returns the complaint.
    fn complaint(use_of_chip: Use, may_write: bool, code: u8) -> Option<String> {
        complaint_at(use_of_chip, may_write, code, (TEST_SECTOR.start, 0))
    }

    /// The same with an address and so many further bytes.
    fn complaint_at(
        use_of_chip: Use,
        may_write: bool,
        code: u8,
        (address, bytes): (u32, usize),
    ) -> Option<String> {
        let [low, middle, high, _] = address.to_le_bytes();
        let facts = Facts::fm1(0);
        let port = FlashPort::new(VARIANT, facts.status);
        let mut soc = Soc::new(0, Vec::new());
        let mut board = StoreBoard::new(facts, use_of_chip, port, chip(&[0; 64], 64));
        if may_write {
            board.allow_writes();
        }
        board.is_watching = true;
        board.is_in_ram = true;
        board.write(&mut soc, FLASH_CONTROL, 0);
        board.write(&mut soc, SPI_SPEED, 3);
        board.write(&mut soc, PORT_D_OUTPUT, 0b1100);
        let rest = core::iter::repeat_n(0xff, bytes);
        for byte in [code, high, middle, low].into_iter().chain(rest) {
            board.write(&mut soc, SPI_CONTROL, CLEAR | ENABLE | MODE);
            board.write(&mut soc, SPI_DATA, byte.into());
        }
        board.write(&mut soc, PORT_D_OUTPUT, 0b1101);
        assert_eq!(board.log.last().map(|command| command.code), Some(code));
        board.misuse()
    }

    #[test]
    fn only_the_listed_commands_pass() {
        for code in 0..=u8::MAX {
            let reads = [0x03, 0x05, 0x35, 0x9f].contains(&code);
            let writes = reads || [0x02, 0x04, 0x06, 0x20, 0x66, 0x99].contains(&code);
            for (use_of_chip, may_write, passes) in [
                (Use::ReadsAtStart, false, reads),
                (Use::WritesSector, false, reads),
                (Use::WritesSector, true, writes),
                (Use::SavesProjects, false, reads),
                (Use::SavesProjects, true, writes),
            ] {
                let complaint = complaint(use_of_chip, may_write, code);
                let case = format!("{code:#04x} {use_of_chip:?} {may_write}: {complaint:?}");
                assert_eq!(complaint.is_none(), passes, "{case}");
            }
        }
    }

    #[test]
    fn a_read_outside_the_application_area_and_the_store_is_found() {
        for (address, bytes, passes) in [
            (0x0_0000, 256, false),
            (0x0_3fff, 256, false),
            (0x0_4000, 256, true),
            (APPLICATION_AREA_END - 0x100, 256, true),
            (APPLICATION_AREA_END - 0xff, 256, false),
            (APPLICATION_AREA_END, 1, false),
            (STORE.start - 1, 1, false),
            (STORE.start, 256, true),
            (STORE.end - 0x100, 256, true),
            (STORE.end - 0xff, 256, false),
            (STORE.end, 1, false),
        ] {
            for use_of_chip in [Use::ReadsAtStart, Use::WritesSector, Use::SavesProjects] {
                let complaint = complaint_at(use_of_chip, false, READ, (address, bytes));
                let case = format!("{address:#07x} {use_of_chip:?}: {complaint:?}");
                assert_eq!(complaint.is_none(), passes, "{case}");
            }
        }
    }

    #[test]
    fn a_byte_written_to_a_register_of_whole_words_is_found() {
        for (register, is_found) in [
            (FLASH_CONTROL, true),
            (PLAIN_FIRST + 1, true),
            (PLAIN_LAST, true),
            (SPI_CONTROL, true),
            (SPI_SPEED + 3, true),
            (DESCRAMBLING, false),
        ] {
            let memory = chip(&[], size_of_image(&[]));
            let port = FlashPort::new(VARIANT, Facts::fm1(0).status);
            let store = StoreBoard::new(Facts::fm1(0), Use::Saves, port, memory);
            let mut board = Board::power_on_with_store(&[], 240, store);
            board.bus().write8(register, 1);
            let misuse = board.bus().misuse().unwrap_or_default();
            let found = misuse.contains("a part of the register");
            assert_eq!(found, is_found, "{register:#07x}: {misuse:?}");
        }
    }

    #[test]
    fn an_erase_of_the_chip_or_of_a_block_is_named() {
        for code in [0xc7, 0xd8] {
            let complaint = complaint(Use::ReadsAtStart, false, code).unwrap();
            assert!(complaint.contains(&format!("{code:#04x}")), "{complaint}");
        }
    }

    #[test]
    fn a_change_outside_the_places_that_an_image_may_write_is_found() {
        for (use_of_chip, address, is_found) in [
            (Use::ReadsAtStart, TEST_SECTOR.start, true),
            (Use::WritesSector, TEST_SECTOR.start, false),
            (Use::WritesSector, TEST_SECTOR.start - 1, true),
            (Use::WritesSector, TEST_SECTOR.end, true),
            (Use::SavesProjects, STORE.start, false),
            (Use::SavesProjects, STORE.end - 1, false),
            (Use::SavesProjects, STORE.start - 1, true),
            (Use::SavesProjects, STORE.end, true),
        ] {
            let facts = Facts::fm1(0);
            let port = FlashPort::new(VARIANT, facts.status);
            let mut board = StoreBoard::new(facts, use_of_chip, port, chip(&[0; 64], 64));
            if use_of_chip != Use::ReadsAtStart {
                board.allow_writes();
            }
            assert!(!board.has_changed());
            board.memory[index(address)] ^= 1;
            assert_eq!(
                board.has_changed(),
                is_found,
                "{use_of_chip:?} {address:#07x}"
            );
        }
    }
}
