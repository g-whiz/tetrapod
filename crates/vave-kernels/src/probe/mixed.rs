use core::hint::black_box;

const FRAMES: usize = 128;
const HALVES: usize = 512;
const WORDS: usize = 256;
/// The runs over the memory, which give each case about 2,000 of its operations.
const FLOAT_PASSES: usize = 16;
const HALF_PASSES: usize = 4;
const WORD_PASSES: usize = 8;
const STEP: u32 = 0x9e37_79b1;

/// Instructions beside others, in loops that the compiler can join into parallel pairs.
#[derive(Clone, Copy)]
pub(super) enum Mix {
    /// Two sums without memory, of which none needs the other.
    TwoSums,
    /// Loads that share nothing but one exclusive or for each.
    Loads,
    /// Two more instructions for each load, which do not need its value.
    LoadsBesideSum,
    Stores,
    StoresBesideSum,
    LoadsAndStores,
    ProductsOfLoads,
    /// A sum of 64 bits of the products.
    WideSum,
    /// The same with 16 bits for both factors.
    SumOfHalves,
    HalvesAdded,
    /// The same with a limit instead of an overflow.
    HalvesAddedWithLimit,
    /// Each load gives the place of the next one.
    Chase,
    FloatLoads,
    /// A chain of products that needs none of the loads beside it.
    FloatLoadsBesideProducts,
    /// Each product is added to one sum.
    FloatSum,
    /// The same with four sums in turn.
    FloatSumsApart,
    /// Loads, multiplies, and stores each place.
    FloatScale,
}

/// The memory of the mixtures.
#[derive(Clone, Debug)]
pub(super) struct Memory {
    words: [u32; WORDS],
    halves: [[i16; HALVES]; 2],
    floats: [[f32; FRAMES]; 2],
}

impl Memory {
    pub(super) const fn new() -> Self {
        Self {
            words: [0; _],
            halves: [[0; _]; _],
            floats: [[0.0; _]; _],
        }
    }

    /// Fills the memory with values that no case lets grow or shrink without a limit.
    #[expect(clippy::cast_precision_loss, reason = "the numbers are small")]
    pub(super) fn fill(&mut self) {
        for (place, word) in (1..).zip(&mut self.words) {
            *word = place;
        }
        for (place, half) in (0..).zip(self.halves.as_flattened_mut()) {
            *half = place;
        }
        for (place, value) in self.floats.as_flattened_mut().iter_mut().enumerate() {
            *value = (place % 32) as f32 / 32.0 - 0.5;
        }
    }

    /// Runs a loop that starts at another distance from a multiple of 4 bytes in the flash
    /// when `IS_SHIFTED` is set.
    pub(super) fn run<const IS_SHIFTED: bool>(&mut self, mix: Mix) {
        let Self {
            words,
            halves: [halves, others],
            floats: [left, right],
        } = self;
        match mix {
            Mix::TwoSums => two_sums::<IS_SHIFTED, 0>(),
            Mix::Loads => loads::<IS_SHIFTED, 2>(words),
            Mix::LoadsBesideSum => loads_beside_sum::<IS_SHIFTED, 0>(words),
            Mix::Stores => stores::<IS_SHIFTED, 1>(words),
            Mix::StoresBesideSum => stores_beside_sum::<IS_SHIFTED, 1>(words),
            Mix::LoadsAndStores => loads_and_stores::<IS_SHIFTED, 1>(words),
            Mix::ProductsOfLoads => products_of_loads::<IS_SHIFTED, 2>(words),
            Mix::WideSum => wide_sum::<IS_SHIFTED, 1>(words),
            Mix::SumOfHalves => sum_of_halves::<IS_SHIFTED, 1>(halves, others),
            Mix::HalvesAdded => add_halves::<IS_SHIFTED, 0>(halves, others, i16::wrapping_add),
            Mix::HalvesAddedWithLimit => {
                add_halves::<IS_SHIFTED, 2>(halves, others, i16::saturating_add);
            }
            Mix::Chase => chase::<IS_SHIFTED, 2>(words),
            Mix::FloatLoads => float_loads::<IS_SHIFTED, 1>(left),
            Mix::FloatLoadsBesideProducts => float_loads_beside_products::<IS_SHIFTED, 1>(left),
            Mix::FloatSum => float_sum::<IS_SHIFTED, 0>(left, right),
            Mix::FloatSumsApart => float_sums_apart::<IS_SHIFTED, 1>(left, right),
            Mix::FloatScale => float_scale::<IS_SHIFTED, 1>(left),
        }
    }
}

