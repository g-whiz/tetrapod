//! An estimate of the processor cycles that an image needs.

use core::{
    hash::{BuildHasherDefault, Hasher},
    iter::{self, zip},
};
use std::collections::{HashMap, HashSet};

use fm1_isa::pi32v2_table::{Kind, decode};

/// The cost of a class in tenths of a cycle: the lowest and the highest figure of
/// the sources, the calibrated one, and the one of the model of the chip.
///
/// The calibrated figure is the one that single instructions gave on an FM-1, with
/// code and data in RAM at 48 MHz. It is that of pi32v2-isa where nothing was
/// measured, because the measured ones agree with that source, except for branches
/// and the wait after a load.
///
/// The figure of the model is the calibrated one, except where small cases gave another
/// one on an FM-1 at 320 MHz with their code in the cache.
type Costs = [u64; Figure::ALL.len()];

/// The place of each figure in [`Costs`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Figure {
    Low,
    High,
    Calibrated,
    Chip,
}

impl Figure {
    const ALL: [Self; 4] = [Self::Low, Self::High, Self::Calibrated, Self::Chip];

    const fn of(self, costs: Costs) -> u64 {
        costs[self as usize]
    }
}

const TENTHS: u64 = 10;

/// What a condition costs besides on the chip when it holds, so that the instructions that
/// depend on it run, in tenths of a cycle.
const CONDITION_MET: u64 = 20;

/// The same for a comparison of `f32`.
const FLOAT_CONDITION_MET: u64 = 10;

/// What a jump costs besides on the chip when it goes to an instruction of more than
/// 2 bytes that does not start at a multiple of 4, in tenths of a cycle.
const JUMP_TO_SPLIT_WORD: u64 = 10;

/// How long the RAM of the chip takes for a store, and how much of that can still be open
/// when the next instruction starts, in tenths of a cycle.
const STORE_TIME: u64 = 15;
const OPEN_STORES: u64 = 10;

/// The bytes that a miss of the instruction cache fetches.
const CACHE_LINE: u32 = 64;

