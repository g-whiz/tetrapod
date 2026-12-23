//! The timing program, called as the mask ROM calls a program in download mode.

use core::{error::Error, fmt, ops::Range};
use std::collections::HashSet;

use fm1_core::{Bus, Cpu};
use vave_ram_timing::{
    CASES, CYCLE_LIMIT, Case, FIRST_COMMAND, IMAGE_START, KNOWN_CYCLES, READ_RAM, RESULT_WORDS,
    RESULTS_START, Results, TIMER_MHZ, Work,
};

use crate::cost::{Cost, Meter};

const IMAGE_END: u32 = 0x01c7_f000;
/// The place of the two words that say where the data and the stack start.
const BOUNDS: u32 = IMAGE_START + 0xf8;
const STACK_BYTES: u32 = 0x4000;
/// The stack that the program must leave unused in every case.
const STACK_RESERVE: u32 = 0x800;

const PARAMETERS: u32 = 0x01c0_6000;
const HANDLER_PLACE: u32 = 0x01c0_6100;
const BLOCK: u32 = 0x01c0_6201;
const BLOCK_BYTES: usize = 31;
const ANSWER: u32 = 0x01c0_6300;
const ANSWER_BYTES: usize = 16;
const ROM_STACK: Range<u32> = 0x01c0_7000..0x01c0_7100;
const SEND: u32 = 0x0010_0000;
const RECEIVE: u32 = 0x0010_0080;
const RETURN: u32 = 0x0010_00c0;
const JUNK: u32 = 0xa5a5_5a00;
const PART_BYTES: usize = 512;

const TIMER_CONTROL: u32 = 0x0001_0800;
const TIMER_COUNT: u32 = 0x0001_0804;
const TIMER_PERIOD: u32 = 0x0001_0808;
const CYCLE_COUNT: u32 = 0x01ee_e218;
const COUNTER_CONTROL: u32 = 0x01ee_e344;
/// What the program writes to the timer to let it count a quarter of the crystal.
const TIMER_RUNS: u32 = 0x4019;

const ROM_MHZ: u64 = 48;
/// The error that the call of an empty function leaves.
const KNOWN_TOLERANCE: u32 = 4;
const STEP_LIMIT: usize = 20_000_000;

/// What the timing program did that it must not do.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RamTimingError {
    case: String,
    reason: String,
}

impl fmt::Display for RamTimingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.case, self.reason)
    }
}

impl Error for RamTimingError {}

/// The cycles of a command by two of the estimates.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default)]
pub struct CommandCycles {
    /// The highest estimate.
    pub high: u64,
    /// The calibrated estimate.
    pub calibrated: u64,
}

impl CommandCycles {
    const fn or_longer(self, other: Self) -> Self {
        if other.high > self.high { other } else { self }
    }
}

/// What the emulator found out about the timing program.
#[derive(Clone, Debug)]
pub struct RamTimingCheck {
    estimates: [Results; 3],
    longest: CommandCycles,
    longest_of_load: CommandCycles,
    total: u64,
    stack: u32,
    executed: Vec<u32>,
}

impl RamTimingCheck {
    /// Returns what the program would report if its cycles were the lowest, the
    /// highest, and the calibrated estimate.
    #[must_use]
    pub const fn estimates(&self) -> &[Results; 3] {
        &self.estimates
    }

    /// Returns the cycles of the longest command.
    #[must_use]
    pub const fn longest_command(&self) -> CommandCycles {
        self.longest
    }

    /// Returns the cycles of the longest command of a load.
    #[must_use]
    pub const fn longest_command_of_load(&self) -> CommandCycles {
        self.longest_of_load
    }

