//! Small pieces of work that show how fast the chip runs one kind of code each.
//!
//! None of them uses the sound engine, so their times stay comparable when it changes.

mod code;
mod instructions;
mod mixed;
mod ram;
mod sound;
mod table;

use core::{
    hint::black_box,
    sync::atomic::{AtomicBool, Ordering},
};

use code::Walk;
use instructions::Operation;
use mixed::{Memory, Mix};
use ram::{Access, Ram};
use sound::{Part, Parts, Signal};
use table::Reads;

use vave_engine::Cores;

use crate::two_cores::{self, Job};

/// What a case does before and while the clock runs.
#[derive(Clone, Copy)]
struct Probe {
    work: Work,
    /// Whether other code and other constants fill the caches before the work, which has
    /// just run otherwise.
    is_first: bool,
}

#[derive(Clone, Copy)]
enum Work {
    /// Additions, whose time shows what the interrupts take.
    Loop,
    Code(Walk),
    Table(Reads),
    /// Both in turn, for caches that code and constants may share.
    CodeAndTable(Walk, Reads),
    Operation(Operation),
    /// The same at another distance from a multiple of 4 bytes.
    ShiftedOperation(Operation),
    Mix(Mix),
    /// The same at another distance from a multiple of 4 bytes.
    ShiftedMix(Mix),
    Ram(Access),
    Sound(Part),
}

const fn again(work: Work) -> Probe {
    Probe {
        work,
        is_first: false,
    }
}

const fn first(work: Work) -> Probe {
    Probe {
        work,
        is_first: true,
    }
}

const fn code(leaves: usize) -> Work {
    Work::Code(Walk::whole(leaves))
}

const fn table(kibibytes: usize) -> Work {
    Work::Table(Reads::lines(kibibytes))
}

const fn shuffled(kibibytes: usize) -> Work {
    Work::Table(Reads::lines(kibibytes).shuffled())
}

/// The entries of leaves whose starts have a distance of `stride` leaves.
const fn entries(leaves: usize, stride: usize) -> Work {
    Work::Code(Walk::entries(leaves, stride))
}

const fn spread(reads: usize, bytes: usize) -> Work {
    Work::Table(Reads::spread(reads, bytes))
}

/// The size of the cache for code, first with other code in it and then again. The other
/// code fills 32 KiB.
const CODE: &[Probe] = &[
    again(Work::Loop),
    first(code(4)),
    first(code(8)),
    again(code(4)),
    again(code(8)),
    again(code(16)),
    again(code(20)),
    again(code(24)),
    again(code(28)),
    again(code(32)),
    again(code(36)),
    again(code(40)),
];

/// What a missing line of code costs alone and after the one before it, then the sets and
/// the ways: the starts of leaves with a distance of 4 KiB, and of 1 KiB.
const JUMPS: &[Probe] = &[
    again(Work::Loop),
    first(Work::Code(Walk::whole(8).with_chunks(1))),
    first(Work::Code(Walk::whole(8).with_chunks(2))),
    first(Work::Code(Walk::whole(8).with_chunks(4))),
    first(Work::Code(Walk::whole(8).with_chunks(8))),
    again(entries(1, 4)),
    again(entries(2, 4)),
    again(entries(3, 4)),
    again(entries(4, 4)),
    again(entries(5, 4)),
    again(entries(6, 4)),
    again(entries(7, 4)),
    again(entries(8, 4)),
    again(entries(9, 4)),
    again(entries(10, 4)),
    again(entries(16, 1)),
    again(entries(24, 1)),
    again(entries(28, 1)),
    again(entries(32, 1)),
    again(entries(36, 1)),
    again(entries(40, 1)),
];