macro_rules! classes {
    ($($(#[$doc:meta])* $class:ident = $costs:expr,)+) => {
        /// The kinds of instructions whose costs differ.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Class {
            $($(#[$doc])* $class,)+
        }

        const COSTS: &[Costs] = &[$($costs,)+];
    };
}

classes! {
    Simple = [10, 10, 10, 10],
    /// Marked to run at the same time as the load or store that follows.
    Parallel = [0, 10, 0, 0],
    /// What a marked instruction costs besides, if neither follows.
    Unpaired = [10, 0, 10, 10],
    LongConstant = [15, 16, 15, 15],
    Load = [19, 20, 20, 20],
    LoadPair = [38, 40, 40, 40],
    Store = [15, 21, 20, 10],
    StorePair = [30, 42, 40, 40],
    /// A load and a store in one instruction.
    Modify = [35, 41, 40, 25],
    Multiply = [20, 29, 20, 20],
    WideMultiply = [20, 48, 20, 20],
    Divide = [100, 101, 100, 190],
    /// An addition, a subtraction, or a multiplication of `f32`.
    Float = [20, 21, 20, 20],
    /// A conversion, a minimum, or a maximum of `f32`.
    FloatOther = [10, 17, 10, 10],
    FloatMultiplyAdd = [40, 40, 40, 40],
    FloatDivide = [40, 40, 40, 40],
    /// A condition for the next instructions, without a jump.
    Predicate = [10, 20, 10, 10],
    NotTaken = [10, 13, 10, 10],
    /// The low figure is what a loop pays for each pass, with its counter.
    TakenBackward = [63, 100, 60, 60],
    TakenForward = [75, 100, 90, 90],
    Goto = [71, 78, 75, 82],
    Call = [75, 75, 75, 82],
    /// The jump of a return.
    Return = [75, 75, 75, 82],
    /// A push or a pop without its registers.
    Stack = [15, 19, 15, 15],
    StackRegister = [15, 15, 15, 15],
}

/// When a result can be used: this many cycles after the end of its instruction
/// as a value, and as a part of an address.
type Delays = [u8; 2];

/// A set of the 16 registers with a time in a [`Timeline`], one bit for each.
#[derive(Clone, Copy, Debug, Default)]
struct Registers(u16);

impl Registers {
    /// Adds the registers with these numbers, and leaves out those without a time.
    fn extend(&mut self, numbers: &[usize]) {
        for number in numbers.iter().filter(|number| **number < 16) {
            self.0 |= 1 << number;
        }
    }

    fn numbers(self) -> impl Iterator<Item = usize> {
        let mut left = self.0;
        iter::from_fn(move || {
            let number = left.trailing_zeros();
            left &= left.wrapping_sub(1);
            (number < u16::BITS).then_some(number as usize)
        })
    }
}

/// What one instruction does, as far as its cost depends on it.
#[derive(Clone, Copy, Debug)]
struct Instruction {
    length: u8,
    kind: InstructionKind,
    stacked: u8,
    values: Registers,
    addresses: Registers,
    results: Registers,
    delays: Delays,
    /// What it takes by the figure of the chip without a jump, with one back, and with one
    /// forward.
    chip: [u16; 3],
    /// Whether a load or a store that follows runs at the same time.
    is_paired: bool,
    is_float_condition: bool,
}

#[derive(Clone, Copy, Debug)]
enum InstructionKind {
    Plain(Class),
    Branch,
    Goto,
    Call,
    Return,
    Push,
    Pop,
}

impl InstructionKind {
    const fn accesses_memory(self) -> bool {
        matches!(
            self,
            Self::Plain(Class::Load | Class::LoadPair | Class::Store | Class::StorePair)
                | Self::Push
                | Self::Pop
        )
    }

    const fn is_store(self) -> bool {
        matches!(self, Self::Plain(Class::Store | Class::StorePair))
    }
}

impl Instruction {
    /// Decodes the instruction at the start of `window`.
    fn decode(window: u64) -> Option<Self> {
        let form = decode(window)?;
        let name = form.entry.name.trim_start_matches("pi:");
        let (kind, delays) = classify(name, form.entry.group)?;
        let mut instruction = Self {
            length: form.entry.len,
            kind,
            stacked: 0,
            values: Registers::default(),
            addresses: Registers::default(),
            results: Registers::default(),
            delays,
            chip: [0; 3],
            is_paired: name.strip_suffix(".p").is_some()
                && matches!(
                    kind,
                    InstructionKind::Plain(
                        Class::Parallel
                            | Class::Float
                            | Class::FloatOther
                            | Class::FloatMultiplyAdd
                            | Class::WideMultiply
                    )
                ),
            is_float_condition: name.starts_with("iff"),
        };
        if name.contains("rets") || name.contains("pc") {
            instruction.stacked += 1;
        }
        let syntax = form.entry.syntax;
        let assignment = assignment(syntax);
        for field in form.fields {
            let raw = field.raw(window);
            let number = usize::try_from(field.value(window)).unwrap_or(0);
            let registers = match field.kind {
                Kind::Gpr | Kind::GprLo | Kind::GprHi => vec![number],
                Kind::Pair => vec![number, number + 1],
                Kind::PairRegs => {
                    let pair = number >> 2 << 1;
                    vec![pair + (number >> 1 & 1), pair + (number & 1)]
                }
                Kind::Rmask | Kind::Srmask => {
                    instruction.stacked += u8::try_from(raw.count_ones()).unwrap_or(u8::MAX);
                    continue;
                }
                Kind::Rlist4 => {
                    let count = raw.max(3) - raw.min(4) + 1;
                    instruction.stacked += u8::try_from(count).unwrap_or(u8::MAX);
                    continue;
                }
                Kind::Bit
                | Kind::Invbit
                | Kind::Modimm
                | Kind::Enum
                | Kind::Uimm
                | Kind::Simm
                | Kind::Sr => continue,
            };
            let mark = format!("{{{}}}", char::from(field.name));
            let Some(place) = syntax.find(&mark) else {
                continue;
            };
            let before = &syntax[..place];
            if before.matches('[').count() > before.matches(']').count() {
                instruction.addresses.extend(&registers);
                continue;
            }
            let is_result = assignment.is_some_and(|(end, _)| place < end);
            if is_result {
                instruction.results.extend(&registers);
            }
            if !is_result || assignment.is_some_and(|(_, reads)| reads) {
                instruction.values.extend(&registers);
            }
        }
        let jumps = [None, Some(Direction::Backward), Some(Direction::Forward)];
        instruction.chip = jumps.map(|jump| {
            let costs = Cost::default().charge_instruction(&instruction, jump);
            u16::try_from(Figure::Chip.of(costs)).unwrap_or(u16::MAX)
        });
        Some(instruction)
    }
}

/// Finds the end of what an instruction assigns to, and whether it reads that
/// too.
fn assignment(syntax: &str) -> Option<(usize, bool)> {
    if syntax.starts_with("if") {
        return None;
    }
    let mut depth = 0_i32;
    for (place, character) in syntax.char_indices() {
        match character {
            '[' => depth += 1,
            ']' => depth -= 1,
            '=' if depth == 0 => return Some((place, !syntax[..place].ends_with(' '))),
            _ => {}
        }
    }
    None
}

/// Returns `None` for an instruction whose cost no source gives.
fn classify(name: &str, group: &str) -> Option<(InstructionKind, Delays)> {
    let Some(name) = name.strip_suffix(".p") else {
        return classify_alone(name, group);
    };
    match classify_alone(name, group)? {
        (InstructionKind::Plain(Class::Simple), delays) => {
            Some((InstructionKind::Plain(Class::Parallel), delays))
        }
        other => Some(other),
    }
}

fn classify_alone(name: &str, group: &str) -> Option<(InstructionKind, Delays)> {
    use InstructionKind::{Branch, Call, Goto, Plain, Pop, Push, Return};
    let head = name.split('.').next().unwrap_or(name);
    let is_pair = name.starts_with("ld.d") || name.starts_with("st.d");
    let class = match head {
        "ld" if is_pair => (Plain(Class::LoadPair), [1, 3]),
        "ld" => (Plain(Class::Load), [1, 3]),
        "st" if is_pair => (Plain(Class::StorePair), [0, 0]),
        "st" => (Plain(Class::Store), [0, 0]),
        "rmw" => (Plain(Class::Modify), [0, 0]),
        "add" | "sub" | "mul" if name.contains(".f.") => (Plain(Class::Float), [0, 0]),
        "madd" | "msub" if name.contains(".f.") => (Plain(Class::FloatMultiplyAdd), [0, 0]),
        "div" if name.contains(".f.") => (Plain(Class::FloatDivide), [0, 0]),
        "ftoi" | "ftou" | "itof" | "utof" | "ftof" | "fmin" | "fmax" => {
            (Plain(Class::FloatOther), [0, 0])
        }
        "mul" | "madd" | "msub" if name.contains(".mem") => return None,
        "mul" | "madd" | "msub" if name.ends_with("prr") => (Plain(Class::WideMultiply), [0, 0]),
        "mul" | "madd" | "msub" => (Plain(Class::Multiply), [1, 3]),
        "div" => (Plain(Class::Divide), [0, 0]),
        "smax" | "smin" | "umax" | "umin" | "abs" | "sat16" => (Plain(Class::Simple), [1, 2]),
        "call" | "callns" => (Call, [0, 0]),
        "goto" | "tbb" | "tbh" => (Goto, [0, 0]),
        "rts" | "rti" | "rte" | "rtx" => (Return, [0, 0]),
        "push" | "stm" => (Push, [0, 0]),
        "pop" | "ldm" => (Pop, [0, 0]),
        "li" if name.contains("u32") => (Plain(Class::LongConstant), [0, 2]),
        "dbnz" => (Branch, [0, 0]),
        _ if group == "branches" && head.starts_with("if") => (Plain(Class::Predicate), [0, 0]),
        _ if group == "branches" && head.starts_with('b') => (Branch, [0, 0]),
        _ if SIMPLE.contains(&head) => (Plain(Class::Simple), [0, 2]),
        _ => return None,
    };
    Some(class)
}

/// The names of what the sources call integer arithmetic, moves, and shifts, and of the
/// control instructions that an image runs outside its audio code.
const SIMPLE: [&str; 46] = [
    "add", "addc", "sub", "subc", "rsub", "mov", "cc", "not", "and", "or", "xor", "bic", "xchg",
    "li", "lsl", "lsr", "asr", "ror", "cycc", "shiftr", "shl3", "cls", "clz", "ext", "sextra",
    "uextra", "insert", "popcnt", "rev8", "rev16", "revs", "sgn", "negs", "cmp", "fcmp", "nop",
    "csync", "ssync", "cli", "sti", "idle", "rep", "btbclr", "lockset", "lockclr", "testset",
];

/// The work between two moments of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    instructions: u64,
    classes: [u64; COSTS.len()],
    waits: u64,
    calibrated_waits: u64,
    /// The time in which two paired instructions run at once.
    shared: Costs,
}

impl Cost {
    /// Returns the number of executed instructions.
    #[must_use]
    pub const fn instructions(&self) -> u64 {
        self.instructions
    }

    /// Returns the lowest and the highest estimate in cycles.
    ///
    /// Both hold what the instructions take from RAM, and the waits for results
    /// that the next instructions use. Misses of the caches and the work of the
    /// other core are not in them.
    #[must_use]
    pub fn cycles(&self) -> [u64; 2] {
        [Figure::Low, Figure::High].map(|figure| self.sum(figure, self.waits))
    }

    /// Returns the calibrated estimate in cycles, which leaves out the same as
    /// [`cycles`](Self::cycles).
    ///
    /// It uses what single instructions cost on an FM-1 where that was measured. It
    /// can lie outside the other two, because an instruction that follows a load can
    /// use the loaded value without the wait that the sources give.
    #[must_use]
    pub fn calibrated_cycles(&self) -> u64 {
        self.sum(Figure::Calibrated, self.calibrated_waits)
    }

    fn sum(&self, figure: Figure, waits: u64) -> u64 {
        let sum: u64 = zip(self.classes, COSTS)
            .map(|(count, costs)| count * figure.of(*costs))
            .sum();
        (sum + waits - figure.of(self.shared)) / TENTHS
    }

    /// Returns the cycles of the lowest estimate that jumps take: branches, calls,
    /// and returns, with the registers that they save.
    #[must_use]
    pub fn jump_cycles(&self) -> u64 {
        let classes = [
            Class::TakenBackward,
            Class::TakenForward,
            Class::Goto,
            Class::Call,
            Class::Return,
            Class::Stack,
            Class::StackRegister,
        ];
        let sum: u64 = classes
            .into_iter()
            .map(|class| self.count(class) * Figure::Low.of(COSTS[class as usize]))
            .sum();
        sum / TENTHS
    }

    /// Returns the cycles that instructions wait for the results of others, by the
    /// lowest estimate.
    #[must_use]
    pub const fn waits(&self) -> u64 {
        self.waits / TENTHS
    }

    /// Returns the number of calls.
    #[must_use]
    pub const fn calls(&self) -> u64 {
        self.count(Class::Call)
    }

    /// Returns the number of conditional branches that were taken.
    #[must_use]
    pub const fn taken_branches(&self) -> u64 {
        self.count(Class::TakenBackward) + self.count(Class::TakenForward)
    }

    const fn count(&self, class: Class) -> u64 {
        self.classes[class as usize]
    }

    /// Adds the work of `other`.
    pub fn add(&mut self, other: &Self) {
        self.instructions += other.instructions;
        self.waits += other.waits;
        self.calibrated_waits += other.calibrated_waits;
        self.shared = sum(self.shared, other.shared);
        for (sum, count) in self.classes.iter_mut().zip(other.classes) {
            *sum += count;
        }
    }

    fn charge(&mut self, class: Class, count: u64) -> Costs {
        self.classes[class as usize] += count;
        COSTS[class as usize].map(|cost| count * cost)
    }

    /// Counts an instruction, and returns what it takes alone.
    #[inline]
    fn charge_instruction(&mut self, instruction: &Instruction, jump: Option<Direction>) -> Costs {
        let class = match instruction.kind {
            InstructionKind::Plain(class) => class,
            InstructionKind::Push | InstructionKind::Pop => {
                let registers = self.charge(Class::StackRegister, instruction.stacked.into());
                let costs = sum(self.charge(Class::Stack, 1), registers);
                return match jump {
                    Some(_) => sum(costs, self.charge(Class::Return, 1)),
                    None => costs,
                };
            }
            InstructionKind::Branch => match jump {
                None => Class::NotTaken,
                Some(Direction::Backward) => Class::TakenBackward,
                Some(Direction::Forward) => Class::TakenForward,
            },
            InstructionKind::Goto => Class::Goto,
            InstructionKind::Call => Class::Call,
            InstructionKind::Return => Class::Return,
        };
        self.charge(class, 1)
    }

    /// Counts what the instruction before another one changes.
    #[inline]
    fn charge_pairing(&mut self, pairing: Pairing) {
        match pairing {
            Pairing::Alone => {}
            Pairing::Unpaired => self.classes[Class::Unpaired as usize] += 1,
            Pairing::Paired(..) => {
                let shared = Figure::ALL.map(|figure| pairing.shared(figure));
                self.shared = sum(self.shared, shared);
            }
        }
    }
}

/// Where an instruction jumped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Backward,
    Forward,
}

fn sum(costs: Costs, others: Costs) -> Costs {
    Figure::ALL.map(|figure| figure.of(costs) + figure.of(others))
}

/// What an instruction has to do with the one before it, if that one was marked to run at the
/// same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pairing {
    /// The one before it changes nothing.
    Alone,
    /// The one before it could not run at the same time, which costs its time after all.
    Unpaired,
    /// Instructions of these two classes run at once, the marked one first.
    Paired(Class, Class),
}

