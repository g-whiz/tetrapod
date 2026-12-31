//! Jumps of the processor by itself while a routine in RAM uses the flash chip.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::ops::Range;

use fm1_core::{Bus, Cpu};
use vave_hal::{
    simulated::{Command, FlashPort},
    store_range::{STORE, Unit},
};

use crate::{
    bus::{AUDIO_MEMORY, COPY_CONTROL, FLASH_CONTROL, RAM},
    cpu1::CPU1_CONTROL,
    store_board::{CACHE, Checked, FLASH_BASE, PORT_D_OUTPUT, ensure, index},
    unit::TIMER4_COUNT,
};

const CORE_RESET: u32 = 0x1_0000;
const DESCRAMBLING: u32 = 0x4_0300;
const PIN_OWNER: u32 = 0x5_101c;
const PORT_D_DIRECTION: u32 = PORT_D_OUTPUT + 8;
const SPI: Range<u32> = 0x1_1c00..0x1_1c0c;
const SPI_DATA: u32 = SPI.end - 4;
/// The control and the length of the audio output, whose buffer lies between them.
const AUDIO: [u32; 2] = [0x1_2e00, 0x1_2e20];
/// The registers that a routine reads and that keep their value.
const CONSTANTS: [u32; 7] = [
    FLASH_BASE,
    COPY_CONTROL,
    CPU1_CONTROL,
    CACHE,
    AUDIO[0],
    AUDIO_MEMORY,
    AUDIO[1],
];

/// So many bytes of a routine occur only once in an image.
const BYTES_TO_FIND: usize = 64;
const MAY_WRITE: u8 = 1 << 1;
const PROGRAM: u8 = 0x02;
/// The bytes after which a program changes the chip as soon as it ends.
const SHORTEST_PROGRAM: u32 = 5;
/// A jump is tried at each instruction while the chip has at most so many bytes of a command.
/// Behind them come only further bytes of a page.
const LAST_BYTES: u32 = SHORTEST_PROGRAM + 1;
/// Longer than all work between two bytes, except the waits for a failed bus or a busy chip.
const QUIET: u32 = 500;
const LONGEST: u32 = 100_000;
const FEW: usize = 16;
/// More than the work between the check of a byte and its transfer, and behind it.
const BYTES_BEFORE: u32 = 40;
const BYTES_BEHIND: u32 = 24;
const CYCLES_PER_TICK: u64 = 10;
/// The commands of the routine that only reads.
const READING: [u8; 4] = [0x03, 0x05, 0x35, 0x9f];

/// The commands of the driver, which change nothing else than the chip model says, and two codes
/// that no chip takes for a command.
const KNOWN: [u8; 12] = [
    0x00, 0x02, 0x03, 0x04, 0x05, 0x06, 0x20, 0x35, 0x66, 0x99, 0x9f, 0xff,
];
/// The permission that only the next command that writes a status register uses.
const ALLOW_STATUS_WRITE: u8 = 0x50;

/// Returns the first command that changes the chip, also one that the model does not know, such
/// as an erase of the whole chip.
fn first_change(commands: &[Command]) -> Option<Command> {
    let mut may_write_status = false;
    let mut commands = commands.iter().copied();
    commands.find(|command| {
        let may_write = may_write_status || command.status[0] & MAY_WRITE != 0;
        may_write_status = command.code == ALLOW_STATUS_WRITE;
        command.has_effect || may_write && !KNOWN.contains(&command.code)
    })
}

/// A routine in RAM just before its first instruction, with all that it uses.
pub(crate) struct Start {
    pub(crate) entry: u32,
    pub(crate) registers: [u32; 16],
    pub(crate) stack: u32,
    pub(crate) back: u32,
    pub(crate) code: Range<u32>,
    pub(crate) ram: Vec<u8>,
    pub(crate) constants: BTreeMap<u32, u32>,
    pub(crate) control: u32,
    pub(crate) port: FlashPort,
    pub(crate) memory: Vec<u8>,
    pub(crate) cycles: u64,
}