    /// Returns the highest estimate of the seconds that all commands of a run on the
    /// unit take together, without the time of USB and of the upload.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "a run has far fewer than 2^52 cycles"
    )]
    pub fn seconds(&self) -> f64 {
        self.total as f64 / (ROM_MHZ as f64 * 1e6)
    }

    /// Returns the number of bytes that the program used of its stack.
    #[must_use]
    pub const fn stack_bytes(&self) -> u32 {
        self.stack
    }

    /// Returns the address of each instruction that a run executed, in their order.
    ///
    /// The runs show nothing about the other instructions, so a person or an agent
    /// has to review those.
    #[must_use]
    pub fn executed(&self) -> &[u32] {
        &self.executed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Estimate {
    Lowest,
    Highest,
    Calibrated,
}

impl Estimate {
    fn of(self, cost: &Cost) -> u64 {
        let [low, high] = cost.cycles();
        match self {
            Self::Lowest => low,
            Self::Highest => high,
            Self::Calibrated => cost.calibrated_cycles(),
        }
    }
}

/// How the clocks of the chip behave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clocks {
    /// The cycle counter shows an estimate.
    Estimate(Estimate),
    /// Neither clock moves.
    Stopped,
    /// Something else uses the timer, and the cycle counter already runs.
    Taken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Registers {
    timer_control: u32,
    timer_count: u32,
    timer_period: u32,
    counter_control: u32,
}

/// The memory and the registers that the program may use. Any other access is
/// recorded.
struct Memory {
    image: Vec<u8>,
    code: Range<u32>,
    data: Range<u32>,
    parameters: [u8; 12],
    handler: [u8; 4],
    block: [u8; BLOCK_BYTES],
    answer: [u8; ANSWER_BYTES],
    rom_stack: Vec<u8>,
    registers: Registers,
    clocks: Clocks,
    meter: Meter,
    total: Cost,
    misuse: Option<String>,
}

fn place(start: u32, length: usize, address: u32, bytes: usize) -> Option<Range<usize>> {
    let first = usize::try_from(address.checked_sub(start)?).ok()?;
    let end = first.checked_add(bytes)?;
    (end <= length).then_some(first..end)
}

fn is_aligned(address: u32, length: usize) -> bool {
    usize::try_from(address).is_ok_and(|address| address.is_multiple_of(length))
}

impl Memory {
    fn ram(&self, address: u32, length: usize) -> Option<&[u8]> {
        let find = |start, bytes: &'_ [u8]| place(start, bytes.len(), address, length);
        if let Some(place) = find(IMAGE_START, &self.image) {
            return self.image.get(place);
        }
        if let Some(place) = find(PARAMETERS, &self.parameters) {
            return self.parameters.get(place);
        }
        if let Some(place) = find(BLOCK, &self.block) {
            return self.block.get(place);
        }
        if let Some(place) = find(ANSWER, &self.answer) {
            return self.answer.get(place);
        }
        find(ROM_STACK.start, &self.rom_stack).and_then(|place| self.rom_stack.get(place))
    }

    fn writable_ram(&mut self, address: u32, length: usize) -> Option<&mut [u8]> {
        let results = place(RESULTS_START, 4 * RESULT_WORDS, address, length);
        if results.is_some() || self.data.contains(&address) {
            let place = place(IMAGE_START, self.image.len(), address, length)?;
            return self.image.get_mut(place);
        }
        if let Some(place) = place(HANDLER_PLACE, self.handler.len(), address, length) {
            return self.handler.get_mut(place);
        }
        if let Some(place) = place(ANSWER, self.answer.len(), address, length) {
            return self.answer.get_mut(place);
        }
        let place = place(ROM_STACK.start, self.rom_stack.len(), address, length)?;
        self.rom_stack.get_mut(place)
    }

    /// Returns the cycles since the start, by the estimate that the counter shows.
    fn now(&mut self, estimate: Estimate) -> u64 {
        let new = self.meter.take();
        self.total.add(&new);
        estimate.of(&self.total)
    }

    fn cycles(&mut self) -> CommandCycles {
        CommandCycles {
            high: self.now(Estimate::Highest),
            calibrated: self.now(Estimate::Calibrated),
        }
    }

    fn cycle_count(&mut self) -> u32 {
        let estimate = match self.clocks {
            Clocks::Estimate(estimate) => estimate,
            Clocks::Stopped => return 7,
            Clocks::Taken => Estimate::Lowest,
        };
        if self.registers.counter_control & 7 != 7 {
            return 7;
        }
        low_word(self.now(estimate)).wrapping_sub(5_000)
    }

    fn timer_count(&mut self) -> u32 {
        let Clocks::Estimate(estimate) = self.clocks else {
            return self.registers.timer_count;
        };
        if self.registers.timer_control != TIMER_RUNS {
            return self.registers.timer_count;
        }
        low_word(self.now(estimate) * u64::from(TIMER_MHZ) / ROM_MHZ)
    }

    fn read_register(&mut self, address: u32) -> Option<u32> {
        match address {
            TIMER_CONTROL => Some(self.registers.timer_control),
            TIMER_COUNT => Some(self.timer_count()),
            TIMER_PERIOD => Some(self.registers.timer_period),
            CYCLE_COUNT => Some(self.cycle_count()),
            COUNTER_CONTROL => Some(self.registers.counter_control),
            _ => None,
        }
    }

    fn register_to_write(&mut self, address: u32) -> Option<&mut u32> {
        let is_free = self.clocks != Clocks::Taken;
        match address {
            TIMER_CONTROL if is_free => Some(&mut self.registers.timer_control),
            TIMER_COUNT if is_free => Some(&mut self.registers.timer_count),
            TIMER_PERIOD if is_free => Some(&mut self.registers.timer_period),
            COUNTER_CONTROL => Some(&mut self.registers.counter_control),
            _ => None,
        }
    }

    fn load<const N: usize>(&mut self, address: u32) -> [u8; N] {
        let mut value = [0; N];
        if is_aligned(address, N) {
            if let Some(bytes) = self.ram(address, N) {
                value.copy_from_slice(bytes);
                return value;
            }
            if N == 4
                && let Some(word) = self.read_register(address)
            {
                value.copy_from_slice(&word.to_le_bytes());
                return value;
            }
        }
        self.record("read", address, N);
        value
    }

    fn store<const N: usize>(&mut self, address: u32, value: [u8; N]) {
        if is_aligned(address, N) {
            if let Some(bytes) = self.writable_ram(address, N) {
                bytes.copy_from_slice(&value);
                return;
            }
            if let Ok(word) = <[u8; 4]>::try_from(value.as_slice())
                && let Some(register) = self.register_to_write(address)
            {
                *register = u32::from_le_bytes(word);
                return;
            }
        }
        self.record("wrote", address, N);
    }

    fn record(&mut self, verb: &str, address: u32, length: usize) {
        self.misuse
            .get_or_insert_with(|| format!("it {verb} {length} bytes at {address:#010x}"));
    }
}

/// Returns the lower half, as a counter of 32 bits shows it.
const fn low_word(value: u64) -> u32 {
    let [a, b, c, d, ..] = value.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

impl Bus for Memory {
    fn read8(&mut self, addr: u32) -> u8 {
        u8::from_le_bytes(self.load(addr))
    }

    fn read16(&mut self, addr: u32) -> u16 {
        u16::from_le_bytes(self.load(addr))
    }

    fn read32(&mut self, addr: u32) -> u32 {
        u32::from_le_bytes(self.load(addr))
    }

    fn fetch32(&mut self, addr: u32) -> u32 {
        let mut word = [0; 4];
        for (byte, address) in word.iter_mut().zip(addr..) {
            if let Some([value]) = self.ram(address, 1) {
                *byte = *value;
            }
        }
        u32::from_le_bytes(word)
    }

    fn write8(&mut self, addr: u32, value: u8) {
        self.store(addr, value.to_le_bytes());
    }

    fn write16(&mut self, addr: u32, value: u16) {
        self.store(addr, value.to_le_bytes());
    }

    fn write32(&mut self, addr: u32, value: u32) {
        self.store(addr, value.to_le_bytes());
    }
}

/// The mask ROM in download mode, as far as the program sees it.
struct Rom {
    cpu: Cpu,
    memory: Memory,
    handler: u32,
    sent: Vec<u8>,
    last: CommandCycles,
    longest: CommandCycles,
    longest_of_load: CommandCycles,
    lowest_stack: u32,
}

impl Rom {
    fn new(image: &[u8], clocks: Clocks) -> Result<Self, String> {
        let word = |address| {
            let place = place(IMAGE_START, image.len(), address, 4)?;
            let bytes = <[u8; 4]>::try_from(image.get(place)?).ok()?;
            Some(u32::from_le_bytes(bytes))
        };
        let end = u32::try_from(image.len())
            .ok()
            .and_then(|length| IMAGE_START.checked_add(length))
            .filter(|end| *end <= IMAGE_END)
            .ok_or("it reaches the records of the firmware")?;
        let bounds = word(BOUNDS).zip(word(BOUNDS + 4));
        let (data, stack) = bounds.ok_or("it is too short")?;
        let results_end = RESULTS_START + 4 * low_word(RESULT_WORDS as u64);
        if !(results_end < data && data < stack && stack + STACK_BYTES < end) {
            return Err("it names no place for its data and its stack".to_owned());
        }
        let (timer_control, counter_control) = match clocks {
            Clocks::Taken => (0x19, 0x107),
            Clocks::Estimate(_) | Clocks::Stopped => (0x8000, 0x100),
        };
        Ok(Self {
            cpu: Cpu::new(IMAGE_START),
            memory: Memory {
                image: image.to_vec(),
                code: IMAGE_START..data,
                data: data..end,
                parameters: [0; 12],
                handler: [0; 4],
                block: [0; BLOCK_BYTES],
                answer: [0; ANSWER_BYTES],
                rom_stack: vec![0xee; 0x100],
                registers: Registers {
                    timer_control,
                    timer_count: 0x1234,
                    timer_period: 0x5678,
                    counter_control,
                },
                clocks,
                meter: Meter::default(),
                total: Cost::default(),
                misuse: None,
            },
            handler: 0,
            sent: Vec::new(),
            last: CommandCycles::default(),
            longest: CommandCycles::default(),
            longest_of_load: CommandCycles::default(),
            lowest_stack: stack + STACK_BYTES,
        })
    }

    /// Calls `function` and returns its result.
    fn call(&mut self, function: u32, arguments: [u32; 2]) -> Result<u32, String> {
        self.sent.clear();
        let mut registers = [0; 16];
        for (register, junk) in registers.iter_mut().zip(JUNK..) {
            *register = junk;
        }
        registers[..2].copy_from_slice(&arguments);
        self.cpu.regs = registers;
        self.cpu.sp = ROM_STACK.end;
        self.cpu.rets = RETURN;
        self.cpu.pc = function;
        let before = self.memory.registers;
        let start = self.memory.cycles();

        for _ in 0..STEP_LIMIT {
            let pc = self.cpu.pc;
            if pc == RETURN {
                if self.cpu.sp != ROM_STACK.end || self.cpu.regs[4..] != registers[4..] {
                    return Err("it changed a register that it must preserve".to_owned());
                }
                if self.memory.registers != before {
                    return Err("it did not put a register of the chip back".to_owned());
                }
                let end = self.memory.cycles();
                let cycles = end.high - start.high;
                self.last = CommandCycles {
                    high: cycles,
                    calibrated: end.calibrated - start.calibrated,
                };
                self.longest = self.longest.or_longer(self.last);
                if cycles > CYCLE_LIMIT {
                    return Err(format!("it took {cycles} cycles, more than {CYCLE_LIMIT}"));
                }
                return Ok(self.cpu.regs[0]);
            }
            if pc == SEND {
                self.receive_part()?;
                continue;
            }
            if !self.memory.code.contains(&pc) {
                return Err(format!("it jumped to {pc:#010x}"));
            }
            self.cpu
                .step(&mut self.memory)
                .map_err(|error| format!("{error:?} at {pc:#010x}"))?;
            if let Some(misuse) = &self.memory.misuse {
                return Err(format!("{misuse}, at {pc:#010x}"));
            }
            if !ROM_STACK.contains(&self.cpu.sp) && self.cpu.sp != ROM_STACK.end {
                self.lowest_stack = self.lowest_stack.min(self.cpu.sp);
            }
            let window = self.window(pc);
            self.memory.meter.add(pc, self.cpu.pc, || window)?;
        }
        Err(format!("it did not return within {STEP_LIMIT} steps"))
    }

    fn window(&self, address: u32) -> u64 {
        let bytes = self.memory.ram(address, 6).unwrap_or_default();
        bytes
            .iter()
            .rev()
            .fold(0, |word, byte| word << 8 | u64::from(*byte))
    }

    /// Acts as the send function, which may change every register that a callee does
    /// not have to preserve.
    fn receive_part(&mut self) -> Result<(), String> {
        let [address, length, ..] = self.cpu.regs;
        let bytes = usize::try_from(length).unwrap_or(usize::MAX);
        if bytes == 0 || bytes > PART_BYTES {
            return Err(format!("it sent a part of {bytes} bytes"));
        }
        if !ROM_STACK.contains(&self.cpu.sp) {
            return Err("it called the ROM on its own stack".to_owned());
        }
        let is_answer = place(ANSWER, ANSWER_BYTES, address, bytes).is_some();
        let is_result = place(RESULTS_START, 4 * RESULT_WORDS, address, bytes).is_some();
        match self.memory.ram(address, bytes) {
            Some(part) if is_answer || is_result => self.sent.extend_from_slice(part),
            _ => return Err(format!("it sent {bytes} bytes from {address:#010x}")),
        }
        self.cpu.pc = self.cpu.rets;
        self.cpu.rets = JUNK;
        self.cpu.regs[..4].fill(JUNK);
        self.cpu.flags = !self.cpu.flags & 0xf;
        Ok(())
    }

    fn install(&mut self) -> Result<(), String> {
        let words = [SEND, RECEIVE, HANDLER_PLACE].map(u32::to_le_bytes);
        self.memory.parameters.copy_from_slice(words.as_flattened());
        let result = self.call(IMAGE_START, [PARAMETERS, 1])?;
        if result != 0 || !self.sent.is_empty() {
            return Err(format!("its start returned {result:#x}, expected 0"));
        }
        self.handler = u32::from_le_bytes(self.memory.handler);
        if !self.memory.code.contains(&self.handler) {
            return Err(format!("it installed the handler {:#010x}", self.handler));
        }
        Ok(())
    }

    /// Sends one command block, laid out as M-Flasher does it.
    fn command(&mut self, opcode: u16, address: u32, length: u16) -> Result<u32, String> {
        let wanted = if opcode == READ_RAM { length } else { 16 };
        let block = &mut self.memory.block;
        block.fill(0xff);
        block[..4].copy_from_slice(b"USBC");
        block[8..12].copy_from_slice(&u32::from(wanted).to_le_bytes());
        block[12] = 0x80;
        block[13] = 0;
        block[14] = 16;
        block[15..17].copy_from_slice(&opcode.to_be_bytes());
        block[17..21].copy_from_slice(&address.to_be_bytes());
        block[21..23].copy_from_slice(&length.to_be_bytes());
        self.memory.answer.fill(0x55);
        self.call(self.handler, [BLOCK, ANSWER])
    }

    fn expect_refusal(&mut self, opcode: u16, address: u32, length: u16) -> Result<(), String> {
        let result = self.command(opcode, address, length)?;
        if result != 0 || !self.sent.is_empty() {
            return Err(format!("it returned {result:#x}, expected 0 and no data"));
        }
        Ok(())
    }

    fn run_case(&mut self, case: &Case, opcode: u16) -> Result<(), String> {
        for command in 1..=case.commands() {
            self.run_command(opcode, command == case.commands())
                .map_err(|reason| format!("command {command}: {reason}"))?;
            if case.commands() > 1 {
                self.longest_of_load = self.longest_of_load.or_longer(self.last);
            }
        }
        Ok(())
    }

    /// Sends one command of a case. Only the first command of a load may give no
    /// sample yet.
    fn run_command(&mut self, opcode: u16, is_last: bool) -> Result<(), String> {
        let result = self.command(opcode, u32::MAX, u16::MAX)?;
        if result != 1 || self.sent.len() != ANSWER_BYTES {
            return Err(format!(
                "it returned {result:#x} and sent {} bytes, expected 1 and {ANSWER_BYTES}",
                self.sent.len()
            ));
        }
        if self.sent[..2] != opcode.to_be_bytes() || (is_last && self.sent[4..8] == [0; 4]) {
            return Err("its answer names another command or no sample".to_owned());
        }
        Ok(())
    }

    /// Runs each load again after another case has interrupted it, and then sends one
    /// command too many, as the computer does if an answer was lost. Neither may
    /// change the output.
    fn interrupt_loads(&mut self) -> Result<(), String> {
        for (case, opcode) in CASES.iter().zip(FIRST_COMMAND..) {
            if case.commands() > 1 {
                self.run_command(opcode, false)?;
                self.run_command(opcode, false)?;
                self.run_command(FIRST_COMMAND, true)?;
                self.run_case(case, opcode)?;
                self.run_command(opcode, true)?;
            }
        }
        Ok(())
    }

    fn read_results(&mut self) -> Result<Results, String> {
        let length = u16::try_from(4 * RESULT_WORDS).map_err(|error| error.to_string())?;
        if self.command(READ_RAM, RESULTS_START, length)? != 1 {
            return Err("it did not send its results".to_owned());
        }
        Results::parse(&self.sent).ok_or_else(|| "its results have another layout".to_owned())
    }

    fn check_refusals(&mut self) -> Result<(), String> {
        let end = RESULTS_START + 4 * low_word(RESULT_WORDS as u64);
        for (address, length) in [
            (RESULTS_START - 1, 4),
            (RESULTS_START, 0),
            (end - 1, 2),
            (end, 1),
            (u32::MAX, u16::MAX),
            (0, 4),
            (IMAGE_END, 4),
        ] {
            self.expect_refusal(READ_RAM, address, length)
                .map_err(|reason| format!("{length} bytes at {address:#010x}: {reason}"))?;
        }
        for opcode in (0..=u16::MAX).filter(|opcode| *opcode != READ_RAM) {
            let index = usize::from(opcode.wrapping_sub(FIRST_COMMAND));
            if index >= CASES.len() {
                self.expect_refusal(opcode, RESULTS_START, 16)
                    .map_err(|reason| format!("the command {opcode:#06x}: {reason}"))?;
            }
        }
        Ok(())
    }
}

/// Rejects a program whose sample of known length does not take that long, because the
/// report names the difference on a unit.
fn check_known_cycles(calibrated: &Results) -> Result<(), RamTimingError> {
    let measurements = calibrated.measurements();
    let empty = measurements[0].cycles.median;
    for (case, measurement) in CASES.iter().zip(measurements) {
        let cycles = measurement.cycles.median.saturating_sub(empty);
        if case.name == "known-cycles" && cycles.abs_diff(KNOWN_CYCLES) > KNOWN_TOLERANCE {
            return Err(RamTimingError {
                case: case.name.to_owned(),
                reason: format!("it takes {cycles} cycles, expected {KNOWN_CYCLES}"),
            });
        }
    }
    Ok(())
}

/// What one run of all commands showed.
struct Run {
    results: Results,
    longest: CommandCycles,
    longest_of_load: CommandCycles,
    total: u64,
    stack: u32,
    executed: Vec<u32>,
}

fn run(image: &[u8], clocks: Clocks) -> Result<Run, RamTimingError> {
    let named = |case: &str| {
        let case = format!("{case} with {clocks:?} clocks");
        move |reason| RamTimingError { case, reason }
    };
    let mut rom = Rom::new(image, clocks).map_err(named("the image"))?;
    let top = rom.lowest_stack;
    rom.install().map_err(named("the start"))?;
    if clocks == Clocks::Estimate(Estimate::Lowest) {
        rom.check_refusals().map_err(named("a refusal"))?;
    }
    let commands = || CASES.iter().zip(FIRST_COMMAND..);
    let start = rom.memory.now(Estimate::Highest);
    for (case, opcode) in commands() {
        rom.run_case(case, opcode).map_err(named(case.name))?;
    }
    let total = rom.memory.now(Estimate::Highest) - start;
    let results = rom.read_results().map_err(named("the results"))?;
    let others = commands().filter(|(case, _)| case.work != Work::Calibration);
    for (case, opcode) in others.clone().filter(|(case, _)| case.commands() == 1) {
        rom.run_case(case, opcode).map_err(named(case.name))?;
    }
    rom.interrupt_loads()
        .map_err(named("an interrupted load"))?;
    let again = rom.read_results().map_err(named("the results"))?;
    let digests = |results: &Results| results.measurements().map(|case| case.digest);
    if digests(&again) != digests(&results) {
        return Err(named("a second run")("it gave another output".to_owned()));
    }
    let used = top - rom.lowest_stack;
    if used > STACK_BYTES - STACK_RESERVE {
        return Err(named("the stack")(format!("it used {used} bytes")));
    }
    Ok(Run {
        results,
        longest: rom.longest,
        longest_of_load: rom.longest_of_load,
        total,
        stack: used,
        executed: rom.memory.meter.executed().collect(),
    })
}

/// Calls the timing program `image` as the mask ROM does in download mode, sends it
/// every command, and returns what it reports.
///
/// The program may read and write its own data, its results, its stack, the answer,
/// and the place of the handler. It may read its own code, the parameters, and the
/// command block. Among the registers it may use the three of TIMER4, the cycle
/// counter, and the one that enables it. Any other access is an error, and so is a
/// register that differs after a command.
///
/// The program has no input but the command and the clocks, so a unit takes the path
/// of this run. The checks show nothing about the real ROM.
///
/// # Errors
///
/// Returns a [`RamTimingError`] that names the first case that went wrong.
pub fn check_ram_timing(image: &[u8]) -> Result<RamTimingCheck, RamTimingError> {
    let clocks = [
        Clocks::Estimate(Estimate::Lowest),
        Clocks::Estimate(Estimate::Highest),
        Clocks::Estimate(Estimate::Calibrated),
        Clocks::Stopped,
        Clocks::Taken,
    ];
    let runs = std::thread::scope(|scope| {
        clocks
            .map(|clocks| scope.spawn(move || run(image, clocks)))
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
    });
    let mut longest = CommandCycles::default();
    let mut longest_of_load = CommandCycles::default();
    let mut total = 0;
    let mut stack = 0;
    let mut executed = HashSet::new();
    for run in &runs {
        let run = run.as_ref().map_err(Clone::clone)?;
        longest = longest.or_longer(run.longest);
        longest_of_load = longest_of_load.or_longer(run.longest_of_load);
        total = total.max(run.total);
        stack = stack.max(run.stack);
        executed.extend(&run.executed);
    }
    let [low, high, calibrated, stopped, taken] = runs;
    let estimates = [low?.results, high?.results, calibrated?.results];
    let (stopped, taken) = (stopped?.results, taken?.results);
    check_known_cycles(&estimates[2])?;
    for (case, (estimate, others)) in CASES.iter().zip(
        estimates[0]
            .measurements()
            .iter()
            .zip(stopped.measurements().iter().zip(taken.measurements())),
    ) {
        let (stopped, taken) = others;
        let is_expected = estimate.cycles.smallest > 0
            && estimate.is_timer_free
            && stopped.cycles.sum == 0
            && !taken.is_timer_free
            && taken.ticks.sum == 0
            && [stopped.digest, taken.digest] == [estimate.digest; 2];
        if !is_expected {
            return Err(RamTimingError {
                case: case.name.to_owned(),
                reason: "its results do not follow the clocks".to_owned(),
            });
        }
    }
    let mut executed: Vec<u32> = executed.into_iter().collect();
    executed.sort_unstable();
    Ok(RamTimingCheck {
        estimates,
        longest,
        longest_of_load,
        total,
        stack,
        executed,
    })
}
