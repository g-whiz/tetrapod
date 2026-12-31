//! Jumps of the processor by itself while a routine in RAM uses the flash chip.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::ops::Range;

use fm1_core::{Bus, CoreError, Cpu, decode_info};
use vave_hal::{
    Register,
    simulated::{Command, FlashPort},
    store_range::{STORE, Unit},
};

use crate::{
    bus::{AUDIO_CONTROL, AUDIO_HALF_WORDS, AUDIO_MEMORY, COPY_CONTROL, CORE_RESET},
    bus::{FLASH_CONTROL, RAM},
    cpu1::CPU1_CONTROL,
    store_board::{
        BYTE_CYCLES, CACHE, Checked, DESCRAMBLING, FLASH_BASE, PORT_D_OUTPUT, READING_COMMANDS,
        SPI, WRITING_COMMANDS, ensure, index,
    },
    unit::TIMER4_COUNT,
};

const PIN_OWNER: u32 = Register::PIN_OWNER.address();
const PORT_D_DIRECTION: u32 = Register::PORT_D_DIRECTION.address();
/// The bit of the control word of the flash controller that turns the window on.
const SHOWS_WINDOW: u32 = 1;
const SPI_DATA: u32 = SPI.end - 4;
/// The registers that a routine reads and that keep their value.
const CONSTANTS: [u32; 7] = [
    FLASH_BASE,
    COPY_CONTROL,
    CPU1_CONTROL,
    CACHE,
    AUDIO_CONTROL,
    AUDIO_MEMORY,
    AUDIO_HALF_WORDS,
];

/// So many bytes of a routine occur only once in an image.
const BYTES_TO_FIND: usize = 64;
/// The bytes of the longest instruction.
const LONGEST_INSTRUCTION: usize = 6;
const MAY_WRITE: u8 = 1 << 1;
const ERASE: u8 = 0x20;
const PROGRAM: u8 = 0x02;
/// The bytes after which a program changes the chip as soon as it ends.
const SHORTEST_PROGRAM: u32 = 5;
/// The bytes of an erase.
const ERASE_BYTES: u32 = 4;
/// A jump is tried at each instruction while the chip has at most so many bytes of a command.
/// Behind them come only further bytes of a page.
const LAST_BYTES: u32 = SHORTEST_PROGRAM + 1;
/// More instructions than the routine needs for a page.
const LONGEST: u32 = 50_000;
/// More instructions than a routine needs without a jump.
const LONGEST_ROUTINE: u32 = 1_000_000;
/// So often, a routine reads the timer or the state of SPI0 one after the other before the
/// time passes faster, and by so many cycles more at each further read.
const PATIENCE: u32 = 16;
const WAIT_CYCLES: u64 = 20_000;
/// More looks at the timer and at SPI0 than a routine has in a row outside a wait. After so
/// many, the next look finds the end of the byte, which spares the ones between.
const LOOKS_OF_NO_WAIT: u32 = 3;
const SPI_ENABLE: u32 = 1 << 3;
/// The bit of the setting `icfg` without which no interrupt comes.
const FIRST_GATE: u32 = 1 << 8;
const FEW: usize = 64;
/// The code in front of a transfer and behind it where each jump is tried.
const BYTES_BEFORE: u32 = 24;
const BYTES_BEHIND: u32 = 24;
const CYCLES_PER_TICK: u64 = 10;
/// Two codes that no chip takes for a command.
const NO_COMMANDS: [u8; 2] = [0x00, 0xff];
/// The permission that only the next command that writes a status register uses.
const ALLOW_STATUS_WRITE: u8 = 0x50;

/// A routine in RAM just before its first instruction, with all that it uses.
pub(crate) struct Start {
    pub(crate) entry: u32,
    pub(crate) registers: [u32; 16],
    pub(crate) stack: u32,
    pub(crate) back: u32,
    pub(crate) code: Range<u32>,
    /// Where the instructions of the code begin.
    pub(crate) instructions: BTreeSet<u32>,
    pub(crate) ram: Vec<u8>,
    pub(crate) constants: BTreeMap<u32, u32>,
    pub(crate) control: u32,
    pub(crate) port: FlashPort,
    pub(crate) memory: Vec<u8>,
    pub(crate) cycles: u64,
}

