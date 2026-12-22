use core::hint::black_box;

use crate::{EDGE_ROUNDS, ROUNDS, edge_pair, emit_wide, random::Random};

const EDGES: [u32; 8] = [
    0,
    1,
    0x7fff,
    0x8000,
    0xffff,
    0x7fff_ffff,
    0x8000_0000,
    0xffff_ffff,
];

fn low_half(word: u32) -> i16 {
    let [first, second, ..] = word.to_le_bytes();
    i16::from_le_bytes([first, second])
}

fn join(low: i16, high: i16) -> u32 {
    u32::from(low.cast_unsigned()) | u32::from(high.cast_unsigned()) << 16
}

#[inline(never)]
pub(crate) fn saturating(emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    for round in 0..usize::from(ROUNDS) {
        let (a, b) = if round < EDGE_ROUNDS {
            edge_pair(&EDGES, round)
        } else {
            (random.word() >> (random.word() & 31), random.word())
        };
        let (a, b) = (black_box(a), black_box(b));
        let (x, y) = (a.cast_signed(), b.cast_signed());
        emit(x.saturating_add(y).cast_unsigned());
        emit(x.saturating_sub(y).cast_unsigned());
        emit(x.saturating_mul(y).cast_unsigned());
        emit(a.saturating_add(b));
        emit(a.saturating_sub(b));
        let (left, right) = (low_half(a), low_half(b));
        emit(join(left.saturating_add(right), left.saturating_sub(right)));
        emit(join(left.saturating_mul(right), left.wrapping_mul(right)));
        emit(x.clamp(-8_388_608, 8_388_607).cast_unsigned());
        emit(x.wrapping_shr(b & 31).cast_unsigned() ^ a.rotate_left(b & 31) ^ a.leading_zeros());
        emit(x.checked_div(y).unwrap_or(7).cast_unsigned());
        emit(a.checked_rem(b).unwrap_or(9));
        emit(x.abs_diff(y));
    }
}

#[inline(never)]
pub(crate) fn wide(emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    let mut halves = [0_i16; 64];
    let mut words = [0_i32; 64];
    for (half, word) in halves.iter_mut().zip(&mut words) {
        *half = low_half(random.word());
        *word = random.word().cast_signed();
    }
    let (halves, words) = (black_box(&halves), black_box(&words));
    for round in 0..usize::from(ROUNDS) {
        let (a, b) = (black_box(random.word()), black_box(random.word()));
        let (x, y) = (i64::from(a.cast_signed()), i64::from(b.cast_signed()));
        emit_wide(emit, u64::from(a) * u64::from(b));
        emit_wide(emit, (x * y).cast_unsigned());
        let left = u64::from(a) << 32 | u64::from(b);
        let right = u64::from(b.rotate_left(9)) << 32 | u64::from(a);
        emit_wide(emit, left.wrapping_mul(right));
        emit_wide(emit, left / (right >> (a & 63) | 1));
        emit_wide(emit, left.cast_signed().saturating_mul(y).cast_unsigned());
        emit_wide(emit, (left.cast_signed() >> (b & 63)).cast_unsigned());
        let mut sum = 0_i64;
        for tap in 0..16 {
            let word = |index: usize| i64::from(words[index % 64]);
            sum = sum.wrapping_add(word(round + tap) * i64::from(halves[(round + 3 * tap) % 64]));
            sum = sum.wrapping_add((word(round + 5 * tap) * word(tap)) >> 31);
        }
        emit_wide(emit, sum.cast_unsigned());
    }
}