/// Puts some more instructions before a loop, so that it starts at another distance from a
/// multiple of 4 bytes in the flash.
///
/// The functions lie one after another, so the distance depends on all of them. `EXTRA`
/// is chosen for each loop so that both of its places differ.
#[inline]
pub(super) fn shift<const IS_SHIFTED: bool, const EXTRA: u8>() {
    if IS_SHIFTED {
        black_box(1_u32);
        if EXTRA & 1 != 0 {
            black_box(300_u32);
        }
        if EXTRA & 2 != 0 {
            black_box(2_u32);
        }
    }
}

/// Writes a loop body out for each place, because the compiler keeps a loop where only its
/// size counts.
macro_rules! each {
    ([$($place:literal)*] $body:expr) => {{
        let mut body = $body;
        $(body($place);)*
    }};
}

#[inline(never)]
fn two_sums<const IS_SHIFTED: bool, const EXTRA: u8>() {
    let (mut first, mut second, step) = (black_box(1_u32), black_box(2_u32), black_box(STEP));
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..WORDS * WORD_PASSES / 4 {
        each!([0 1 2 3] |_: usize| {
            first = first.wrapping_add(step) ^ step;
            second = (second ^ step).wrapping_add(step);
        });
    }
    black_box((first, second));
}

/// Calls `use_eight` with each 8 words, several times.
#[inline]
fn each_eight<const IS_SHIFTED: bool, const EXTRA: u8>(
    words: &[u32; WORDS],
    mut use_eight: impl FnMut(&[u32; 8]),
) {
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..WORD_PASSES {
        for eight in black_box(words).as_chunks::<8>().0 {
            use_eight(eight);
        }
    }
}

#[inline]
fn each_eight_mut<const IS_SHIFTED: bool, const EXTRA: u8>(
    words: &mut [u32; WORDS],
    mut use_eight: impl FnMut(&mut [u32; 8]),
) {
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..WORD_PASSES {
        for eight in black_box(&mut *words).as_chunks_mut::<8>().0 {
            use_eight(eight);
        }
    }
}

#[inline(never)]
fn loads<const IS_SHIFTED: bool, const EXTRA: u8>(words: &[u32; WORDS]) {
    let mut sum = 0;
    each_eight::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| sum ^= eight[place]);
    });
    black_box(sum);
}

#[inline(never)]
fn loads_beside_sum<const IS_SHIFTED: bool, const EXTRA: u8>(words: &[u32; WORDS]) {
    let (mut sum, mut other, step) = (0, black_box(1_u32), black_box(STEP));
    each_eight::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| {
            other = other.wrapping_add(step) ^ step;
            sum ^= eight[place];
        });
    });
    black_box((sum, other));
}

#[inline(never)]
fn stores<const IS_SHIFTED: bool, const EXTRA: u8>(words: &mut [u32; WORDS]) {
    let step = black_box(STEP);
    each_eight_mut::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| eight[place] = step);
    });
}

#[inline(never)]
fn stores_beside_sum<const IS_SHIFTED: bool, const EXTRA: u8>(words: &mut [u32; WORDS]) {
    let (mut sum, step) = (black_box(1_u32), black_box(STEP));
    each_eight_mut::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| {
            sum = sum.wrapping_add(step) ^ step;
            eight[place] = sum;
        });
    });
    black_box(sum);
}

#[inline(never)]
fn loads_and_stores<const IS_SHIFTED: bool, const EXTRA: u8>(words: &mut [u32; WORDS]) {
    let step = black_box(STEP);
    each_eight_mut::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| eight[place] ^= step);
    });
}

#[inline(never)]
fn products_of_loads<const IS_SHIFTED: bool, const EXTRA: u8>(words: &[u32; WORDS]) {
    let mut sum = 0_u32;
    each_eight::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| {
            sum = sum.wrapping_add(eight[place].wrapping_mul(eight[place]));
        });
    });
    black_box(sum);
}

#[inline(never)]
fn wide_sum<const IS_SHIFTED: bool, const EXTRA: u8>(words: &[u32; WORDS]) {
    let mut sum = 0_u64;
    each_eight::<IS_SHIFTED, EXTRA>(words, |eight| {
        each!([0 1 2 3 4 5 6 7] |place: usize| {
            sum = sum.wrapping_add(u64::from(eight[place]) * u64::from(eight[place]));
        });
    });
    black_box(sum);
}

