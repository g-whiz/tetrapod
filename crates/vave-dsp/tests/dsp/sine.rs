use core::f64::consts::TAU;

use vave_dsp::sine;

#[test]
fn the_sine_stays_close_to_the_exact_one_over_a_whole_turn() {
    for phase in (0..=u32::MAX).step_by(65_521) {
        let exact = (f64::from(phase) / 4_294_967_296.0 * TAU).sin();
        let error = (f64::from(sine(phase)) - exact).abs();
        assert!(error < 1e-6, "the error at phase {phase} is {error}");
    }
}

#[test]
fn half_a_turn_negates_the_sine() {
    for phase in (0..1 << 31).step_by(65_521) {
        let sum = sine(phase) + sine(phase + (1 << 31));
        assert!(sum.abs() < 1e-6, "the sum at phase {phase} is {sum}");
    }
}

#[test]
fn the_sine_never_exceeds_full_scale() {
    for phase in (1 << 30) - 100_000..(1 << 30) + 100_000 {
        assert!(sine(phase) <= 1.0, "the sine at phase {phase} is too large");
    }
}