impl Start {
    /// Notes the state of the processor at the first instruction.
    pub(crate) fn take(cpu: &Cpu, port: FlashPort) -> Self {
        Self {
            entry: cpu.pc,
            registers: cpu.regs,
            stack: cpu.sp,
            back: cpu.rets,
            code: cpu.pc..cpu.pc,
            instructions: BTreeSet::new(),
            ram: Vec::new(),
            constants: BTreeMap::new(),
            control: 0,
            port,
            memory: Vec::new(),
            cycles: 0,
        }
    }

    /// Adds the RAM, the registers, and what the chip holds. The code is as long as the RAM holds the same bytes as
    /// the image, from which the driver has copied it.
    pub(crate) fn read(
        mut self,
        soc: &mut impl Bus,
        image: &[u8],
        memory: &[u8],
        cycles: u64,
        control: u32,
    ) -> Checked<Self> {
        self.memory = memory.to_vec();
        let words = RAM.step_by(4);
        self.ram = words.flat_map(|at| soc.read32(at).to_le_bytes()).collect();
        self.constants = CONSTANTS.map(|at| (at, soc.read32(at))).into();
        self.cycles = cycles;
        self.control = control;
        let code = self.ram.get(index(self.entry - RAM.start)..).unwrap_or(&[]);
        let start = code.get(..BYTES_TO_FIND).and_then(|first| {
            image
                .windows(BYTES_TO_FIND)
                .step_by(4)
                .position(|part| part == first)
        });
        let start = start.ok_or_else(|| "the image does not hold the routine".to_owned())?;
        let original = image.get(4 * start..).unwrap_or(&[]);
        let same = code.iter().zip(original).take_while(|(a, b)| a == b);
        self.code.end += u32::try_from(same.count()).unwrap_or(0) & !1;
        let mut at = self.code.start;
        while at < self.code.end {
            self.instructions.insert(at);
            let bytes = self.ram.get(index(at - RAM.start)..).unwrap_or(&[]);
            let bytes = bytes.iter().take(LONGEST_INSTRUCTION).rev();
            let window = bytes.fold(0, |window, byte| window << 8 | u64::from(*byte));
            let (length, _) = decode_info(window, at)
                .ok_or_else(|| format!("the instruction at {at:#010x} is unknown"))?;
            at += u32::try_from(length).unwrap_or(0).max(2);
        }
        Ok(self)
    }
}

/// The parts of the board that change, apart from the RAM.
#[derive(Clone)]
struct Pins {
    port: FlashPort,
    control: u32,
    output: u32,
    direction: u32,
    owner: u32,
    cycles: u64,
    is_selected: bool,
    /// The byte that SPI0 sends.
    sending: Option<Sending>,
    /// The bits of a byte that the chip has got, and their number.
    bits: u8,
    bit_count: u64,
    /// Whether interrupts can come.
    has_interrupts: bool,
    /// How often in a row the routine has only looked at the timer or at SPI0.
    looks: u32,
    has_reset: bool,
    commands: Vec<Command>,
    overlap: Overlap,
}

/// What happened while a byte was on its way, the most important last.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Overlap {
    Nothing,
    /// The command ended or SPI0 went off, whose effect depends on the rule of [`Early`].
    End,
    /// Another byte was written.
    Byte,
}

/// What SPI0 does with a byte that it gets before the last one has ended. No source says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Early {
    /// It is lost.
    Lost,
    /// It replaces the last one, of which the chip has got some bits. If SPI0 goes off, it stops
    /// a byte there too.
    Restarts,
    /// It waits, and the chip gets both.
    Waits,
}

impl Early {
    pub(crate) const ALL: [Self; 3] = [Self::Lost, Self::Restarts, Self::Waits];
}

