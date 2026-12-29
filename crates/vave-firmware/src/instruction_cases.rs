//! The times of single instructions that the compiler does not use by itself, beside those of
//! code that it writes, with a check of every result. The service interrupt stays on.

use core::hint::black_box;

use fm1::time::cycles;
use vave_app::Misses;
use vave_recovery::LoadReport;

use crate::{
    interrupt_times::{PARTS, times},
    stall_counters::{self, COUNTERS},
};

/// The most elements that one `rep` handles.
const ELEMENTS: u8 = 32;
const COUNT: usize = ELEMENTS as usize;
/// How often a case runs in a row, so that the ticks of the crystal are fine enough.
const REPEATS: u32 = 16;
const ROUNDS: u32 = 64;

/// The lines of flash that the cases with misses read, and their distance in words.
const LINES: usize = 32;
const LINE_WORDS: usize = 16;
/// The words of other constants that push them out of the cache.
const TABLE_WORDS: usize = LINES * LINE_WORDS;

/// Constants in the flash.
static TABLE: [u32; TABLE_WORDS] = {
    let mut words = [0; TABLE_WORDS];
    let (mut place, mut value) = (0, 0_u32);
    while place < TABLE_WORDS {
        value = value.wrapping_add(0x9e37_79b1);
        words[place] = value;
        place += 1;
    }
    words
};

#[derive(Clone, Copy, Debug)]
enum Case {
    /// The repeats alone.
    Empty,
    /// A sum of 32 values of 16 bits, as the compiler writes it.
    Sum,
    SumWithRep,
    /// The sum of 32 products of 16 bits for each of two channels.
    Products,
    ProductsWithRep,
    /// 32 sines with their cosines.
    Copex,
    /// 32 lines of constants that the cache lacks.
    Lines,
    /// The instructions that ask for the same lines.
    Prefetch,
    /// The lines after these instructions and a pause.
    LinesAfterPrefetch,
}

const CASES: [Case; 9] = [
    Case::Empty,
    Case::Sum,
    Case::SumWithRep,
    Case::Products,
    Case::ProductsWithRep,
    Case::Copex,
    Case::Lines,
    Case::Prefetch,
    Case::LinesAfterPrefetch,
];

/// Where the values of the report begin: the smallest time of each case, the number of wrong
/// results, the mean and the largest time of each part of the interrupt, the setting of the
/// counters of stalls at the start and while they count, and what each of them counted for
/// each kind of work.
const WRONG: usize = CASES.len();
const INTERRUPT: usize = WRONG + 1;
const SETTINGS: usize = INTERRUPT + 2 * PARTS;
const STALLS: usize = SETTINGS + 2;
const VALUES: usize = STALLS + COUNTERS * Misses::ALL.len();
const REPORTS: usize = VALUES.div_ceil(LoadReport::VALUES);

/// The cases, of which each pass of the main loop runs one.
#[derive(Debug)]
pub(crate) struct InstructionCases {
    is_on: bool,
    step: usize,
    rounds: u32,
    /// The smallest time of each case in ticks.
    smallest: [Option<u32>; CASES.len()],
    wrong: u32,
    settings: [u32; 2],
    stalls: [[u32; COUNTERS]; Misses::ALL.len()],
    next_report: usize,
}

impl InstructionCases {
    pub(crate) const fn new() -> Self {
        Self {
            is_on: false,
            step: 0,
            rounds: 0,
            smallest: [None; _],
            wrong: 0,
            settings: [0; 2],
            stalls: [[0; COUNTERS]; _],
            next_report: 0,
        }
    }

    pub(crate) const fn start(&mut self) {
        self.is_on = true;
    }

    /// Runs the next case, which takes less than a millisecond.
    pub(crate) fn run(&mut self) {
        if !self.is_on || self.rounds == ROUNDS {
            return;
        }
        if let Some(case) = CASES.get(self.step).copied() {
            let (ticks, is_right) = case.time();
            if let Some(smallest) = self.smallest.get_mut(self.step) {
                *smallest = Some(smallest.map_or(ticks, |least| least.min(ticks)));
            }
            self.wrong += u32::from(!is_right);
            self.step += 1;
            return;
        }
        let count = self.step - CASES.len();
        if let Some(kind) = Misses::ALL.get(count) {
            // One look at each kind is enough, because nothing interrupts it.
            if self.rounds == 0
                && let Some(place) = self.stalls.get_mut(count)
            {
                (self.settings, *place) = stall_counters::count(*kind);
            }
            self.step += 1;
        } else {
            self.wrong += counts_with_wrong_results();
            self.step = 0;
            self.rounds += 1;
        }
    }

