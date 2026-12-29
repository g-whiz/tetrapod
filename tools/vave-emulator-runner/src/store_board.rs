//! The parts of the board that the flash driver uses and that the emulator models too simply.

extern crate alloc;

use alloc::collections::BTreeMap;
use core::ops::Range;

use fm1_core::{Bus as _, Cpu};
use fm1_soc::Soc;
use vave_hal::{
    simulated::{CHIP_BYTES, Command, FlashPort, find_misuse},
    store_range::{STORE, window_address},
};
use vave_store_check::FACTS;

use crate::{cpu1::CPU1_CONTROL, machine::FLASH_WINDOW, unit::TIMER4_CONTROL};

pub(crate) const FLASH_CONTROL: u32 = 0x4_0200;
pub(crate) const FLASH_BASE: u32 = 0x4_020c;
pub(crate) const CACHE: u32 = 0x01ee_e008;
const DESCRAMBLING: u32 = 0x4_0300;
const PLAIN_LAST: u32 = 0x4_0308;
const PLAIN_FIRST: u32 = 0x4_030c;
const SPI: Range<u32> = 0x1_1c00..0x1_1c0c;
pub(crate) const EXCEPTION_VECTOR: u32 = 0x01c7_fe04;
pub(crate) const PORT_D_OUTPUT: u32 = 0x5_00c0;

const HOLDS_CPU1: u32 = 1 << 1;
const CACHE_IDLE: u32 = 1 << 14;

const RAM: Range<u32> = 0x01c0_0000..0x01c7_c000;
const WINDOW: Range<u32> = FLASH_WINDOW..FLASH_WINDOW + 0x0100_0000;
const SHOWN: Range<u32> = window_address(STORE.start)..window_address(STORE.end);
const LINE: u32 = 32;
pub(crate) const TIMER4_COUNT: u32 = TIMER4_CONTROL + 4;
/// How many cycles pass at each read of the timer while the image waits for nothing, 40 us.
const HOPELESS_CYCLES: u64 = 9_600;
/// The key of no unit.
const KEY: u8 = 0x5a;

/// Makes the cache forget the line whose address is in the register of the lowest bits.
const FLUSHINV: u16 = 0x0230;

/// A word of the board that reads wrong for a while.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WrongControl {
    /// The bits that read wrong.
    pub(crate) bits: u32,
    /// How many reads after each start of the controller are wrong.
    pub(crate) reads: u32,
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
    pub(crate) port: FlashPort,
    pub(crate) memory: Vec<u8>,
    pub(crate) log: Vec<Command>,
    /// Registers that read as these words, whatever the image writes.
    pub(crate) fixed: BTreeMap<u32, u32>,
    pub(crate) wrong_control: Option<WrongControl>,
    pub(crate) ignores_plain_range: bool,
    /// How often the count of the crystal reads the same after the image has set the entry of
    /// exceptions. It does so just before it starts the driver.
    pub(crate) stopped_timer_reads: u32,
    /// The chip and its memory right after this erase or program has begun, counted from 1.
    pub(crate) cut_in: Option<u32>,
    pub(crate) cut: Option<(FlashPort, Vec<u8>, u64)>,
    /// The addresses in RAM from which code of the image has run.
    pub(crate) ram_code: Range<u32>,
    pub(crate) has_bus_fault: bool,
    /// How many looks at the second processor find it held, before one finds it running.
    pub(crate) held_looks: Option<u32>,
    shown: Vec<u8>,
    control: u32,
    wrong_reads: u32,
    descrambling: u8,
    plain: Range<u32>,
    begun: u32,
    /// Whether the emulator may skip up to 20 us of a waiting loop at a time, which it must not
    /// do while the window is off.
    skips_waits: bool,
    is_in_ram: bool,
    exception_entry: u32,
    exception_is_set: bool,
    misuse: Option<String>,
}

fn index(address: u32) -> usize {
    usize::try_from(address).unwrap_or(usize::MAX)
}