/// The same for constants: the size in order and in no order, the length of a line, and
/// the ways with a distance of 4 KiB. The last ones show whether code and constants share
/// a cache.
const TABLE: &[Probe] = &[
    again(Work::Loop),
    first(table(4)),
    first(shuffled(4)),
    again(table(8)),
    again(table(16)),
    again(table(24)),
    again(table(28)),
    again(table(32)),
    again(table(36)),
    again(shuffled(8)),
    again(shuffled(16)),
    again(shuffled(24)),
    again(shuffled(28)),
    again(shuffled(32)),
    again(shuffled(36)),
    first(spread(32, 8)),
    first(spread(32, 16)),
    first(spread(32, 32)),
    first(spread(32, 64)),
    first(spread(32, 128)),
    again(spread(4, 4096)),
    again(spread(6, 4096)),
    again(spread(7, 4096)),
    again(spread(8, 4096)),
    again(spread(9, 4096)),
    again(Work::CodeAndTable(Walk::whole(8), Reads::lines(8))),
    again(Work::CodeAndTable(Walk::whole(16), Reads::lines(8))),
    again(Work::CodeAndTable(Walk::whole(16), Reads::lines(16))),
    again(Work::CodeAndTable(Walk::whole(16), Reads::lines(24))),
    again(Work::CodeAndTable(Walk::whole(24), Reads::lines(16))),
];

/// What the instructions cost when their code is in the cache.
const OPERATIONS: &[Probe] = &[
    again(Work::Loop),
    again(Work::Operation(Operation::Additions)),
    again(Work::Operation(Operation::FloatAdditions)),
    again(Work::Operation(Operation::FloatAdditionsApart)),
    again(Work::Operation(Operation::FloatProducts)),
    again(Work::Operation(Operation::FloatProductsAndSums)),
    again(Work::Operation(Operation::FloatDivisions)),
    again(Work::Operation(Operation::FloatComparisons)),
    again(Work::Operation(Operation::Conversions)),
    again(Work::Operation(Operation::Products)),
    again(Work::Operation(Operation::WideProducts)),
    again(Work::Operation(Operation::Divisions)),
    again(Work::Operation(Operation::SteadyBranches)),
    again(Work::Operation(Operation::RandomBranches)),
    again(Work::Operation(Operation::Calls)),
];

/// What the RAM costs.
const RAM: &[Probe] = &[
    again(Work::Loop),
    again(Work::Ram(Access::Loads8)),
    again(Work::Ram(Access::Loads16)),
    again(Work::Ram(Access::Loads32)),
    again(Work::Ram(Access::Loads64)),
    again(Work::Ram(Access::Stores8)),
    again(Work::Ram(Access::Stores16)),
    again(Work::Ram(Access::Stores32)),
    again(Work::Ram(Access::Stores64)),
    again(Work::Ram(Access::ReadAfterWrite)),
    again(Work::Ram(Access::ReadBesideWrite)),
    again(Work::Ram(Access::Chase)),
    again(Work::Ram(Access::Copy)),
];

/// What parts of the sound cost, whose first run needs their code from the flash.
const SOUND: &[Probe] = &[
    again(Work::Loop),
    first(Work::Sound(Part::Limiter)),
    again(Work::Sound(Part::Limiter)),
    first(Work::Sound(Part::Oscillator)),
    again(Work::Sound(Part::Oscillator)),
    first(Work::Sound(Part::Filter)),
    again(Work::Sound(Part::Filter)),
    again(Work::Sound(Part::Exp2)),
];

/// The operations again at another distance from a multiple of 4 bytes in the flash, and
/// branches without a value that goes through the RAM.
const SHIFTED: &[Probe] = &[
    again(Work::Operation(Operation::PlainBranches)),
    again(Work::ShiftedOperation(Operation::Additions)),
    again(Work::ShiftedOperation(Operation::FloatAdditions)),
    again(Work::ShiftedOperation(Operation::FloatAdditionsApart)),
    again(Work::ShiftedOperation(Operation::FloatProducts)),
    again(Work::ShiftedOperation(Operation::FloatProductsAndSums)),
    again(Work::ShiftedOperation(Operation::FloatDivisions)),
    again(Work::ShiftedOperation(Operation::FloatComparisons)),
    again(Work::ShiftedOperation(Operation::Conversions)),
    again(Work::ShiftedOperation(Operation::Products)),
    again(Work::ShiftedOperation(Operation::WideProducts)),
    again(Work::ShiftedOperation(Operation::Divisions)),
    again(Work::ShiftedOperation(Operation::SteadyBranches)),
    again(Work::ShiftedOperation(Operation::RandomBranches)),
    again(Work::ShiftedOperation(Operation::PlainBranches)),
    again(Work::ShiftedOperation(Operation::Calls)),
];