    /// Returns `report` with the next values once the cases have been asked for, and
    /// unchanged before. A time is in ticks for 16 runs, or for one run of the cases with
    /// lines, and the mean ones of the interrupt are in sixteenths of a tick.
    pub(crate) fn take_report(&mut self, report: LoadReport) -> LoadReport {
        if !self.is_on {
            return report;
        }
        let number = self.next_report;
        self.next_report = (number + 1) % REPORTS;
        let values = core::array::from_fn(|place| self.value(number * LoadReport::VALUES + place));
        let number = u8::try_from(number).unwrap_or(u8::MAX);
        report.with_values(self.rounds, number, values)
    }

    fn value(&self, number: usize) -> u32 {
        if let Some(smallest) = self.smallest.get(number) {
            return smallest.unwrap_or(0);
        }
        if number == WRONG {
            return self.wrong;
        }
        if number < SETTINGS {
            let place = number - INTERRUPT;
            let [mean, largest] = times(place / 2);
            return if place.is_multiple_of(2) {
                mean
            } else {
                largest
            };
        }
        if let Some(setting) = self.settings.get(number - SETTINGS) {
            return *setting;
        }
        let mut stalls = self.stalls.iter().flatten();
        stalls.nth(number - STALLS).copied().unwrap_or(0)
    }
}

impl Case {
    /// Returns the ticks and whether the result was right.
    #[inline(never)]
    fn time(self) -> (u32, bool) {
        let (left, right) = operands();
        match self {
            Self::Empty => repeat(|| 0, 0),
            Self::Sum => repeat(|| sum(black_box(&left)), sum(&left)),
            Self::SumWithRep => repeat(|| special::sum_with_rep(black_box(&left)), sum(&left)),
            Self::Products => {
                let expected = products(&left, &right);
                repeat(|| products(black_box(&left), black_box(&right)), expected)
            }
            Self::ProductsWithRep => {
                let expected = products(&left, &right);
                repeat(
                    || special::products_with_rep(black_box(&left), black_box(&right)),
                    expected,
                )
            }
            Self::Copex => time_copex(),
            Self::Lines => time_lines(false),
            Self::Prefetch => {
                evict();
                let start = cycles();
                special::prefetch(&TABLE);
                (cycles().wrapping_sub(start), true)
            }
            Self::LinesAfterPrefetch => time_lines(true),
        }
    }
}

fn repeat<T: PartialEq + Copy>(mut run: impl FnMut() -> T, expected: T) -> (u32, bool) {
    let mut is_right = true;
    let start = cycles();
    for _ in 0..REPEATS {
        is_right &= black_box(run()) == expected;
    }
    (cycles().wrapping_sub(start), is_right)
}

/// Returns pairs of 16-bit values of at most 2^12, so that the sum of 32 of their products stays
/// within 2^29.
fn operands() -> ([[i16; 2]; COUNT], [[i16; 2]; COUNT]) {
    let mut word = 0x2545_f491_u32;
    let mut next = || {
        word = word.wrapping_mul(0x0019_660d).wrapping_add(0x3c6e_f35f);
        let [_, _, low, high] = word.to_le_bytes();
        i16::from_le_bytes([low, high]) / 8
    };
    let mut fill = || core::array::from_fn(|_| [next(), next()]);
    (fill(), fill())
}

/// Returns the sum of the first values of all pairs.
#[inline(never)]
fn sum(values: &[[i16; 2]]) -> i32 {
    let first = values.iter().map(|[first, _]| i32::from(*first));
    first.fold(0, i32::wrapping_add)
}

#[inline(never)]
fn products(left: &[[i16; 2]], right: &[[i16; 2]]) -> [i32; 2] {
    let mut sums = [0; 2];
    for (left, right) in left.iter().zip(right) {
        for ((sum, left), right) in sums.iter_mut().zip(left).zip(right) {
            *sum += i32::from(*left) * i32::from(*right);
        }
    }
    sums
}

/// Returns for how many of the counts from 1 to 32 a `rep` gives another result than safe
/// code.
#[inline(never)]
fn counts_with_wrong_results() -> u32 {
    let (left, right) = operands();
    let mut wrong = 0;
    for count in 1..=COUNT {
        let (Some(left), Some(right)) = (left.get(..count), right.get(..count)) else {
            continue;
        };
        let is_right = special::sum_with_rep(left) == sum(left)
            && special::products_with_rep(left, right) == products(left, right);
        wrong += u32::from(!is_right);
    }
    wrong
}

/// Times 32 pairs of a sine and a cosine, and compares them by the sum of their squares and
/// by three known values.
fn time_copex() -> (u32, bool) {
    const HALF_ROOT: f32 = core::f32::consts::FRAC_1_SQRT_2;
    let start = cycles();
    for _ in 0..REPEATS {
        for step in 0..ELEMENTS {
            black_box(special::cos_sin_of_half_turns(f32::from(step) / 32.0));
        }
    }
    let ticks = cycles().wrapping_sub(start);
    let known = [(0.0, [1.0, 0.0]), (0.25, [HALF_ROOT; 2]), (0.5, [0.0, 1.0])];
    let is_right = known.into_iter().all(|(turns, expected)| {
        let found = special::cos_sin_of_half_turns(turns);
        let mut pairs = found.into_iter().zip(expected);
        pairs.all(|(found, expected)| (found - expected).abs() < 1e-6)
    });
    (ticks, is_right)
}