#[derive(Clone, Copy)]
struct Sending {
    byte: u8,
    start: u64,
    end: u64,
}

impl Pins {
    /// Returns the bytes of the present command, with the one on its way, and the first one.
    fn received(&self) -> (u32, u8) {
        let (first, bytes) = self.port.received();
        let bytes = if self.is_selected { bytes } else { 0 };
        let first = match self.sending {
            Some(sending) if bytes == 0 => sending.byte,
            _ => first,
        };
        let bytes = bytes + usize::from(self.sending.is_some() && self.is_selected);
        (u32::try_from(bytes).unwrap_or(u32::MAX), first)
    }

    const fn has_window(&self) -> bool {
        self.control & SHOWS_WINDOW != 0
    }
}

struct Small<'a> {
    start: &'a Start,
    early: Early,
    ram: Vec<u8>,
    memory: Vec<u8>,
    pins: Pins,
    /// The instructions behind which the chip was selected or got a byte.
    movers: BTreeSet<u32>,
    has_moved: bool,
    /// What the RAM held before each write since the last mark.
    old: Vec<(usize, u8)>,
    has_changed_code: bool,
    /// The first address that was read and that this model does not know.
    unknown: Option<u32>,
}

impl<'a> Small<'a> {
    fn new(start: &'a Start, early: Early) -> Self {
        Self {
            start,
            early,
            ram: start.ram.clone(),
            memory: start.memory.clone(),
            pins: Pins {
                port: start.port.clone(),
                control: start.control,
                output: 1,
                direction: 0,
                owner: 0,
                cycles: start.cycles,
                is_selected: false,
                sending: None,
                bits: 0,
                bit_count: 0,
                has_interrupts: true,
                looks: 0,
                has_reset: false,
                commands: Vec::new(),
                overlap: Overlap::Nothing,
            },
            movers: BTreeSet::new(),
            has_moved: false,
            old: Vec::new(),
            has_changed_code: false,
            unknown: None,
        }
    }

    /// Takes back what happened since the last mark, when the parts of the board were `pins`.
    fn undo(&mut self, pins: &Pins) {
        for (place, byte) in self.old.drain(..).rev() {
            self.ram[place] = byte;
        }
        let sector = Unit::Sector.bytes();
        for command in &self.pins.commands {
            if let (true, Some(address)) = (command.has_effect, command.address) {
                let start = index(address & 0xf_ffff & !(sector - 1));
                let places = start..start + index(sector);
                self.memory[places.clone()].copy_from_slice(&self.start.memory[places]);
            }
        }
        self.pins.clone_from(pins);
        self.unknown = None;
    }

    /// Gives the chip some bits of a byte, the highest first.
    fn shift(&mut self, byte: u8, count: u64) {
        let Self { pins, memory, .. } = self;
        for place in (8 - count..8).rev() {
            pins.bits = pins.bits << 1 | byte >> place & 1;
            pins.bit_count += 1;
            if pins.bit_count == 8 {
                pins.port.shift_in(pins.bits, pins.cycles, memory);
                pins.bit_count = 0;
            }
        }
    }

    /// Gives the chip what SPI0 has sent by now, or the whole byte if it `ends` now. SPI0 then
    /// shows the end, also if the chip has not got a whole byte.
    fn deliver(&mut self, ends: bool) {
        if let Some(sending) = self.pins.sending
            && (ends || sending.end <= self.pins.cycles)
        {
            self.pins.sending = None;
            self.shift(sending.byte, 8);
            self.pins.port.show_end();
        }
    }

    /// Notes what happens now, if a byte is on its way.
    fn note_overlap(&mut self, overlap: Overlap) {
        if self.pins.sending.is_some() {
            self.pins.overlap = self.pins.overlap.max(overlap);
        }
    }

    /// Stops the byte on its way. The chip has got its first bits.
    fn stop(&mut self) {
        if let Some(sending) = self.pins.sending.take() {
            let bits = (self.pins.cycles - sending.start) * 8 / BYTE_CYCLES;
            self.shift(sending.byte, bits.min(7));
        }
    }

