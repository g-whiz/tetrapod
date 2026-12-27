//! The timing program, called as the mask ROM calls a program in download mode.

use core::{error::Error, fmt, iter::zip, ops::Range};
use std::collections::HashSet;

use fm1_core::Cpu;
use vave_ram_timing::{
    CASES, CYCLE_LIMIT, Case, FIRST_COMMAND, IMAGE_START, KNOWN_CASE, KNOWN_CYCLES, READ_RAM,
    RESULT_WORDS, RESULTS_START, Results, TIMER_MHZ, Work,
};

use crate::{
    cost::{Cost, Meter},
    download_mode::{ANSWER_BYTES, Command, ROM_STACK, Rom, Rules, place},
};

const IMAGE_END: u32 = 0x01c7_f000;
/// The place of the two words that say where the data and the stack start.
const BOUNDS: u32 = IMAGE_START + 0xf8;
const STACK_BYTES: u32 = 0x4000;
/// The stack that the program must leave unused in every case.
const STACK_RESERVE: u32 = 0x800;

const SEND: u32 = 0x0010_0000;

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

/// The program with its memory and the registers that it may use.
struct Program {
    image: Vec<u8>,
    code: Range<u32>,
    data: Range<u32>,
    registers: Registers,
    clocks: Clocks,
    meter: Meter,
    total: Cost,
    lowest_stack: u32,
}

impl Program {
    /// Splits `image` into its parts, as the two words near its start name them.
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
        if !(results_end()? < data && data < stack && stack + STACK_BYTES < end) {
            return Err("it names no place for its data and its stack".to_owned());
        }
        let (timer_control, counter_control) = match clocks {
            Clocks::Taken => (0x19, 0x107),
            Clocks::Estimate(_) | Clocks::Stopped => (0x8000, 0x100),
        };
        Ok(Self {
            image: image.to_vec(),
            code: IMAGE_START..data,
            data: data..end,
            registers: Registers {
                timer_control,
                timer_count: 0x1234,
                timer_period: 0x5678,
                counter_control,
            },
            clocks,
            meter: Meter::default(),
            total: Cost::default(),
            lowest_stack: stack + STACK_BYTES,
        })
    }

    fn ram(&self, address: u32, length: usize) -> Option<&[u8]> {
        let place = place(IMAGE_START, self.image.len(), address, length)?;
        self.image.get(place)
    }

    fn window(&self, address: u32) -> u64 {
        let bytes = self.ram(address, 6).unwrap_or_default();
        bytes
            .iter()
            .rev()
            .fold(0, |word, byte| word << 8 | u64::from(*byte))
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
}

impl Rules for Program {
    fn read(&mut self, address: u32, value: &mut [u8]) -> bool {
        if let Some(bytes) = self.ram(address, value.len()) {
            value.copy_from_slice(bytes);
            return true;
        }
        if value.len() == 4
            && let Some(word) = self.read_register(address)
        {
            value.copy_from_slice(&word.to_le_bytes());
            return true;
        }
        false
    }

    fn write(&mut self, address: u32, value: &[u8]) -> bool {
        let results = place(RESULTS_START, 4 * RESULT_WORDS, address, value.len());
        if results.is_some() || self.data.contains(&address) {
            let place = place(IMAGE_START, self.image.len(), address, value.len());
            return place.is_some_and(|place| {
                self.image[place].copy_from_slice(value);
                true
            });
        }
        let word = <[u8; 4]>::try_from(value).map(u32::from_le_bytes);
        match (word, self.register_to_write(address)) {
            (Ok(word), Some(register)) => {
                *register = word;
                true
            }
            _ => false,
        }
    }

    fn image(&self) -> (u32, &[u8]) {
        (IMAGE_START, &self.image)
    }

    fn code(&self) -> Range<u32> {
        self.code.clone()
    }

    fn part(&self, address: u32, length: usize) -> Option<Vec<u8>> {
        place(RESULTS_START, 4 * RESULT_WORDS, address, length)?;
        self.ram(address, length).map(<[u8]>::to_vec)
    }