/// Fills the cache with other constants and code.
fn evict() {
    Misses::None.run(|| {});
}

/// Times one read of each line, which the cache lacks, or which an instruction has asked for.
fn time_lines(is_prefetched: bool) -> (u32, bool) {
    /// A miss takes less than 2 us, and all lines together less than this.
    const PAUSE_TICKS: u32 = 2_400;
    evict();
    if is_prefetched {
        special::prefetch(&TABLE);
        let start = cycles();
        while cycles().wrapping_sub(start) < PAUSE_TICKS {}
    }
    let start = cycles();
    let lines = black_box(&TABLE).iter().step_by(LINE_WORDS);
    black_box(lines.fold(0, |sum, word| sum ^ word));
    (cycles().wrapping_sub(start), true)
}

#[cfg(target_os = "none")]
mod special {
    #![expect(unsafe_code, reason = "Rust has no safe form of these instructions")]

    use core::arch::asm;

    use super::{COUNT, LINE_WORDS, TABLE_WORDS};

    // From a count of 32 in a register, `rep` takes only one pass and leaves 31, so each loop
    // goes back until nothing is left.

    /// Returns the sum of the first values of at most 32 pairs, of which there is at least one.
    #[inline(never)]
    pub(super) fn sum_with_rep(values: &[[i16; 2]]) -> i32 {
        assert!((1..=COUNT).contains(&values.len()));
        let sum;
        // SAFETY: Both passes of the loop together run once for each of the 1 to 32 pairs of
        // the slice and read its first two bytes. They write to no memory and use no stack.
        unsafe {
            asm!(
                "r0 = 0",
                "1: rep r3 {{",
                "r1 = h[r2 ++= 4] (s)",
                "r0 = r0 + r1",
                "}}",
                "if (r3 != 0) goto 1b",
                inout("r2") values.as_ptr() => _,
                inout("r3") values.len() => _,
                out("r0") sum,
                out("r1") _,
                options(readonly, nostack),
            );
        }
        sum
    }

    /// Returns the sums of the products of at most 32 pairs, of which there is at least one.
    #[inline(never)]
    pub(super) fn products_with_rep(left: &[[i16; 2]], right: &[[i16; 2]]) -> [i32; 2] {
        assert!((1..=COUNT).contains(&left.len()) && left.len() == right.len());
        let (first, second);
        // SAFETY: Both passes of the loop together run once for each of the 1 to 32 pairs of
        // both slices and read its 4 bytes, which are aligned, because every caller starts at
        // the first pair of an array that `operands` returned. The chip reads words at any even
        // address too. They write to no memory and use no stack.
        unsafe {
            asm!(
                "r0 = 0",
                "r1 = 0",
                "1: rep {count} {{",
                "r2 = [{left} ++= 4]",
                "r3 = [{right} ++= 4]",
                "r1_r0 += r2.h,r2.l *|* r3.h,r3.l (ssat)",
                "}}",
                "if ({count} != 0) goto 1b",
                left = inout(reg) left.as_ptr() => _,
                right = inout(reg) right.as_ptr() => _,
                count = inout(reg) left.len() => _,
                out("r0") first,
                out("r1") second,
                out("r2") _,
                out("r3") _,
                options(readonly, nostack),
            );
        }
        [first, second]
    }

    /// Returns the cosine and the sine of an angle, where 1 is half a turn.
    pub(super) fn cos_sin_of_half_turns(angle: f32) -> [f32; 2] {
        let (cosine, sine);
        // SAFETY: The instruction changes only the two registers.
        unsafe {
            asm!(
                "r1_r0 = copex(r1_r0) (16)",
                inout("r0") angle => cosine,
                inout("r1") 0.0_f32 => sine,
                options(nomem, nostack),
            );
        }
        [cosine, sine]
    }

    /// Asks for every line of the table.
    #[inline(never)]
    pub(super) fn prefetch(table: &[u32; TABLE_WORDS]) {
        for line in table.iter().step_by(LINE_WORDS) {
            // SAFETY: The instruction only moves a line of the flash into the cache.
            unsafe {
                asm!("pfetch [{line}]", line = in(reg) &raw const *line, options(nostack));
            }
        }
    }
}

/// Stands for the instructions on the host.
#[cfg(not(target_os = "none"))]
mod special {
    use super::TABLE_WORDS;

    pub(super) use super::{products as products_with_rep, sum as sum_with_rep};

    pub(super) const fn cos_sin_of_half_turns(_: f32) -> [f32; 2] {
        [0.0; 2]
    }

    pub(super) const fn prefetch(_: &[u32; TABLE_WORDS]) {}
}
