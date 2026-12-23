use vave_dsp::{SAMPLE_RATE, tan};

#[test]
fn the_tangent_stays_close_to_the_exact_one() {
    for step in -150_000..=150_000_i32 {
        #[expect(clippy::cast_possible_truncation, reason = "the test needs an f32")]
        let x = (f64::from(step) / 100_000.0) as f32;
        let exact = f64::from(x).tan();
        let error = (f64::from(tan(x)) - exact).abs();
        assert!(error <= 5e-6 * exact.abs(), "the error at {x} is {error}");
    }
}

#[test]
fn the_highest_frequency_of_a_filter_lies_in_the_range() {
    let x = core::f32::consts::PI * 20_000.0 / SAMPLE_RATE;
    assert!(x < 1.5);
    assert!((tan(x) / x.tan() - 1.0).abs() < 1e-5);
}

#[test]
fn an_angle_out_of_range_gives_the_nearer_limit() {
    for x in [1.6, 1.0e9, f32::INFINITY] {
        assert_eq!(tan(x).to_bits(), tan(1.5).to_bits(), "at {x}");
    }
    for x in [-1.6, -1.0e9, f32::NEG_INFINITY, f32::NAN] {
        assert_eq!(tan(x).to_bits(), tan(-1.5).to_bits(), "at {x}");
    }
}