/// Instructions beside loads, stores, and each other, each at two distances from a multiple
/// of 4 bytes in the flash.
const MIXED: &[Probe] = &[
    again(Work::Mix(Mix::TwoSums)),
    again(Work::ShiftedMix(Mix::TwoSums)),
    again(Work::Mix(Mix::Loads)),
    again(Work::ShiftedMix(Mix::Loads)),
    again(Work::Mix(Mix::LoadsBesideSum)),
    again(Work::ShiftedMix(Mix::LoadsBesideSum)),
    again(Work::Mix(Mix::Stores)),
    again(Work::ShiftedMix(Mix::Stores)),
    again(Work::Mix(Mix::StoresBesideSum)),
    again(Work::ShiftedMix(Mix::StoresBesideSum)),
    again(Work::Mix(Mix::LoadsAndStores)),
    again(Work::ShiftedMix(Mix::LoadsAndStores)),
    again(Work::Mix(Mix::ProductsOfLoads)),
    again(Work::ShiftedMix(Mix::ProductsOfLoads)),
    again(Work::Mix(Mix::WideSum)),
    again(Work::ShiftedMix(Mix::WideSum)),
    again(Work::Mix(Mix::SumOfHalves)),
    again(Work::ShiftedMix(Mix::SumOfHalves)),
    again(Work::Mix(Mix::HalvesAdded)),
    again(Work::ShiftedMix(Mix::HalvesAdded)),
    again(Work::Mix(Mix::HalvesAddedWithLimit)),
    again(Work::ShiftedMix(Mix::HalvesAddedWithLimit)),
    again(Work::Mix(Mix::Chase)),
    again(Work::ShiftedMix(Mix::Chase)),
    again(Work::Mix(Mix::FloatLoads)),
    again(Work::ShiftedMix(Mix::FloatLoads)),
    again(Work::Mix(Mix::FloatLoadsBesideProducts)),
    again(Work::ShiftedMix(Mix::FloatLoadsBesideProducts)),
    again(Work::Mix(Mix::FloatSum)),
    again(Work::ShiftedMix(Mix::FloatSum)),
    again(Work::Mix(Mix::FloatSumsApart)),
    again(Work::ShiftedMix(Mix::FloatSumsApart)),
    again(Work::Mix(Mix::FloatScale)),
    again(Work::ShiftedMix(Mix::FloatScale)),
];

/// Missing lines alone and in order, in both directions, and reads of another part of a
/// missing line than its first one.
const MISSES: &[Probe] = &[
    first(entries(8, 1)),
    first(Work::Code(Walk::entries(8, 1).backwards())),
    first(Work::Code(Walk::whole(8).backwards())),
    first(Work::Table(Reads::lines(4).backwards())),
    first(spread(16, 256)),
    first(Work::Table(Reads::spread(16, 256).backwards())),
    first(Work::Table(Reads::spread(16, 256).after_words(8))),
    first(Work::Table(Reads::spread(16, 256).after_words(15))),
    first(spread(256, 16)),
    first(spread(1024, 4)),
];

/// Sizes near that of the cache, and code and constants that fill both caches.
const LIMITS: &[Probe] = &[
    again(code(25)),
    again(code(26)),
    again(code(27)),
    again(code(29)),
    again(code(30)),
    again(code(31)),
    again(table(25)),
    again(table(26)),
    again(table(27)),
    again(table(29)),
    again(table(30)),
    again(table(31)),
    again(table(33)),
    again(shuffled(30)),
    again(shuffled(31)),
    again(shuffled(33)),
    again(Work::CodeAndTable(Walk::whole(20), Reads::lines(20))),
    again(Work::CodeAndTable(Walk::whole(24), Reads::lines(24))),
    again(Work::CodeAndTable(Walk::whole(28), Reads::lines(24))),
    again(Work::CodeAndTable(Walk::whole(24), Reads::lines(28))),
    again(Work::Sound(Part::LimiterInTurn)),
];

const GROUPS: [&[Probe]; 10] = [
    CODE, JUMPS, TABLE, OPERATIONS, RAM, SOUND, SHIFTED, MIXED, MISSES, LIMITS,
];

