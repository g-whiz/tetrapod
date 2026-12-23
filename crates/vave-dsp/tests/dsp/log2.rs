use vave_dsp::log2;

#[test]
fn the_logarithm_stays_close_to_the_exact_one() {
    for bits in (0x0080_0000..0x7f80_0000).step_by(4_093) {
        let x = f32::from_bits(bits);
        let error = (f64::from(log2(x)) - f64::from(x).log2()).abs();
        assert!(error < 1e-5, "the error at {x} is {error}");
    }
}

#[test]
fn powers_of_two_give_whole_numbers() {
    let mut power = f32::MIN_POSITIVE;
    for exponent in -126..=127_i8 {
        assert_eq!(log2(power).to_bits(), f32::from(exponent).to_bits());
        power *= 2.0;
    }
}

#[test]
fn a_value_without_a_logarithm_gives_a_limit() {
    for x in [0.0, -0.0, -1.0, 1.0e-40, f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(log2(x).to_bits(), (-126.0_f32).to_bits(), "at {x}");
    }
    assert_eq!(log2(f32::INFINITY).to_bits(), log2(f32::MAX).to_bits());
    assert_eq!(log2(f32::MAX).to_bits(), 128.0_f32.to_bits());
}