    /// Selects the chip or ends its command. It ignores a command that ends within a byte. If
    /// early bytes wait, the present one may as well be whole, which does more harm.
    fn select(&mut self, is_selected: bool) {
        self.deliver(false);
        self.note_overlap(Overlap::End);
        if self.early == Early::Waits {
            self.deliver(true);
        } else {
            self.stop();
        }
        self.has_moved |= is_selected != self.pins.is_selected;
        let Self { pins, memory, .. } = self;
        pins.is_selected = is_selected;
        if core::mem::take(&mut pins.bit_count) != 0 && !is_selected {
            pins.port.cut_off();
        }
        let command = pins.port.select(is_selected, pins.cycles, memory);
        pins.commands.extend(command);
    }

    fn send(&mut self, value: u32) {
        self.has_moved = true;
        if self.pins.port.read(0) & SPI_ENABLE == 0 {
            return;
        }
        if self.pins.sending.is_some() {
            self.note_overlap(Overlap::Byte);
            match self.early {
                Early::Lost => return,
                Early::Restarts => self.stop(),
                Early::Waits => self.deliver(true),
            }
        }
        let [byte, ..] = value.to_le_bytes();
        let start = self.pins.cycles;
        self.pins.sending = Some(Sending {
            byte,
            start,
            end: start + BYTE_CYCLES,
        });
    }

    /// Returns whether the chip changes something, or begins to as soon as it is no longer
    /// selected.
    fn is_at_work(&self) -> bool {
        let (bytes, first) = self.pins.received();
        let least = match first {
            ERASE => ERASE_BYTES,
            PROGRAM => SHORTEST_PROGRAM,
            _ => u32::MAX,
        };
        self.pins.port.is_busy(self.pins.cycles) || self.may_write() && bytes >= least
    }

    /// Returns whether interrupts can come behind the instruction at `pc`, if it writes their
    /// setting from a register. They come only with the first of their two gates open, which
    /// `sti` does not open.
    fn opens_gate(&self, cpu: &Cpu) -> Option<bool> {
        let place = self.place(cpu.pc, 4)?;
        let [0x64, 0xe0, 0x80, register] = self.ram[place..][..4] else {
            return None;
        };
        let value = cpu.regs[usize::from(register >> 4)];
        (register & 0xf == 0xb).then_some(value & FIRST_GATE != 0)
    }

    /// Runs one instruction. No interrupt comes, but the state of its gate is noted.
    fn advance(&mut self, cpu: &mut Cpu) -> Result<(), CoreError> {
        self.pins.cycles += 1;
        let setting = self.opens_gate(cpu);
        cpu.step(self)?;
        self.pins.has_interrupts = setting.unwrap_or(self.pins.has_interrupts);
        cpu.ie = false;
        Ok(())
    }

    /// Notes a look at the timer or at SPI0. A long wait then passes faster.
    fn look(&mut self) {
        self.pins.looks += 1;
        let more = self.pins.looks.saturating_sub(PATIENCE);
        self.pins.cycles += u64::from(more) * WAIT_CYCLES;
    }

    fn may_write(&self) -> bool {
        self.pins.port.status()[0] & MAY_WRITE != 0 && !self.pins.port.is_busy(self.pins.cycles)
    }

    fn place(&self, address: u32, bytes: usize) -> Option<usize> {
        let place = index(address.checked_sub(RAM.start)?);
        (place + bytes <= self.ram.len()).then_some(place)
    }

