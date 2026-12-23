use vave_dsp::decibels_to_gain;

#[test]
fn decibels_give_the_exact_factor_to_a_thousandth_of_a_decibel() {
    for step in -2000..=400_i16 {
        let decibels = f32::from(step) / 10.0;
        let level = 20.0 * f64::from(decibels_to_gain(decibels)).log10();
        let error = (level - f64::from(decibels)).abs();
        assert!(error < 0.001, "{decibels} dB is off by {error} dB");
    }
}