/// The memory of the cases.
///
/// ```
/// use vave_kernels::Probes;
///
/// let mut probes = Probes::new();
/// let mut ticks = 0;
/// for number in 0..Probes::COUNT {
///     let time = probes.run(number, &mut || {
///         ticks += 5;
///         ticks
///     });
///     assert_eq!(time, 5);
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Probes {
    ram: Ram,
    memory: Memory,
    signal: Signal,
}

const _: () = {
    let [added, new_code, code, new_table, copied] = Probes::BESIDE_TRANSFER;
    assert!(matches!(Probes::at(added).work, Work::Loop));
    let probe = Probes::at(new_code);
    assert!(probe.is_first && matches!(probe.work, Work::Code(walk) if walk.is_whole(4)));
    let probe = Probes::at(code);
    assert!(!probe.is_first && matches!(probe.work, Work::Code(walk) if walk.is_whole(16)));
    let probe = Probes::at(new_table);
    assert!(probe.is_first && matches!(probe.work, Work::Table(reads) if reads.is_shuffled(4)));
    assert!(matches!(Probes::at(copied).work, Work::Ram(Access::Copy)));
};

impl Default for Probes {
    fn default() -> Self {
        Self::new()
    }
}

impl Probes {
    /// The number of cases.
    pub const COUNT: usize = {
        let (mut count, mut group) = (0, 0);
        while group < GROUPS.len() {
            count += GROUPS[group].len();
            group += 1;
        }
        count
    };

    /// The number of pieces of work whose code or constants both processors may share: 20 KiB
    /// and 12 KiB of code, then as many of constants.
    pub const SHARED: usize = SHARED.len();

    /// Short cases to run again while a transfer to the display reads the RAM: the loop, 4
    /// KiB of code that the cache lacks, 16 KiB that it holds, 4 KiB of constants that it
    /// lacks, and a copy in the RAM.
    pub const BESIDE_TRANSFER: [usize; 5] = {
        let table = CODE.len() + JUMPS.len();
        let ram = table + TABLE.len() + OPERATIONS.len();
        [0, 1, 5, table + 2, ram + RAM.len() - 1]
    };

    const fn at(number: usize) -> Probe {
        let (mut place, mut group) = (number, 0);
        while place >= GROUPS[group].len() {
            place -= GROUPS[group].len();
            group += 1;
        }
        GROUPS[group][place]
    }

    /// Creates the memory, whose bytes are all 0, so a static with it takes no flash.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            ram: Ram::new(),
            memory: Memory::new(),
            signal: Signal::new(),
        }
    }

    /// Prepares the case `number` and runs it. Returns the time between two calls of `now`
    /// around the work, or 0 if no case has this number.
    #[inline(never)]
    pub fn run(&mut self, number: usize, now: &mut impl FnMut() -> u32) -> u32 {
        let Some(probe) = GROUPS.into_iter().flatten().nth(number) else {
            return 0;
        };
        let mut parts = Parts::new();
        self.signal.fill();
        self.memory.fill();
        if probe.is_first {
            Walk::REST.run();
            Reads::REST.run();
        } else {
            self.work(probe.work, &mut parts);
        }
        self.signal.fill();
        let start = now();
        self.work(probe.work, &mut parts);
        now().wrapping_sub(start)
    }

    /// Runs the shared work `number` some times here while the second processor does what
    /// `beside` names, and returns the mean time of a run in sixteenths, and how often the
    /// second processor did its work for 16 runs of this one. Returns nothing when it does not
    /// finish.
    #[inline(never)]
    pub fn run_beside(
        &mut self,
        number: usize,
        beside: Beside,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        now: &mut impl FnMut() -> u32,
    ) -> Option<[u32; 2]> {
        let work = *SHARED.get(number)?;
        let there = match (beside, work) {
            (Beside::Nothing, _) => return Some([time_passes(work, now), 0]),
            (Beside::Ram, _) => Shared::Ram,
            (Beside::Same, work) => work,
            (Beside::Other, Shared::Code(walk)) => Shared::Code(walk.after_leaves()),
            (Beside::Other, Shared::Table(reads)) => Shared::Table(reads.at_end()),
            (Beside::Other, Shared::Ram) => return None,
        };
        let stop = AtomicBool::new(false);
        let mut count = 0;
        let mut job = Job::new(two_cores::Work::Passes(Passes {
            work: there,
            ram: &mut self.ram,
            stop: &stop,
            count: &mut count,
        }));
        let mut mean = 0;
        let has_finished = cores.join(
            || {
                mean = time_passes(work, now);
                stop.store(true, Ordering::Release);
            },
            &mut job,
        );
        has_finished.then_some([mean, count * 16 / (UNTIMED_PASSES + TIMED_PASSES)])
    }

    #[inline(never)]
    fn work(&mut self, work: Work, parts: &mut Parts) {
        match work {
            Work::Loop => add_up(),
            Work::Code(walk) => walk.run(),
            Work::Table(reads) => reads.run(),
            Work::CodeAndTable(walk, reads) => {
                walk.run();
                reads.run();
            }
            Work::Operation(operation) => operation.run::<false>(),
            Work::ShiftedOperation(operation) => operation.run::<true>(),
            Work::Mix(mix) => self.memory.run::<false>(mix),
            Work::ShiftedMix(mix) => self.memory.run::<true>(mix),
            Work::Ram(access) => self.ram.run(access),
            Work::Sound(part) => self.signal.run(part, parts),
        }
    }
}