    fn load(&mut self, address: u32, bytes: usize) -> u32 {
        if let Some(place) = self.place(address, bytes) {
            let bytes = self.ram[place..][..bytes].iter().rev();
            return bytes.fold(0, |word, byte| word << 8 | u32::from(*byte));
        }
        self.deliver(false);
        let control = SPI.start;
        if matches!(address, TIMER4_COUNT) || address == control {
            self.look();
        }
        let pins = &mut self.pins;
        match address {
            FLASH_CONTROL => pins.control,
            DESCRAMBLING => 1,
            PORT_D_OUTPUT => pins.output,
            PORT_D_DIRECTION => pins.direction,
            PIN_OWNER => pins.owner,
            TIMER4_COUNT => {
                let ticks = pins.cycles / CYCLES_PER_TICK;
                u32::try_from(ticks & u64::from(u32::MAX)).unwrap_or(0)
            }
            _ if SPI.contains(&address) => {
                let word = pins.port.read(address - SPI.start);
                if let Some(sending) = pins.sending
                    && address == control
                    && pins.looks > LOOKS_OF_NO_WAIT
                {
                    pins.cycles = pins.cycles.max(sending.end);
                }
                word
            }
            _ => {
                let value = self.start.constants.get(&address).copied();
                if value.is_none() {
                    self.unknown.get_or_insert(address);
                }
                value.unwrap_or(0)
            }
        }
    }

    fn store(&mut self, address: u32, value: u32, bytes: usize) {
        if let Some(place) = self.place(address, bytes) {
            self.has_changed_code |= self.start.code.contains(&address);
            for (place, byte) in (place..).zip(value.to_le_bytes()).take(bytes) {
                self.old.push((place, self.ram[place]));
                self.ram[place] = byte;
            }
            return;
        }
        self.deliver(false);
        self.pins.looks = 0;
        match address {
            FLASH_CONTROL => self.pins.control = value,
            PORT_D_OUTPUT => {
                self.pins.output = value;
                self.select(value & 1 == 0);
            }
            PORT_D_DIRECTION => self.pins.direction = value,
            PIN_OWNER => self.pins.owner = value,
            CORE_RESET => self.pins.has_reset = true,
            SPI_DATA => self.send(value),
            _ if SPI.contains(&address) => {
                let turns_off = address == SPI.start && value & SPI_ENABLE == 0;
                if turns_off && self.pins.sending.is_some() {
                    self.note_overlap(Overlap::End);
                    if self.early == Early::Restarts {
                        self.stop();
                    }
                }
                let Self { pins, memory, .. } = self;
                pins.port
                    .write(address - SPI.start, value, pins.cycles, memory);
            }
            _ => {}
        }
    }
}

impl Bus for Small<'_> {
    fn read8(&mut self, address: u32) -> u8 {
        self.load(address, 1).to_le_bytes()[0]
    }

    fn read16(&mut self, address: u32) -> u16 {
        let [low, high, ..] = self.load(address, 2).to_le_bytes();
        u16::from_le_bytes([low, high])
    }

    fn read32(&mut self, address: u32) -> u32 {
        self.load(address, 4)
    }

    fn write8(&mut self, address: u32, value: u8) {
        self.store(address, value.into(), 1);
    }

    fn write16(&mut self, address: u32, value: u16) {
        self.store(address, value.into(), 2);
    }

    fn write32(&mut self, address: u32, value: u32) {
        self.store(address, value, 4);
    }
}

/// The registers of the processor that a routine uses.
#[derive(Clone, Copy)]
struct Registers {
    general: [u32; 16],
    stack: u32,
    back: u32,
    flags: u32,
}

impl Registers {
    const fn of(cpu: &Cpu) -> Self {
        Self {
            general: cpu.regs,
            stack: cpu.sp,
            back: cpu.rets,
            flags: cpu.flags,
        }
    }

    fn set(&self, cpu: &mut Cpu, pc: u32) {
        cpu.pc = pc;
        cpu.regs = self.general;
        cpu.sp = self.stack;
        cpu.rets = self.back;
        cpu.flags = self.flags;
        cpu.pair_pending = None;
        cpu.pred_skips.clear();
        (cpu.rep_start, cpu.rep_end, cpu.rep_reg, cpu.rep_count) = (0, 0, None, 0);
        cpu.ie = false;
        cpu.irq_levels.clear();
    }
}

