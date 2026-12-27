use core::hint::black_box;

const RUNS: u32 = 2_000;

/// An instruction that a loop repeats.
#[derive(Clone, Copy)]
pub(super) enum Operation {
    Additions,
    /// Each one needs the result of the one before.
    FloatAdditions,
    /// Four sums in turn, so that none needs a result at once.
    FloatAdditionsApart,
    FloatProducts,
    FloatProductsAndSums,
    FloatDivisions,
    FloatComparisons,
    /// From an integer to a float and back.
    Conversions,
    Products,
    /// The upper half of a product of 64 bits.
    WideProducts,
    Divisions,
    SteadyBranches,
    RandomBranches,
    Calls,
}

impl Operation {
    /// Every loop is a function of its own, so that each one has the registers for itself.
    pub(super) fn run(self) {
        match self {
            Self::Additions => whole(|value, step, _| value.wrapping_add(step) ^ step),
            Self::FloatAdditions => float(|value, step| value + step),
            Self::FloatAdditionsApart => apart(),
            Self::FloatProducts => float(|value, step| value * step),
            Self::FloatProductsAndSums => float(|value, step| value * step + step),
            Self::FloatDivisions => float(|value, step| step / value),
            Self::FloatComparisons => float(|value, step| (value + step).clamp(-step, step)),
            Self::Conversions => convert(),
            Self::Products => whole(|value, step, _| value.wrapping_mul(step) ^ step),
            Self::WideProducts => whole(|value, step, _| wide(value, step) ^ step),
            Self::Divisions => whole(|value, step, _| (step / (value | 1)).wrapping_add(step)),
            Self::SteadyBranches => whole(|value, step, run| branch(value, step, run < RUNS)),
            Self::RandomBranches => whole(|value, step, _| branch(value, step, value & 1 == 0)),
            Self::Calls => whole(|value, step, _| add(value, step)),
        }
    }
}

#[inline(never)]
fn whole(next: impl Fn(u32, u32, u32) -> u32) {
    let (mut value, step) = (black_box(1), black_box(0x9e37_79b1));
    for run in 0..RUNS {
        value = next(value, step, run);
    }
    black_box(value);
}

#[inline(never)]
fn float(next: impl Fn(f32, f32) -> f32) {
    let (mut value, step) = (black_box(1.0), black_box(0.999_9));
    for _ in 0..RUNS {
        value = next(value, step);
    }
    black_box(value);
}

#[inline(never)]
fn apart() {
    let step = black_box(0.999_9_f32);
    let [mut first, mut second, mut third, mut fourth] = black_box([1.0, 2.0, 3.0, 4.0]);
    for _ in 0..RUNS / 4 {
        first += step;
        second += step;
        third += step;
        fourth += step;
    }
    black_box([first, second, third, fourth]);
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the values stay small"
)]
#[inline(never)]
fn convert() {
    let (mut value, step) = (black_box(1_i32), black_box(0.75));
    for _ in 0..RUNS {
        value = (value as f32 + step) as i32 & 0xffff;
    }
    black_box(value);
}

fn wide(value: u32, step: u32) -> u32 {
    ((u64::from(value) * u64::from(step)) >> 32) as u32
}

/// Mixes `value` so that its lowest bit has no pattern. The two ways differ in a call, which
/// no instruction with a condition replaces.
#[inline]
fn branch(value: u32, step: u32, condition: bool) -> u32 {
    let mixed = value ^ value >> 15;
    if black_box(condition) {
        add(mixed, step)
    } else {
        turn(mixed, step)
    }
}

#[inline(never)]
fn add(value: u32, step: u32) -> u32 {
    value.wrapping_mul(5).wrapping_add(step)
}

#[inline(never)]
fn turn(value: u32, step: u32) -> u32 {
    value.wrapping_mul(9).wrapping_sub(step)
}
