//! An estimate of the processor cycles that an image needs.

use core::iter::zip;
use std::collections::{HashMap, HashSet, hash_map::Entry};

use fm1_isa::pi32v2_table::{Kind, decode};

/// The cost of a class in tenths of a cycle: the lowest and the highest figure of
/// the sources.
type Range = [u64; 2];

const TENTHS: u64 = 10;

/// The bytes that a miss of the instruction cache fetches.
const CACHE_LINE: u32 = 64;

macro_rules! classes {
    ($($(#[$doc:meta])* $class:ident = $range:expr,)+) => {
        /// The kinds of instructions whose costs differ.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Class {
            $($(#[$doc])* $class,)+
        }

        const COSTS: &[Range] = &[$($range,)+];
    };
}

classes! {
    Simple = [10, 10],
    /// Marked to run at the same time as the load or store that follows.
    Parallel = [0, 10],
    LongConstant = [15, 16],
    Load = [19, 20],
    LoadPair = [38, 40],
    Store = [15, 21],
    StorePair = [30, 42],
    /// A load and a store in one instruction.
    Modify = [35, 41],
    Multiply = [20, 29],
    WideMultiply = [20, 48],
    Divide = [100, 101],
    /// An addition, a subtraction, or a multiplication of `f32`.
    Float = [20, 21],
    /// A conversion, a minimum, or a maximum of `f32`.
    FloatOther = [10, 17],
    FloatMultiplyAdd = [40, 40],
    FloatDivide = [40, 40],
    /// A condition for the next instructions, without a jump.
    Predicate = [10, 20],
    NotTaken = [10, 13],
    /// The low figure is what a loop pays for each pass, with its counter.
    TakenBackward = [63, 100],
    TakenForward = [75, 100],
    Goto = [71, 78],
    Call = [75, 75],
    /// The jump of a return.
    Return = [75, 75],
    /// A push or a pop without its registers.
    Stack = [15, 19],
    StackRegister = [15, 15],
}

/// When a result can be used: this many cycles after the end of its instruction
/// as a value, and as a part of an address.
type Delays = [u64; 2];

/// What one instruction does, as far as its cost depends on it.
#[derive(Clone, Debug)]
struct Instruction {
    length: u32,
    kind: InstructionKind,
    stacked: u64,
    values: Vec<usize>,
    addresses: Vec<usize>,
    results: Vec<usize>,
    delays: Delays,
    /// Whether a load or a store that follows runs at the same time.
    is_paired_float: bool,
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

impl Instruction {
    /// Decodes the instruction at the start of `window`.
    fn decode(window: u64) -> Option<Self> {
        let form = decode(window)?;
        let name = form.entry.name.trim_start_matches("pi:");
        let (kind, delays) = classify(name);
        let mut instruction = Self {
            length: form.entry.len.into(),
            kind,
            stacked: 0,
            values: Vec::new(),
            addresses: Vec::new(),
            results: Vec::new(),
            delays,
            is_paired_float: name.strip_suffix(".p").is_some()
                && matches!(
                    kind,
                    InstructionKind::Plain(
                        Class::Float | Class::FloatOther | Class::FloatMultiplyAdd
                    )
                ),
        };
        if name.contains("rets") || name.contains("pc") {
            instruction.stacked += 1;
        }
        let syntax = form.entry.syntax;
        let assignment = assignment(syntax);
        for field in form.fields {
            let raw = field.raw(window);
            let first = usize::try_from(field.value(window)).unwrap_or(0);
            let registers = match field.kind {
                Kind::Gpr | Kind::GprLo | Kind::GprHi => first..first + 1,
                Kind::Pair => first..first + 2,
                Kind::Rmask | Kind::Srmask => {
                    instruction.stacked += u64::from(raw.count_ones());
                    continue;
                }
                Kind::Rlist4 => {
                    instruction.stacked += u64::from(raw.max(3) - raw.min(4) + 1);
                    continue;
                }
                _ => continue,
            };
            let mark = format!("{{{}}}", char::from(field.name));
            let Some(place) = syntax.find(&mark) else {
                continue;
            };
            let before = &syntax[..place];
            if before.matches('[').count() > before.matches(']').count() {
                instruction.addresses.extend(registers);
                continue;
            }
            let is_result = assignment.is_some_and(|(end, _)| place < end);
            if is_result {
                instruction.results.extend(registers.clone());
            }
            if !is_result || assignment.is_some_and(|(_, reads)| reads) {
                instruction.values.extend(registers);
            }
        }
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

fn classify(name: &str) -> (InstructionKind, Delays) {
    let Some(name) = name.strip_suffix(".p") else {
        return classify_alone(name);
    };
    match classify_alone(name) {
        (InstructionKind::Plain(Class::Simple), delays) => {
            (InstructionKind::Plain(Class::Parallel), delays)
        }
        other => other,
    }
}

fn classify_alone(name: &str) -> (InstructionKind, Delays) {
    use InstructionKind::{Branch, Call, Goto, Plain, Pop, Push, Return};
    let head = name.split('.').next().unwrap_or(name);
    let is_pair = name.starts_with("ld.d") || name.starts_with("st.d");
    match head {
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
        "mul" | "madd" | "msub" if name.ends_with("prr") => (Plain(Class::WideMultiply), [0, 0]),
        "mul" | "madd" | "msub" => (Plain(Class::Multiply), [1, 3]),
        "div" => (Plain(Class::Divide), [0, 0]),
        "smax" | "smin" | "umax" | "umin" | "abs" | "sat16" => (Plain(Class::Simple), [1, 2]),
        "call" | "callns" => (Call, [0, 0]),
        "goto" | "tbb" | "tbh" => (Goto, [0, 0]),
        "rts" => (Return, [0, 0]),
        "push" | "stm" => (Push, [0, 0]),
        "pop" | "ldm" => (Pop, [0, 0]),
        "li" if name.contains("u32") => (Plain(Class::LongConstant), [0, 2]),
        "dbnz" | "bc" => (Branch, [0, 0]),
        "bic" | "bkpt" | "btbclr" => (Plain(Class::Simple), [0, 2]),
        _ if head.starts_with("if") => (Plain(Class::Predicate), [0, 0]),
        _ if head.starts_with('b') => (Branch, [0, 0]),
        _ => (Plain(Class::Simple), [0, 2]),
    }
}

/// The work between two moments of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    instructions: u64,
    classes: [u64; COSTS.len()],
    waits: u64,
    /// The time in which two paired instructions run at once.
    shared: Range,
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
        [0, 1].map(|bound| {
            let sum: u64 = zip(self.classes, COSTS)
                .map(|(count, costs)| count * costs[bound])
                .sum();
            (sum + self.waits - self.shared[bound]) / TENTHS
        })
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
            .map(|class| self.count(class) * COSTS[class as usize][0])
            .sum();
        sum / TENTHS
    }

    /// Returns the cycles that instructions wait for the results of others.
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
        for (sum, shared) in self.shared.iter_mut().zip(other.shared) {
            *sum += shared;
        }
        for (sum, count) in self.classes.iter_mut().zip(other.classes) {
            *sum += count;
        }
    }

    fn charge(&mut self, class: Class, count: u64) -> u64 {
        self.classes[class as usize] += count;
        count * COSTS[class as usize][0]
    }

    /// Takes back the shorter of two classes that run at the same time.
    fn overlap(&mut self, first: Class, second: Class) -> u64 {
        let shorter =
            [0, 1].map(|bound| COSTS[first as usize][bound].min(COSTS[second as usize][bound]));
        for (sum, shared) in self.shared.iter_mut().zip(shorter) {
            *sum += shared;
        }
        shorter[0]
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
    now: u64,
    ready: [Delays; 16],
    decoded: HashMap<u32, Instruction>,
    paired: Option<Class>,
    code_lines: HashSet<u32>,
}

impl Meter {
    /// Adds the instruction at `address`, after which the run went on at `next`.
    ///
    /// `read` gives the 6 bytes at `address`, the first one lowest. It is called
    /// only for an address that is new.
    ///
    /// # Errors
    ///
    /// Returns a description of an instruction that the table does not hold.
    pub fn add(
        &mut self,
        address: u32,
        next: u32,
        read: impl FnOnce() -> u64,
    ) -> Result<(), String> {
        let instruction = match self.decoded.entry(address) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(
                Instruction::decode(read())
                    .ok_or_else(|| format!("no known instruction at {address:#010x}"))?,
            ),
        };
        let end = address + instruction.length;
        self.code_lines
            .extend(address / CACHE_LINE..=(end - 1) / CACHE_LINE);
        let jumps = next != end;
        let of_values = instruction.values.iter().map(|place| (place, 0));
        let of_addresses = instruction.addresses.iter().map(|place| (place, 1));
        let start = of_values
            .chain(of_addresses)
            .filter_map(|(register, use_as)| Some(self.ready.get(*register)?[use_as]))
            .fold(self.now, u64::max);
        self.cost.waits += start - self.now;
        self.cost.instructions += 1;
        let cost = &mut self.cost;
        let mut taken = 0;
        let paired = self.paired.take();
        match instruction.kind {
            InstructionKind::Plain(class) => {
                taken += cost.charge(class, 1);
                if let (Some(float), Class::Load | Class::Store) = (paired, class) {
                    taken -= cost.overlap(float, class);
                }
                self.paired = instruction.is_paired_float.then_some(class);
            }
            InstructionKind::Branch if !jumps => taken += cost.charge(Class::NotTaken, 1),
            InstructionKind::Branch if next < address => {
                taken += cost.charge(Class::TakenBackward, 1);
            }
            InstructionKind::Branch => taken += cost.charge(Class::TakenForward, 1),
            InstructionKind::Goto => taken += cost.charge(Class::Goto, 1),
            InstructionKind::Call => taken += cost.charge(Class::Call, 1),
            InstructionKind::Return => taken += cost.charge(Class::Return, 1),
            InstructionKind::Push | InstructionKind::Pop => {
                taken += cost.charge(Class::Stack, 1);
                taken += cost.charge(Class::StackRegister, instruction.stacked);
                if jumps {
                    taken += cost.charge(Class::Return, 1);
                }
            }
        }
        self.now = start + taken;
        for register in &instruction.results {
            if let Some(ready) = self.ready.get_mut(*register) {
                *ready = instruction.delays.map(|delay| self.now + delay * TENTHS);
            }
        }
        Ok(())
    }

    /// Returns the cost since the last call.
    pub fn take(&mut self) -> Cost {
        core::mem::take(&mut self.cost)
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
    }
}
