use vave_dsp::square_root;

#[test]
fn the_square_root_stays_close_to_the_exact_one() {
    for bits in (0x0080_0000..0x7f80_0000).step_by(4_093) {
        let x = f32::from_bits(bits);
        let exact = f64::from(x).sqrt();
        let error = (f64::from(square_root(x)) / exact - 1.0).abs();
        assert!(error < 2e-6, "the relative error at {x} is {error}");
    }
}