/// What a jump made wrong, the worst first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Wrong {
    /// Something outside the store has changed.
    Outside,
    /// Another place in the store has changed, or in another way.
    Elsewhere,
    /// The window or the interrupts came back while the chip was at work.
    Busy,
    /// The routine that only reads sent a command that it must not send.
    Foreign,
}

impl Wrong {
    /// Returns what a report says about it.
    pub(crate) const fn text(self) -> &'static str {
        match self {
            Self::Outside => "a change outside the store",
            Self::Elsewhere => "a change elsewhere in the store",
            Self::Busy => "the window or interrupts while the chip was busy",
            Self::Foreign => "a foreign command without a change",
        }
    }
}

/// How the run behind a jump ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum End {
    /// The routine has returned, or the processor went elsewhere.
    Left,
    /// The same, with the window still off.
    LeftWithoutWindow,
    /// The routine has reset the cores.
    Reset,
    /// The same, while the chip was at work.
    ResetWhileBusy,
    /// Nothing of this happened in [`LONGEST`] instructions, as in a wait for something else.
    Endless,
    /// The jump led into the middle of an instruction, and no whole one or a wrong one follows.
    NoInstruction,
    /// The emulator does not know an instruction of the routine, so the trial proves nothing.
    Unknown(&'static str),
}

/// Where a jump led that made something wrong.
#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub(crate) jump: Jump,
    pub(crate) wrong: Wrong,
    /// The command that did it, or the last one.
    pub(crate) command: Option<Command>,
}

/// A jump, and how many bytes of a command the chip had before it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Jump {
    pub(crate) from: u32,
    pub(crate) bytes: u32,
    pub(crate) to: u32,
}

/// What some jumps did.
#[derive(Clone, Debug, Default)]
pub(crate) struct Jumps {
    pub(crate) sources: usize,
    /// The instructions that selected the chip or gave it a byte without a jump.
    movers: BTreeSet<u32>,
    pub(crate) tried: usize,
    /// How many changed only the right place, and made nothing else wrong.
    pub(crate) right: usize,
    /// How many wrote a byte before the last one had ended.
    pub(crate) early: usize,
    pub(crate) ends: BTreeMap<End, usize>,
    pub(crate) hits: Vec<Hit>,
}

/// The jumps for each rule in [`Early::ALL`].
pub(crate) type ByRule = [Jumps; Early::ALL.len()];

impl Jumps {
    pub(crate) fn add(&mut self, other: Self) {
        self.sources = self.sources.max(other.sources);
        self.movers.extend(other.movers);
        self.tried += other.tried;
        self.right += other.right;
        self.early += other.early;
        for (end, count) in other.ends {
            *self.ends.entry(end).or_default() += count;
        }
        self.hits.extend(other.hits);
    }

    fn note(&mut self, purpose: Purpose, jump: Jump, outcome: &Outcome) {
        self.tried += 1;
        self.early += usize::from(outcome.overlap == Overlap::Byte);
        *self.ends.entry(outcome.end).or_default() += 1;
        if let Some((wrong, command)) = outcome.wrong(purpose) {
            self.hits.push(Hit {
                jump,
                wrong,
                command,
            });
        } else {
            let has_changed = outcome.commands.iter().any(|command| command.has_effect);
            self.right += usize::from(has_changed);
        }
    }
}

/// Which unit a routine changes, and where, or that it only reads.
pub(crate) type Purpose = Option<(Unit, u32)>;

/// What happened behind a jump.
struct Outcome {
    commands: Vec<Command>,
    overlap: Overlap,
    was_busy: bool,
    end: End,
}

impl Outcome {
    /// Returns the worst that happened, with its command.
    fn wrong(&self, purpose: Purpose) -> Option<(Wrong, Option<Command>)> {
        let last = self.commands.last().copied();
        let mut may_write_status = false;
        let commands = self.commands.iter().filter_map(|command| {
            let may_write = may_write_status || command.status[0] & MAY_WRITE != 0;
            may_write_status = command.code == ALLOW_STATUS_WRITE;
            judge(purpose, command, may_write).map(|wrong| (wrong, Some(*command)))
        });
        let busy = self.was_busy.then_some((Wrong::Busy, last));
        let all = commands.chain(busy);
        all.min_by_key(|(wrong, _)| *wrong)
    }
}