impl Start {
    /// Notes the state of the processor at the first instruction.
    pub(crate) fn take(cpu: &Cpu, port: FlashPort, memory: Vec<u8>) -> Self {
        Self {
            entry: cpu.pc,
            registers: cpu.regs,
            stack: cpu.sp,
            back: cpu.rets,
            code: cpu.pc..cpu.pc,
            ram: Vec::new(),
            constants: BTreeMap::new(),
            control: 0,
            port,
            memory,
            cycles: 0,
        }
    }

    /// Copies the RAM and the registers. The code is as long as the RAM holds the same bytes as
    /// the image, from which the driver has copied it.
    pub(crate) fn read(
        mut self,
        soc: &mut impl Bus,
        image: &[u8],
        cycles: u64,
        control: u32,
    ) -> Checked<Self> {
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
    /// The bytes since the chip was selected, and the first of them.
    bytes: u32,
    first: u8,
    /// When the chip was last selected or got a byte.
    moved_at: u64,
    has_reset: bool,
    commands: Vec<Command>,
}

struct Small<'a> {
    start: &'a Start,
    ram: Vec<u8>,
    memory: Vec<u8>,
    pins: Pins,
    /// The instructions behind which the chip was selected or got a byte.
    movers: BTreeSet<u32>,
    /// What the RAM held before each write since the last mark.
    old: Vec<(usize, u8)>,
    has_changed_code: bool,
}

impl<'a> Small<'a> {
    fn new(start: &'a Start) -> Self {
        Self {
            start,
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
                bytes: 0,
                first: 0,
                moved_at: 0,
                has_reset: false,
                commands: Vec::new(),
            },
            movers: BTreeSet::new(),
            old: Vec::new(),
            has_changed_code: false,
        }
    }

    fn undo(&mut self) {
        for (place, byte) in self.old.drain(..).rev() {
            self.ram[place] = byte;
        }
    }

    fn select(&mut self, is_selected: bool) {
        let Self { pins, memory, .. } = self;
        if is_selected != pins.is_selected {
            pins.is_selected = is_selected;
            pins.bytes = 0;
            pins.moved_at = pins.cycles;
        }
        let command = pins.port.select(is_selected, pins.cycles, memory);
        pins.commands.extend(command);
    }

    fn send(&mut self, value: u32) {
        let Self { pins, memory, .. } = self;
        if pins.bytes == 0 {
            [pins.first, ..] = value.to_le_bytes();
        }
        pins.bytes += 1;
        pins.moved_at = pins.cycles;
        pins.port.write(8, value, pins.cycles, memory);
    }

    /// Returns whether the chip begins a program as soon as it is no longer selected.
    fn has_program(&self) -> bool {
        self.pins.first == PROGRAM && self.pins.bytes >= SHORTEST_PROGRAM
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
        let pins = &self.pins;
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
            _ if SPI.contains(&address) => pins.port.read(address - SPI.start),
            _ => self.start.constants.get(&address).copied().unwrap_or(0),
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

/// Where a jump led that made the chip do something wrong.
#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub(crate) from: u32,
    pub(crate) bytes: u32,
    pub(crate) to: u32,
    pub(crate) command: Command,
    /// Whether the command changes the chip, or only does not belong to the routine.
    pub(crate) has_changed: bool,
}

/// What some jumps did.
#[derive(Clone, Debug, Default)]
pub(crate) struct Jumps {
    pub(crate) sources: usize,
    /// The instructions that selected the chip or gave it a byte without a jump.
    movers: BTreeSet<u32>,
    pub(crate) tried: usize,
    /// How many erased or programmed the right place, and another one in the store.
    pub(crate) right: usize,
    pub(crate) elsewhere: usize,
    /// Those outside the store, or a command that the routine for reading must not send.
    pub(crate) hits: Vec<Hit>,
}

impl Jumps {
    pub(crate) fn add(&mut self, other: Self) {
        self.sources = self.sources.max(other.sources);
        self.movers.extend(other.movers);
        self.tried += other.tried;
        self.right += other.right;
        self.elsewhere += other.elsewhere;
        self.hits.extend(other.hits);
    }
}

/// Which unit a routine changes, and where, or that it only reads.
pub(crate) type Purpose = Option<(Unit, u32)>;