/// Work with a known number of lines that the caches lack.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[expect(clippy::exhaustive_enums, reason = "a caller runs each kind")]
pub enum Misses {
    /// Additions, whose code is in the cache.
    None,
    /// 64 lines of constants.
    Constants,
    /// 128 lines of code.
    Code,
}

impl Misses {
    /// Every kind.
    pub const ALL: [Self; 3] = [Self::None, Self::Constants, Self::Code];

    /// Fills the caches with other code and constants, and runs the work between two calls of
    /// `note`.
    #[inline(never)]
    pub fn run(self, mut note: impl FnMut()) {
        Walk::REST.run();
        Reads::REST.run();
        if self == Self::None {
            add_up();
        }
        note();
        match self {
            Self::None => add_up(),
            Self::Constants => Reads::lines(4).run(),
            Self::Code => Walk::whole(8).run(),
        }
        note();
    }
}

/// What the second processor does while the first one is timed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Beside {
    /// It gets no work.
    Nothing,
    /// It reads 4 KiB of RAM.
    Ram,
    /// The same code or constants.
    Same,
    /// As much other code, or as many other constants. Of 20 KiB, 4 are the same, because the
    /// table is not longer.
    Other,
}

/// Work that needs no memory of its own.
#[derive(Clone, Copy)]
enum Shared {
    Code(Walk),
    Table(Reads),
    Ram,
}

const SHARED: [Shared; 4] = [
    Shared::Code(Walk::whole(20)),
    Shared::Code(Walk::whole(12)),
    Shared::Table(Reads::lines(20)),
    Shared::Table(Reads::lines(12)),
];

/// The runs that fill the caches, and those that are timed.
const UNTIMED_PASSES: u32 = 4;
const TIMED_PASSES: u32 = 8;

/// Returns the mean time of a run in sixteenths of a tick.
fn time_passes(work: Shared, now: &mut impl FnMut() -> u32) -> u32 {
    for _ in 0..UNTIMED_PASSES {
        work.run();
    }
    let start = now();
    for _ in 0..TIMED_PASSES {
        work.run();
    }
    now().wrapping_sub(start) * 16 / TIMED_PASSES
}

impl Shared {
    fn run(self) {
        match self {
            Self::Code(walk) => walk.run(),
            Self::Table(reads) => reads.run(),
            Self::Ram => {}
        }
    }
}

/// Work that the second processor repeats until the first one has been timed.
pub(crate) struct Passes<'a> {
    work: Shared,
    ram: &'a mut Ram,
    stop: &'a AtomicBool,
    count: &'a mut u32,
}

impl Passes<'_> {
    pub(crate) fn run(&mut self) {
        while !self.stop.load(Ordering::Acquire) {
            match self.work {
                Shared::Ram => self.ram.run(Access::Loads32),
                work => work.run(),
            }
            *self.count += 1;
        }
    }
}

fn add_up() {
    for number in 0..12_000_u32 {
        black_box(number);
    }
}