impl Pairing {
    /// Returns the pairing of an instruction after a marked one of the class `marked`, if there
    /// was one.
    #[inline]
    const fn of(marked: Option<Class>, kind: InstructionKind) -> Self {
        match (marked, kind) {
            (Some(Class::Parallel), _) if !kind.accesses_memory() => Self::Unpaired,
            (None | Some(Class::Parallel), _) => Self::Alone,
            (Some(first), InstructionKind::Plain(second)) => Self::Paired(first, second),
            (Some(_), _) => Self::Alone,
        }
    }

    /// Returns what an instruction takes by `figure` that takes `alone` without the one before
    /// it.
    #[inline]
    fn cost(self, figure: Figure, alone: u64) -> u64 {
        match self {
            Self::Alone => alone,
            Self::Unpaired => alone + figure.of(COSTS[Class::Unpaired as usize]),
            Self::Paired(..) => alone - self.shared(figure),
        }
    }

    /// Returns the time in which both instructions run at once, which is that of the shorter
    /// one. The sources tell nothing of a product of 64 bits beside an access to the RAM, so only
    /// the figure of the chip has a time for this pair.
    fn shared(self, figure: Figure) -> u64 {
        let Self::Paired(first, second @ (Class::Load | Class::Store)) = self else {
            return 0;
        };
        if first == Class::WideMultiply && figure != Figure::Chip {
            return 0;
        }
        let [first, second] = [first, second].map(|class| figure.of(COSTS[class as usize]));
        first.min(second)
    }
}