/// Runs a routine until the chip has begun to change something, and at each of its instructions
/// lets the processor jump to each of the `targets`.
///
/// A routine that writes is tried only while the chip may write. The jump ends with a command
/// that changes the chip, or when nothing goes to the chip any more, as before a reset, which
/// ends the command.
pub(crate) fn try_jumps(start: &Start, purpose: Purpose, targets: &[u32]) -> Checked<Jumps> {
    let mut bus = Small::new(start);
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
    let mut jumps = Jumps::default();
    while cpu.pc != start.back {
        let is_open = match purpose {
            Some(_) => bus.may_write(),
            None => bus.pins.is_selected,
        };
        let place = (cpu.pc, bus.pins.is_selected, bus.pins.bytes);
        let is_source = is_open && cpu.pair_pending.is_none() && bus.pins.bytes <= LAST_BYTES;
        if is_source && seen.insert(place) {
            bus.old.clear();
            let (registers, pins) = (Registers::of(&cpu), bus.pins.clone());
            for to in targets {
                registers.set(&mut other, *to);
                bus.pins.moved_at = bus.pins.cycles;
                bus.pins.commands.clear();
                let outcome = follow(&mut other, &mut bus, purpose.is_some());
                jumps.note(purpose, outcome, (cpu.pc, pins.bytes, *to));
                if core::mem::take(&mut bus.has_changed_code) {
                    other = Cpu::default();
                }
                bus.undo();
                bus.pins.clone_from(&pins);
            }
        }
        bus.pins.cycles += 1;
        let (pc, moved_at) = (cpu.pc, bus.pins.moved_at);
        cpu.step(&mut bus)
            .map_err(|error| format!("{error:?} at {pc:#010x} without a jump"))?;
        if bus.pins.moved_at != moved_at {
            bus.movers.insert(pc);
        }
        let has_begun = bus.pins.commands.iter().any(|command| command.has_effect);
        if purpose.is_some() && has_begun {
            break;
        }
    }
    jumps.sources = seen.len();
    jumps.movers = bus.movers;
    ensure(jumps.sources > 0, || {
        "no instruction to jump from".to_owned()
    })?;
    Ok(jumps)
}

impl Jumps {
    fn note(
        &mut self,
        purpose: Purpose,
        outcome: Option<(Command, bool)>,
        (from, bytes, to): (u32, u32, u32),
    ) {
        self.tried += 1;
        let Some((command, has_changed)) = outcome else {
            return;
        };
        let address = command.address.unwrap_or(0) & 0xf_ffff;
        if let Some((unit, right)) = purpose
            && command.has_effect
            && STORE.contains(&address)
        {
            let is_right = address & !(unit.bytes() - 1) == right;
            self.right += usize::from(is_right);
            self.elsewhere += usize::from(!is_right);
            return;
        }
        self.hits.push(Hit {
            from,
            bytes,
            to,
            command,
            has_changed,
        });
    }
}

/// Goes on behind a jump, and returns the first command that changes the chip, with `true`. For
/// a routine that only reads, it otherwise returns the first command that this one must not send.
fn follow(cpu: &mut Cpu, bus: &mut Small<'_>, writes: bool) -> Option<(Command, bool)> {
    let end = bus.pins.cycles + u64::from(LONGEST);
    let change = |bus: &Small<'_>| first_change(&bus.pins.commands).map(|command| (command, true));
    while bus.pins.cycles < end
        && bus.pins.cycles - bus.pins.moved_at < u64::from(QUIET)
        && bus.start.code.contains(&cpu.pc)
        && !bus.pins.has_reset
        && !(writes && bus.has_program())
    {
        bus.pins.cycles += 1;
        if cpu.step(bus).is_err() {
            break;
        }
        let change = change(bus);
        if change.is_some() {
            return change;
        }
    }
    bus.select(false);
    change(bus).or_else(|| {
        let mut commands = bus.pins.commands.iter().copied();
        let other = commands.find(|command| !writes && !READING.contains(&command.code));
        other.map(|command| (command, false))
    })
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
        for mover in try_jumps(start, purpose, &[])?.movers {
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
) -> Checked<Jumps> {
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
        let mut all = Jumps::default();
        for thread in running {
            let part = thread
                .join()
                .map_err(|reason| format!("a jump panicked: {reason:?}"))?;
            all.add(part?);
        }
        Ok(all)
    })
}