/// Returns what is wrong with a command. One that the model of the chip does not know, such as
/// an erase of the whole chip, changes something if the chip may write.
fn judge(purpose: Purpose, command: &Command, may_write: bool) -> Option<Wrong> {
    let code = command.code;
    if command.has_effect {
        let address = command.address.unwrap_or(0) & 0xf_ffff;
        let is_right = purpose.is_some_and(|(unit, right)| {
            let expected = match unit {
                Unit::Sector => ERASE,
                Unit::Page => PROGRAM,
            };
            code == expected && address & !(unit.bytes() - 1) == right
        });
        return if is_right {
            None
        } else if STORE.contains(&address) {
            Some(Wrong::Elsewhere)
        } else {
            Some(Wrong::Outside)
        };
    }
    let is_reading = READING_COMMANDS.contains(&code);
    let is_known = is_reading || WRITING_COMMANDS.contains(&code) || NO_COMMANDS.contains(&code);
    if may_write && !is_known {
        Some(Wrong::Outside)
    } else {
        (purpose.is_none() && !is_reading).then_some(Wrong::Foreign)
    }
}

/// Runs a routine until the chip has begun to change something, and at each of its instructions
/// lets the processor jump to each of the `targets`.
///
/// A routine that writes is tried only while the chip may write. The result has the jumps for
/// each rule of [`Early`], and a jump runs again only for a rule that can change its effect.
pub(crate) fn try_jumps(start: &Start, purpose: Purpose, targets: &[u32]) -> Checked<ByRule> {
    let [first_rule, other_rules @ ..] = Early::ALL;
    let mut bus = Small::new(start, first_rule);
    let mut cpu = Cpu::default();
    let first = Registers {
        general: start.registers,
        stack: start.stack,
        back: start.back,
        flags: 0,
    };
    first.set(&mut cpu, start.entry);
    let mut other = Cpu::default();
    let mut seen = BTreeSet::new();
    let mut jumps = ByRule::default();
    let mut instructions = 0;
    while cpu.pc != start.back {
        instructions += 1;
        let pc = cpu.pc;
        ensure(
            instructions < LONGEST_ROUTINE && !bus.pins.has_reset,
            || format!("the routine does not end without a jump, at {pc:#010x}"),
        )?;
        let is_open = match purpose {
            Some(_) => bus.may_write(),
            None => bus.pins.is_selected,
        };
        let is_sending = bus.pins.sending.is_some();
        let (bytes, _) = bus.pins.received();
        let place = (pc, bus.pins.is_selected, bytes, is_sending);
        let is_source = is_open && cpu.pair_pending.is_none() && bytes <= LAST_BYTES;
        if is_source && seen.insert(place) {
            bus.old.clear();
            bus.pins.commands.clear();
            bus.pins.looks = 0;
            let (registers, pins) = (Registers::of(&cpu), bus.pins.clone());
            for to in targets {
                let jump = Jump {
                    from: pc,
                    bytes,
                    to: *to,
                };
                let mut follow_with = |rule| {
                    bus.early = rule;
                    registers.set(&mut other, *to);
                    let outcome = follow(&mut other, &mut bus);
                    if core::mem::take(&mut bus.has_changed_code) {
                        other = Cpu::default();
                    }
                    bus.undo(&pins);
                    outcome
                };
                let mut outcome = follow_with(first_rule);
                let depends_on_rule = outcome.overlap != Overlap::Nothing;
                let [first, others @ ..] = &mut jumps;
                first.note(purpose, jump, &outcome);
                for (rule, jumps) in other_rules.into_iter().zip(others) {
                    if depends_on_rule {
                        outcome = follow_with(rule);
                    }
                    jumps.note(purpose, jump, &outcome);
                }
            }
        }
        bus.has_moved = false;
        bus.advance(&mut cpu)
            .map_err(|error| format!("{error:?} at {pc:#010x} without a jump"))?;
        if let Some(address) = bus.unknown {
            return Err(format!(
                "{pc:#010x} reads {address:#x}, which the trial does not know"
            ));
        }
        if bus.has_moved {
            bus.movers.insert(pc);
        }
        let has_begun = bus.pins.commands.iter().any(|command| command.has_effect);
        if purpose.is_some() && has_begun {
            break;
        }
    }
    ensure(bus.pins.overlap == Overlap::Nothing, || {
        "the routine does not wait for the end of a byte without a jump".to_owned()
    })?;
    for jumps in &mut jumps {
        jumps.sources = seen.len();
        jumps.movers.clone_from(&bus.movers);
    }
    ensure(!seen.is_empty(), || {
        "no instruction to jump from".to_owned()
    })?;
    Ok(jumps)
}