/// When each register can be used, by one of the figures.
#[derive(Debug, Default)]
struct Timeline {
    now: u64,
    ready: [[u64; 2]; 16],
    /// No register is ready later than this, so most instructions need not look at them.
    latest: u64,
}

impl Timeline {
    /// Waits until `instruction` can use what it reads, and returns that wait.
    #[inline]
    fn wait(&mut self, instruction: &Instruction) -> u64 {
        if self.latest <= self.now {
            return 0;
        }
        let mut start = self.now;
        for register in instruction.values.numbers() {
            start = start.max(self.ready[register][0]);
        }
        for register in instruction.addresses.numbers() {
            start = start.max(self.ready[register][1]);
        }
        let wait = start - self.now;
        self.now = start;
        wait
    }

    #[inline]
    fn finish(&mut self, taken: u64, instruction: &Instruction, delays: Delays) {
        self.now += taken;
        let [value, address] = delays;
        let latest = self.now + u64::from(value.max(address)) * TENTHS;
        if latest == self.now && self.latest <= self.now {
            return;
        }
        self.latest = self.latest.max(latest);
        for register in instruction.results.numbers() {
            self.ready[register] = delays.map(|delay| self.now + u64::from(delay) * TENTHS);
        }
    }
}

/// The [`Timeline`] by the figure of the chip, with what depends on the order of the
/// instructions there.
#[derive(Debug, Default)]
struct ChipTimeline {
    timeline: Timeline,
    /// Whether the last instruction jumped.
    has_jumped: bool,
    /// When the RAM has taken all stores.
    stored: u64,
}