impl StoreBoard {
    pub(crate) fn new(port: FlashPort, memory: Vec<u8>) -> Self {
        assert_eq!(memory.len(), CHIP_BYTES);
        let mut board = Self {
            port,
            memory,
            log: Vec::new(),
            fixed: BTreeMap::from([
                (FLASH_BASE, 0x4000),
                (CACHE, CACHE_IDLE),
                (CPU1_CONTROL, HOLDS_CPU1),
            ]),
            wrong_control: None,
            ignores_plain_range: false,
            stopped_timer_reads: 0,
            cut_in: None,
            cut: None,
            ram_code: 0..0,
            has_bus_fault: false,
            held_looks: None,
            shown: vec![0; index(STORE.end - STORE.start)],
            control: FACTS.control,
            wrong_reads: 0,
            descrambling: 1,
            plain: 0..0,
            begun: 0,
            skips_waits: true,
            is_in_ram: false,
            exception_entry: 0,
            exception_is_set: false,
            misuse: None,
        };
        SHOWN
            .step_by(index(LINE))
            .for_each(|line| board.discard(line));
        board
    }

    /// Prepares the pins of the chip as the bootloader leaves them.
    pub(crate) fn set_up(&mut self, soc: &mut Soc) {
        self.skips_waits = soc.periph.skip_idle;
        soc.write32(PORT_D_OUTPUT, 0b1101);
        soc.write32(PORT_D_OUTPUT + 8, 0);
    }

    /// Lets the time pass faster at a read of the timer when the image can only wait for the end
    /// of its limit.
    pub(crate) fn pass_time(&self, soc: &mut Soc, address: u32) {
        let is_hopeless = self.port.has_failed()
            || self.port.is_busy(u64::MAX)
            || self
                .port
                .stuck_answer()
                .is_some_and(|answer| answer & 1 != 0);
        if address == TIMER4_COUNT && self.control == 0 && is_hopeless {
            soc.add_ticks(HOPELESS_CYCLES);
        }
    }

    /// Returns whether the window works again as before the first use of the driver.
    pub(crate) const fn has_window(&self) -> bool {
        (self.control ^ FACTS.control) & FACTS.stable_control == 0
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
        if !SHOWN.contains(&line) {
            self.report(format!("the image discards the line {line:#010x}"));
            return;
        }
        let is_plain =
            self.descrambling & 2 != 0 && self.plain.contains(&line) && !self.ignores_plain_range;
        let key = if is_plain { 0 } else { KEY };
        let place = index(line - SHOWN.start);
        let flash = index(STORE.start) + place;
        for offset in 0..index(LINE) {
            self.shown[place + offset] = self.memory[flash + offset] ^ key;
        }
    }

    /// Checks the next instruction, and carries it out if it discards a line.
    pub(crate) fn check_instruction(&mut self, soc: &mut Soc, cpu: &Cpu) {
        self.is_in_ram = RAM.contains(&cpu.pc);
        if self.is_in_ram && cpu.pc != self.exception_entry {
            let end = cpu.pc + 2;
            self.ram_code = if self.ram_code.is_empty() {
                cpu.pc..end
            } else {
                self.ram_code.start.min(cpu.pc)..self.ram_code.end.max(end)
            };
            let instruction = soc.read16(cpu.pc);
            if instruction & 0xfff0 == FLUSHINV {
                self.discard(cpu.regs[usize::from(instruction & 0xf)]);
            }
        }
        if self.control != 0 {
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
            _ if SPI.contains(&address) => Some(self.port.read(address - SPI.start)),
            _ => None,
        }
    }

    /// Takes a write, and returns whether the emulator does not need it.
    pub(crate) fn write(&mut self, soc: &mut Soc, address: u32, value: u32) -> bool {
        let now = soc.periph.cycles;
        if self.fixed.contains_key(&address) {
            if address != EXCEPTION_VECTOR {
                self.report(format!("the image writes the register {address:#07x}"));
            }
            return true;
        }
        match address {
            FLASH_CONTROL => {
                if !self.is_in_ram {
                    self.report("code in flash writes the flash controller".to_owned());
                }
                if value != 0 && self.port.is_busy(now) {
                    self.report("the flash window comes back while the chip works".to_owned());
                }
                if value != 0 && self.control == 0 {
                    self.wrong_reads = self.wrong_control.map_or(0, |wrong| wrong.reads);
                }
                soc.periph.skip_idle = value != 0 && self.skips_waits;
                self.control = value;
            }
            EXCEPTION_VECTOR => {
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
                    self.log.push(command);
                    if command.has_effect {
                        self.begun += 1;
                        if self.cut_in == Some(self.begun) {
                            self.cut = Some((self.port.clone(), self.memory.clone(), now));
                        }
                    }
                }
                return false;
            }
            _ if SPI.contains(&address) => {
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
