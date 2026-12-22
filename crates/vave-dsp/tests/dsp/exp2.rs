use vave_dsp::exp2;

#[test]
fn powers_of_two_stay_close_to_the_exact_ones() {
    for step in -126_000..=127_000_i32 {
        let x = f64::from(step) / 1000.0;
        #[expect(clippy::cast_possible_truncation, reason = "the test needs an f32")]
        let rounded = x as f32;
        let exact = f64::from(rounded).exp2();
        let error = (f64::from(exp2(rounded)) / exact - 1.0).abs();
        assert!(error < 5e-7, "the relative error at {rounded} is {error}");
    }
}

#[test]
fn whole_numbers_give_exact_powers() {
    let mut expected = f32::MIN_POSITIVE;
    for exponent in -126..=127_i8 {
        assert_eq!(exp2(f32::from(exponent)).to_bits(), expected.to_bits());
        expected *= 2.0;
    }
}

#[test]
fn values_out_of_range_give_the_nearer_limit() {
    for x in [-126.5, -1.0e9, f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(exp2(x).to_bits(), f32::MIN_POSITIVE.to_bits(), "at {x}");
    }
    for x in [127.5, 1.0e9, f32::INFINITY] {
        assert_eq!(exp2(x).to_bits(), exp2(127.0).to_bits(), "at {x}");
    }
}