impl ChipTimeline {
    /// Waits until the instruction at `address` can start.
    fn start(&mut self, instruction: &Instruction, address: u32) {
        if !matches!(instruction.kind, InstructionKind::Plain(Class::Parallel)) {
            self.timeline.wait(instruction);
        }
        if self.has_jumped && !address.is_multiple_of(4) && instruction.length > 2 {
            self.timeline.now += JUMP_TO_SPLIT_WORD;
        }
    }

    fn finish(&mut self, mut taken: u64, instruction: &Instruction, jumps: bool) {
        let start = self.timeline.now;
        let mut delays = instruction.delays;
        match instruction.kind {
            InstructionKind::Plain(Class::Predicate) if !jumps => {
                taken += if instruction.is_float_condition {
                    FLOAT_CONDITION_MET
                } else {
                    CONDITION_MET
                };
            }
            InstructionKind::Plain(Class::WideMultiply) => delays = [1, 3],
            _ => {}
        }
        self.has_jumped = jumps && !matches!(instruction.kind, InstructionKind::Plain(_));
        self.timeline.finish(taken, instruction, delays);
        if instruction.kind.is_store() {
            self.stored = self.stored.max(start) + STORE_TIME;
            let earliest = self.stored.saturating_sub(OPEN_STORES);
            self.timeline.now = self.timeline.now.max(earliest);
        }
    }
}

