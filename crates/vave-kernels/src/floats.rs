use core::hint::black_box;

use crate::{EDGE_ROUNDS, ROUNDS, bits, edge_pair, emit_wide, random::Random};

const EDGES: [u32; 8] = [
    0,
    0x8000_0000,
    1,
    0x007f_ffff,
    0x0080_0000,
    0x7f7f_ffff,
    0x7f80_0000,
    0x7fc0_0000,
];

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    reason = "saturating casts, rounding casts, and exact comparison are what this kernel tests"
)]
#[inline(never)]
pub(crate) fn operations(emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    for round in 0..usize::from(ROUNDS) {
        let (a, b) = if round < EDGE_ROUNDS {
            edge_pair(&EDGES, round)
        } else if round % 2 == 0 {
            (random.word(), random.word())
        } else {
            let a = random.word();
            (a, a ^ (random.word() & 0x80ff_ffff))
        };
        let (x, y) = (black_box(f32::from_bits(a)), black_box(f32::from_bits(b)));
        emit(bits(x + y));
        emit(bits(x - y));
        emit(bits(x * y));
        emit(bits(x / y));
        emit(bits(x * y + x));
        emit(
            u32::from(x < y)
                | u32::from(x <= y) << 1
                | u32::from(x == y) << 2
                | u32::from(x > y) << 3,
        );
        emit((x as i32).cast_unsigned());
        emit(x as u32);
        emit(u32::from((x as i16).cast_unsigned()) | u32::from(y as u8) << 16);
        emit_wide(emit, (x as i64).cast_unsigned());
        emit(bits(a.cast_signed() as f32));
        emit(bits(a as f32));
        emit(bits((u64::from(a) << 32 | u64::from(b)) as f32));
        emit(bits((f64::from(x) * f64::from(y) + 1.0) as f32));
        emit(bits(x.clamp(-1.0, 1.0)));
    }
}

#[inline(never)]
pub(crate) fn subnormal(emit: &mut dyn FnMut(u32)) {
    let (mut value, gain) = (black_box(1.0e-36_f32), black_box(0.97_f32));
    for _ in 0..ROUNDS {
        value *= gain;
        emit(bits(value));
        emit(bits(value - value * 0.5));
    }
}

#[inline(never)]
pub(crate) fn nan(emit: &mut dyn FnMut(u32)) {
    let zero = black_box(0.0_f32);
    let other_zero = black_box(0.0_f32);
    let infinity = black_box(f32::INFINITY);
    let other_infinity = black_box(f32::INFINITY);
    let one = black_box(1.0_f32);
    let nan = black_box(f32::from_bits(0xffc1_2345));
    emit(bits(zero / other_zero));
    emit(bits(infinity - other_infinity));
    emit(bits(infinity * zero));
    emit(bits(nan + one));
    emit(bits(nan.min(one)));
    emit(bits(nan.max(one)));
    emit(bits(zero.min(-zero).abs()));
    emit(bits((-zero).max(zero).abs()));
}