#[inline(never)]
fn sum_of_halves<const IS_SHIFTED: bool, const EXTRA: u8>(
    first: &[i16; HALVES],
    second: &[i16; HALVES],
) {
    let mut sum = 0_i32;
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..HALF_PASSES {
        let (first, second) = black_box((first, second));
        let (first, second) = (first.as_chunks::<8>().0, second.as_chunks::<8>().0);
        for (first, second) in first.iter().zip(second) {
            each!([0 1 2 3 4 5 6 7] |place: usize| {
                sum = sum.wrapping_add(i32::from(first[place]) * i32::from(second[place]));
            });
        }
    }
    black_box(sum);
}

#[inline(never)]
fn add_halves<const IS_SHIFTED: bool, const EXTRA: u8>(
    first: &mut [i16; HALVES],
    second: &[i16; HALVES],
    add: impl Fn(i16, i16) -> i16,
) {
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..HALF_PASSES {
        let (first, second) = black_box((&mut *first, second));
        let (first, second) = (first.as_chunks_mut::<8>().0, second.as_chunks::<8>().0);
        for (first, second) in first.iter_mut().zip(second) {
            each!([0 1 2 3 4 5 6 7] |place: usize| first[place] = add(first[place], second[place]));
        }
    }
}

#[inline(never)]
fn chase<const IS_SHIFTED: bool, const EXTRA: u8>(words: &[u32; WORDS]) {
    let mut place = black_box(0);
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..WORDS * WORD_PASSES / 8 {
        each!([0 1 2 3 4 5 6 7] |_: usize| {
            place = words[usize::try_from(place).unwrap_or(0) % (WORDS / 2)];
        });
    }
    black_box(place);
}

/// Calls `use_four` with each 4 places of both channels, several times.
#[inline]
fn each_four<const IS_SHIFTED: bool, const EXTRA: u8>(
    left: &[f32; FRAMES],
    right: &[f32; FRAMES],
    mut use_four: impl FnMut(&[f32; 4], &[f32; 4]),
) {
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..FLOAT_PASSES {
        let (left, right) = black_box((left, right));
        for (left, right) in left.as_chunks::<4>().0.iter().zip(right.as_chunks::<4>().0) {
            use_four(left, right);
        }
    }
}

#[inline(never)]
fn float_loads<const IS_SHIFTED: bool, const EXTRA: u8>(values: &[f32; FRAMES]) {
    let mut sum = 0;
    each_four::<IS_SHIFTED, EXTRA>(values, values, |four, _| {
        each!([0 1 2 3] |place: usize| sum ^= four[place].to_bits());
    });
    black_box(sum);
}

#[inline(never)]
fn float_loads_beside_products<const IS_SHIFTED: bool, const EXTRA: u8>(values: &[f32; FRAMES]) {
    let (mut sum, mut product, step) = (0, black_box(1.0_f32), black_box(0.999_9_f32));
    each_four::<IS_SHIFTED, EXTRA>(values, values, |four, _| {
        each!([0 1 2 3] |place: usize| {
            product *= step;
            sum ^= four[place].to_bits();
        });
    });
    black_box((sum, product));
}

#[inline(never)]
fn float_sum<const IS_SHIFTED: bool, const EXTRA: u8>(left: &[f32; FRAMES], right: &[f32; FRAMES]) {
    let mut sum = 0.0;
    each_four::<IS_SHIFTED, EXTRA>(left, right, |left, right| {
        each!([0 1 2 3] |place: usize| sum += left[place] * right[place]);
    });
    black_box(sum);
}

#[inline(never)]
fn float_sums_apart<const IS_SHIFTED: bool, const EXTRA: u8>(
    left: &[f32; FRAMES],
    right: &[f32; FRAMES],
) {
    let mut sums = [0.0; 4];
    each_four::<IS_SHIFTED, EXTRA>(left, right, |left, right| {
        each!([0 1 2 3] |place: usize| sums[place] += left[place] * right[place]);
    });
    black_box(sums);
}

#[inline(never)]
fn float_scale<const IS_SHIFTED: bool, const EXTRA: u8>(values: &mut [f32; FRAMES]) {
    let step = black_box(0.999_9);
    shift::<IS_SHIFTED, EXTRA>();
    for _ in 0..FLOAT_PASSES {
        for four in black_box(&mut *values).as_chunks_mut::<4>().0 {
            each!([0 1 2 3] |place: usize| four[place] *= step);
        }
    }
}