/// The instructions that a run has come to, each decoded once.
#[derive(Debug)]
struct Program {
    instructions: HashMap<u32, Instruction, BuildHasherDefault<AddressHasher>>,
    /// A part of `instructions`: the last one, with its address, for each value of the lower bits
    /// of an address.
    recent: Vec<Option<(u32, Instruction)>>,
}

impl Default for Program {
    fn default() -> Self {
        Self {
            instructions: HashMap::default(),
            recent: vec![None; Self::RECENT],
        }
    }
}

impl Program {
    const RECENT: usize = 1 << 16;

    /// Returns the instruction at `address`, for which `read` gives the bytes if it is new.
    #[inline]
    fn at(&mut self, address: u32, read: impl FnOnce() -> u64) -> Result<Instruction, String> {
        let recent = (address / 2) as usize % Self::RECENT;
        if let Some((known, instruction)) = self.recent[recent]
            && known == address
        {
            return Ok(instruction);
        }
        let instruction = self.find(address, read)?;
        self.recent[recent] = Some((address, instruction));
        Ok(instruction)
    }

    #[cold]
    fn find(&mut self, address: u32, read: impl FnOnce() -> u64) -> Result<Instruction, String> {
        if let Some(instruction) = self.instructions.get(&address) {
            return Ok(*instruction);
        }
        let instruction = Instruction::decode(read())
            .ok_or_else(|| format!("no instruction of known cost at {address:#010x}"))?;
        self.instructions.insert(address, instruction);
        Ok(instruction)
    }
}

/// Spreads the addresses of the instructions of one image, which an attacker does not choose.
#[derive(Debug, Default)]
struct AddressHasher(u64);