    fn follow(&mut self, address: u32, cpu: &Cpu) -> Result<(), String> {
        if !ROM_STACK.contains(&cpu.sp) && cpu.sp != ROM_STACK.end {
            self.lowest_stack = self.lowest_stack.min(cpu.sp);
        }
        let window = self.window(address);
        self.meter.add(address, cpu.pc, || window)
    }
}

/// Returns the first address after the results.
fn results_end() -> Result<u32, String> {
    let bytes = u32::try_from(4 * RESULT_WORDS).map_err(|error| error.to_string())?;
    Ok(RESULTS_START + bytes)
}

/// Returns the lower half, as a counter of 32 bits shows it.
const fn low_word(value: u64) -> u32 {
    let [a, b, c, d, ..] = value.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

/// The timing program under the ROM, which times each of its commands.
struct Run {
    rom: Rom<Program>,
    last: CommandCycles,
    longest: CommandCycles,
    longest_of_load: CommandCycles,
}

impl Run {
    fn new(program: Program) -> Self {
        Self {
            rom: Rom::new(program, STEP_LIMIT),
            last: CommandCycles::default(),
            longest: CommandCycles::default(),
            longest_of_load: CommandCycles::default(),
        }
    }

    const fn program(&mut self) -> &mut Program {
        &mut self.rom.memory.rules
    }

    /// Times what `call` does, which must put every register of the chip back.
    fn time<T>(
        &mut self,
        call: impl FnOnce(&mut Rom<Program>) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = self.program().registers;
        let start = self.program().cycles();
        let result = call(&mut self.rom)?;
        if self.program().registers != before {
            return Err("it did not put a register of the chip back".to_owned());
        }
        let end = self.program().cycles();
        let cycles = end.high - start.high;
        self.last = CommandCycles {
            high: cycles,
            calibrated: end.calibrated - start.calibrated,
        };
        self.longest = self.longest.or_longer(self.last);
        if cycles > CYCLE_LIMIT {
            return Err(format!("it took {cycles} cycles, more than {CYCLE_LIMIT}"));
        }
        Ok(result)
    }

    fn command(&mut self, opcode: u16, address: u32, length: u16) -> Result<u32, String> {
        self.time(|rom| rom.command(command(opcode, address, length)))
    }

    fn expect_refusal(&mut self, opcode: u16, address: u32, length: u16) -> Result<(), String> {
        self.time(|rom| rom.expect_refusal(command(opcode, address, length)))
    }

    fn run_case(&mut self, case: &Case, opcode: u16) -> Result<(), String> {
        for command in 1..=case.commands() {
            self.run_command(opcode, case.commands() > 1 && command == 1)
                .map_err(|reason| format!("command {command}: {reason}"))?;
            if case.commands() > 1 {
                self.longest_of_load = self.longest_of_load.or_longer(self.last);
            }
        }
        Ok(())
    }

    /// Sends one command of a case. Only the first command of a load, which sets it up, may
    /// give no sample.
    fn run_command(&mut self, opcode: u16, sets_up: bool) -> Result<(), String> {
        let result = self.command(opcode, u32::MAX, u16::MAX)?;
        let sent = self.rom.parts.concat();
        if result != 1 || sent.len() != usize::from(ANSWER_BYTES) {
            return Err(format!(
                "it returned {result:#x} and sent {} bytes, expected 1 and {ANSWER_BYTES}",
                sent.len()
            ));
        }
        if !is_answer(&sent, opcode, sets_up) {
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
                self.run_command(opcode, true)?;
                self.run_command(opcode, false)?;
                self.run_command(FIRST_COMMAND, false)?;
                self.run_case(case, opcode)?;
                self.run_command(opcode, false)?;
            }
        }
        Ok(())
    }

    fn read_results(&mut self) -> Result<Results, String> {
        let length = u16::try_from(4 * RESULT_WORDS).map_err(|error| error.to_string())?;
        if self.command(READ_RAM, RESULTS_START, length)? != 1 {
            return Err("it did not send its results".to_owned());
        }
        Results::parse(&self.rom.parts.concat())
            .ok_or_else(|| "its results have another layout".to_owned())
    }

    fn check_refusals(&mut self) -> Result<(), String> {
        let end = results_end()?;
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
    let error = |reason| RamTimingError {
        case: KNOWN_CASE.to_owned(),
        reason,
    };
    let known = zip(CASES, measurements).find(|(case, _)| case.name == KNOWN_CASE);
    let (_, measurement) = known.ok_or_else(|| error("no case has this name".to_owned()))?;
    let cycles = measurement.cycles.median.saturating_sub(empty);
    if cycles.abs_diff(KNOWN_CYCLES) > KNOWN_TOLERANCE {
        return Err(error(format!(
            "it takes {cycles} cycles, expected {KNOWN_CYCLES}"
        )));
    }
    Ok(())
}

/// Returns whether `answer` names the command and, unless that only sets a load up, a sample.
fn is_answer(answer: &[u8], opcode: u16, sets_up: bool) -> bool {
    answer.starts_with(&opcode.to_be_bytes()) && (sets_up || answer.get(4..8) != Some(&[0; 4]))
}

fn command(opcode: u16, address: u32, length: u16) -> Command {
    Command {
        opcode,
        address,
        length,
        wanted: if opcode == READ_RAM {
            length
        } else {
            ANSWER_BYTES
        },
    }
}

/// What one run of all commands showed.
struct Findings {
    results: Results,
    longest: CommandCycles,
    longest_of_load: CommandCycles,
    total: u64,
    stack: u32,
    executed: Vec<u32>,
}

fn run(image: &[u8], clocks: Clocks) -> Result<Findings, RamTimingError> {
    let named = |case: &str| {
        let case = format!("{case} with {clocks:?} clocks");
        move |reason| RamTimingError { case, reason }
    };
    let program = Program::new(image, clocks).map_err(named("the image"))?;
    let top = program.lowest_stack;
    let mut run = Run::new(program);
    run.time(|rom| rom.install(SEND))
        .map_err(named("the start"))?;
    if clocks == Clocks::Estimate(Estimate::Lowest) {
        run.check_refusals().map_err(named("a refusal"))?;
    }
    let commands = || CASES.iter().zip(FIRST_COMMAND..);
    let start = run.program().now(Estimate::Highest);
    for (case, opcode) in commands() {
        run.run_case(case, opcode).map_err(named(case.name))?;
    }
    let total = run.program().now(Estimate::Highest) - start;
    let results = run.read_results().map_err(named("the results"))?;
    let others = commands().filter(|(case, _)| case.work != Work::Calibration);
    for (case, opcode) in others.clone().filter(|(case, _)| case.commands() == 1) {
        run.run_case(case, opcode).map_err(named(case.name))?;
    }
    run.interrupt_loads()
        .map_err(named("an interrupted load"))?;
    let again = run.read_results().map_err(named("the results"))?;
    let digests = |results: &Results| results.measurements().map(|case| case.digest);
    if digests(&again) != digests(&results) {
        return Err(named("a second run")("it gave another output".to_owned()));
    }
    let used = top - run.program().lowest_stack;
    if used > STACK_BYTES - STACK_RESERVE {
        return Err(named("the stack")(format!("it used {used} bytes")));
    }
    Ok(Findings {
        results,
        longest: run.longest,
        longest_of_load: run.longest_of_load,
        total,
        stack: used,
        executed: run.program().meter.executed().collect(),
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

#[cfg(test)]
mod tests {
    use super::is_answer;

    #[test]
    fn only_the_command_that_sets_a_load_up_may_give_no_sample() {
        let without = [0xfd, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(is_answer(&without, 0xfd80, true));
        assert!(!is_answer(&without, 0xfd80, false));
        assert!(!is_answer(&without, 0xfd81, true));
        let mut with = without;
        with[7] = 1;
        assert!(is_answer(&with, 0xfd80, false));
    }
}