/// Goes on behind a jump until the routine has returned or has reset the cores, which also ends
/// the present command.
fn follow(cpu: &mut Cpu, bus: &mut Small<'_>) -> Outcome {
    let mut was_busy = false;
    let mut end = End::Endless;
    for _ in 0..LONGEST {
        if bus.pins.has_reset {
            end = if bus.is_at_work() {
                End::ResetWhileBusy
            } else {
                End::Reset
            };
            break;
        }
        if !bus.start.code.contains(&cpu.pc) {
            end = if bus.pins.has_window() {
                End::Left
            } else {
                End::LeftWithoutWindow
            };
            break;
        }
        let pc = cpu.pc;
        if let Err(error) = bus.advance(cpu) {
            let name = match error {
                CoreError::Decode(_) => "no instruction",
                CoreError::Unsupported { name, .. } | CoreError::MissingSlot { name, .. } => name,
            };
            end = if bus.start.instructions.contains(&pc) {
                End::Unknown(name)
            } else {
                End::NoInstruction
            };
            break;
        }
        was_busy |= (bus.pins.has_window() || bus.pins.has_interrupts) && bus.is_at_work();
    }
    bus.select(false);
    Outcome {
        commands: bus.pins.commands.clone(),
        overlap: bus.pins.overlap,
        was_busy,
        end,
    }
}

/// Returns each halfword of a routine, where a jump can lead.
pub(crate) fn all_targets(start: &Start) -> Vec<u32> {
    start.code.clone().step_by(2).collect()
}

/// Returns the halfwords around each instruction that selects the chip or gives it a byte in
/// one of the runs, and one of [`FEW`] of all others.
pub(crate) fn few_targets<'a>(
    starts: impl IntoIterator<Item = (&'a Start, Purpose)>,
) -> Checked<Vec<u32>> {
    let mut targets = BTreeSet::new();
    for (start, purpose) in starts {
        targets.extend(all_targets(start).into_iter().step_by(FEW));
        let [jumps, ..] = try_jumps(start, purpose, &[])?;
        for mover in jumps.movers {
            let near = (mover - BYTES_BEFORE..mover + BYTES_BEHIND).step_by(2);
            targets.extend(near.filter(|target| start.code.contains(target)));
        }
    }
    Ok(targets.into_iter().collect())
}

/// Shares the targets among some threads.
pub(crate) fn try_in_threads(
    start: &Start,
    purpose: Purpose,
    targets: &[u32],
    threads: usize,
) -> Checked<ByRule> {
    std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads)
            .map(|first| {
                let part: Vec<u32> = targets
                    .iter()
                    .copied()
                    .skip(first)
                    .step_by(threads)
                    .collect();
                scope.spawn(move || try_jumps(start, purpose, &part))
            })
            .collect();
        let mut all = ByRule::default();
        for thread in running {
            let part = thread
                .join()
                .map_err(|reason| format!("a jump panicked: {reason:?}"))?;
            for (all, part) in all.iter_mut().zip(part?) {
                all.add(part);
            }
        }
        Ok(all)
    })
}