impl Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u32((*byte).into());
        }
    }

    fn write_u32(&mut self, number: u32) {
        self.0 = (self.0 ^ u64::from(number)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// An instruction that ran, with what its cost depends on besides.
struct Executed {
    instruction: Instruction,
    jump: Option<Direction>,
    pairing: Pairing,
}

/// Adds up the time of the instructions of a run by the model of the chip alone.
#[derive(Debug, Default)]
pub(crate) struct ChipMeter {
    program: Program,
    chip: ChipTimeline,
    /// The class of the last instruction, if it was marked to run at the same time as the next.
    marked: Option<Class>,
    /// The first address after the last instruction.
    end: u32,
}

impl ChipMeter {
    /// Adds an instruction as [`Meter::add`] does.
    #[inline]
    pub(crate) fn add(
        &mut self,
        address: u32,
        next: u32,
        read: impl FnOnce() -> u64,
    ) -> Result<(), String> {
        self.execute(address, next, read).map(|_| ())
    }

    #[inline]
    fn execute(
        &mut self,
        address: u32,
        next: u32,
        read: impl FnOnce() -> u64,
    ) -> Result<Executed, String> {
        let instruction = self.program.at(address, read)?;
        self.end = address + u32::from(instruction.length);
        let jump = (next != self.end).then_some(if next <= address {
            Direction::Backward
        } else {
            Direction::Forward
        });
        let pairing = Pairing::of(self.marked, instruction.kind);
        self.marked = match instruction.kind {
            InstructionKind::Plain(class) if instruction.is_paired => Some(class),
            _ => None,
        };
        let alone = u64::from(match (jump, instruction.chip) {
            (None, [cost, _, _])
            | (Some(Direction::Backward), [_, cost, _])
            | (Some(Direction::Forward), [_, _, cost]) => cost,
        });
        let taken = pairing.cost(Figure::Chip, alone);
        self.chip.start(&instruction, address);
        self.chip.finish(taken, &instruction, jump.is_some());
        Ok(Executed {
            instruction,
            jump,
            pairing,
        })
    }

    /// Returns the time of the instructions since the start in tenths of a cycle.
    pub(crate) const fn tenths(&self) -> u64 {
        self.chip.timeline.now
    }

    /// Returns the first address after the last instruction.
    pub(crate) const fn end(&self) -> u32 {
        self.end
    }
}

/// Adds up the cost of the instructions of a run in their order.
///
/// ```
/// use vave_emulator_runner::Meter;
///
/// let mut meter = Meter::default();
/// // `r1 = [r0+0]`, and `r1 += r1`, which waits for the loaded value.
/// meter.add(0x0200_0120, 0x0200_0122, || 0x6001)?;
/// meter.add(0x0200_0122, 0x0200_0124, || 0x1811)?;
/// assert_eq!(meter.take().waits(), 1);
/// # Ok::<(), String>(())
/// ```
#[derive(Debug, Default)]
pub struct Meter {
    cost: Cost,
    published: Timeline,
    calibrated: Timeline,
    chip: ChipMeter,
    code_lines: HashSet<u32, BuildHasherDefault<AddressHasher>>,
    last_line: Option<u32>,
}

impl Meter {
    /// Adds the instruction at `address`, after which the run went on at `next`.
    ///
    /// `read` gives the 6 bytes at `address`, the first one lowest. It is called
    /// only for an address that is new.
    ///
    /// # Errors
    ///
    /// Returns a description of an instruction that the table does not hold, or whose cost
    /// no source gives.
    pub fn add(
        &mut self,
        address: u32,
        next: u32,
        read: impl FnOnce() -> u64,
    ) -> Result<(), String> {
        let Executed {
            instruction,
            jump,
            pairing,
        } = self.chip.execute(address, next, read)?;
        let instruction = &instruction;
        let last_line = (self.chip.end - 1) / CACHE_LINE;
        if self.last_line != Some(address / CACHE_LINE) || last_line != address / CACHE_LINE {
            self.code_lines.extend(address / CACHE_LINE..=last_line);
            self.last_line = Some(last_line);
        }
        self.cost.waits += self.published.wait(instruction);
        self.cost.calibrated_waits += self.calibrated.wait(instruction);
        self.cost.instructions += 1;
        let alone = self.cost.charge_instruction(instruction, jump);
        self.cost.charge_pairing(pairing);
        let taken = |figure: Figure| pairing.cost(figure, figure.of(alone));
        let delays = instruction.delays;
        self.published
            .finish(taken(Figure::Low), instruction, delays);
        let calibrated_delays = match instruction.kind {
            InstructionKind::Plain(Class::Load | Class::LoadPair) => [0, delays[1]],
            InstructionKind::Plain(_)
            | InstructionKind::Branch
            | InstructionKind::Goto
            | InstructionKind::Call
            | InstructionKind::Return
            | InstructionKind::Push
            | InstructionKind::Pop => delays,
        };
        self.calibrated
            .finish(taken(Figure::Calibrated), instruction, calibrated_delays);
        Ok(())
    }

    /// Returns the cost since the last call.
    pub fn take(&mut self) -> Cost {
        core::mem::take(&mut self.cost)
    }

    /// Returns the address of each instruction that ran, in no order.
    pub(crate) fn executed(&self) -> impl Iterator<Item = u32> {
        self.chip.program.instructions.keys().copied()
    }

    /// Returns the number of cache lines of 64 bytes from which instructions ran
    /// since the start or the last [`forget_code_lines`](Self::forget_code_lines).
    #[must_use]
    pub fn code_lines(&self) -> usize {
        self.code_lines.len()
    }

    /// Starts the count of the cache lines again.
    pub fn forget_code_lines(&mut self) {
        self.code_lines.clear();
        self.last_line = None;
    }
}

#[cfg(test)]
mod tests {
    use super::Meter;

    /// Returns what a pass of a loop takes on the chip, in tenths of a cycle.
    ///
    /// `code` holds the instructions, of which the last one jumps to the first one.
    fn pass(start: u32, code: &[Code]) -> u64 {
        const PASSES: u64 = 10;
        let mut meter = Meter::default();
        let mut before = 0;
        for run in 0..=PASSES {
            let mut address = start;
            for (place, (window, length)) in code.iter().enumerate() {
                let is_last = place + 1 == code.len();
                let next = if is_last { start } else { address + length };
                meter.add(address, next, || *window).unwrap();
                address = next;
            }
            if run == 0 {
                before = meter.chip.tenths();
            }
        }
        (meter.chip.tenths() - before) / PASSES
    }

    /// An instruction with its length in bytes.
    type Code = (u64, u32);

    /// `r6 = [r5+0]`
    const LOAD: Code = (0x6056, 2);
    /// `r3 ^= r6`
    const OPERATION: Code = (0x196b, 2);
    /// `r3 ^= r6  #`
    const MARKED_OPERATION: Code = (0xd96b, 2);
    /// `[r5+0] = r2`
    const STORE: Code = (0x60d2, 2);
    /// `if (--r1 != 0) goto`
    const JUMP: Code = (0xfffc_ea01, 4);

    #[test]
    fn a_jump_to_a_split_word_takes_one_cycle_more() {
        /// `r0 = r2 + r0 (f)`
        const ADDITION: Code = (0x0020_e53f, 4);
        assert_eq!(pass(0x100, &[ADDITION, JUMP]), 80);
        assert_eq!(pass(0x102, &[ADDITION, JUMP]), 90);
        assert_eq!(pass(0x102, &[OPERATION, JUMP]), 70);
    }

    #[test]
    fn a_marked_operation_beside_a_load_takes_no_time() {
        let marked = [LOAD, MARKED_OPERATION, LOAD, OPERATION, JUMP];
        assert_eq!(pass(0x100, &marked), 20 + 20 + 10 + 10 + 60);
    }

    #[test]
    fn a_marked_operation_that_runs_alone_takes_its_time() {
        assert_eq!(
            pass(0x100, &[MARKED_OPERATION, OPERATION, JUMP]),
            10 + 10 + 60
        );
    }

    #[test]
    fn a_wide_product_beside_a_load_takes_the_time_of_the_longer_one() {
        /// `r7 = [r6+0]`
        const FACTOR: Code = (0x6067, 2);
        /// `r3_r2 += r7 * r7 (u)  #`
        const MARKED_PRODUCT: Code = (0x2770_f1fc, 4);
        /// `r3_r2 += r7 * r7 (u)`
        const PRODUCT: Code = (0x2770_e1fc, 4);
        let sum = [FACTOR, MARKED_PRODUCT, FACTOR, PRODUCT, JUMP];
        assert_eq!(pass(0x100, &sum), 20 + 10 + 20 + 10 + 20 + 60);
    }

    #[test]
    fn stores_in_a_row_wait_for_the_ram() {
        assert_eq!(pass(0x100, &[STORE, JUMP]), 10 + 60);
        assert_eq!(pass(0x100, &[STORE, STORE, JUMP]), 20 + 60);
        let mut eight = [STORE; 9];
        eight[8] = JUMP;
        assert_eq!(pass(0x100, &eight), 110 + 60);
    }

    #[test]
    fn a_condition_of_floats_costs_one_cycle_more_when_it_holds() {
        /// `iff (r0 < r2) {`
        const CONDITION: Code = (0x0280_e990, 4);
        /// `r0 = r2`
        const MOVE: Code = (0x1620, 2);
        assert_eq!(pass(0x100, &[CONDITION, MOVE, JUMP]), 10 + 10 + 10 + 60);
    }
}
