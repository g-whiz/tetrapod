use core::hint::black_box;

use vave_dsp::{Ramp, exp2, log2, sine, tan};

use crate::{Digest, ROUNDS, bits, random::Random};

const SPECIAL: [f32; 5] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e-40, -0.0];

#[inline(never)]
pub(crate) fn ramp(emit: &mut dyn FnMut(u32)) {
    let mut ramp = Ramp::new(black_box(0.1));
    ramp.set_target(black_box(0.7), ROUNDS);
    for _ in 0..ROUNDS {
        emit(bits(ramp.advance()));
    }
    ramp.set_target(black_box(-3.3e-7), 333);
    for sample in 0..500 {
        if sample == 100 {
            ramp.set_target(black_box(1.0e9), 7);
        }
        emit(bits(ramp.advance()));
    }

    let mut ramp = Ramp::new(black_box(0.1));
    ramp.set_target(black_box(0.7), u16::MAX);
    let mut digest = Digest::new();
    for _ in 0..u16::MAX {
        digest.add(bits(ramp.advance()));
    }
    emit(digest.value());
    emit(bits(ramp.value()));
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the frequency is positive and below the sample rate, so the phase step fits"
)]
#[inline(never)]
pub(crate) fn biquad(emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    for (frequency, quality) in [(1000.0_f32, 0.707_f32), (60.0, 20.0), (9000.0, 0.5)] {
        let turn = black_box(frequency) / 44_117.65;
        let phase = (turn * 4_294_967_296.0) as u32;
        let (sin, cos) = (sine(phase), sine(phase.wrapping_add(1 << 30)));
        let alpha = sin / (2.0 * black_box(quality));
        let scale = 1.0 + alpha;
        let (outer, middle) = ((1.0 - cos) * 0.5 / scale, (1.0 - cos) / scale);
        let (first, second) = (-2.0 * cos / scale, (1.0 - alpha) / scale);
        let mut state = [0.0_f32; 2];
        for sample in 0..ROUNDS {
            let input = if sample < ROUNDS / 2 {
                random.sample()
            } else {
                0.0
            };
            let output = outer * input + state[0];
            state[0] = middle * input - first * output + state[1];
            state[1] = outer * input - second * output;
            emit(bits(output));
        }
    }
}

#[inline(never)]
pub(crate) fn sine_sweep(emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    for round in 0..u32::from(ROUNDS) {
        let phase = if round < 16 {
            (round << 28).wrapping_sub(round & 1)
        } else {
            random.word()
        };
        emit(bits(sine(black_box(phase))));
    }
}

#[inline(never)]
pub(crate) fn exp2_sweep(emit: &mut dyn FnMut(u32)) {
    for special in SPECIAL {
        emit(bits(exp2(black_box(special))));
    }
    let mut random = Random::new();
    for round in 0..ROUNDS {
        let range = if round % 2 == 0 { 1.0 } else { 130.0 };
        emit(bits(exp2(black_box(random.sample() * range))));
    }
}

#[inline(never)]
pub(crate) fn tan_sweep(emit: &mut dyn FnMut(u32)) {
    for special in SPECIAL {
        emit(bits(tan(black_box(special))));
    }
    let mut random = Random::new();
    for _ in 0..ROUNDS {
        emit(bits(tan(black_box(random.sample() * 1.6))));
    }
}

#[inline(never)]
pub(crate) fn log2_sweep(emit: &mut dyn FnMut(u32)) {
    for special in SPECIAL {
        emit(bits(log2(black_box(special))));
    }
    let mut random = Random::new();
    for _ in 0..ROUNDS {
        emit(bits(log2(black_box(f32::from_bits(random.word())))));
    }
}
