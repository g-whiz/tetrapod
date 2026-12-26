use core::f64::consts::PI;

use vave_app::{Dimmer, pulse_brightness};

const PULSE_MILLIS: u32 = 2_048;
/// The most sweeps after which a pattern of a pulse repeats.
const LONGEST_PATTERN: u16 = 7;

/// The lightness that the eye sees, from 0 to 100, as the CIE defines L*.
fn lightness(brightness: u16) -> f64 {
    let luminance = f64::from(brightness) / f64::from(Dimmer::FULL);
    116.0 * luminance.cbrt() - 16.0
}

/// Every brightness that a pulse may use.
fn allowed() -> impl Iterator<Item = u16> {
    let fractions =
        (1..=LONGEST_PATTERN).flat_map(|sweeps| (1..=sweeps).map(move |lit| (lit, sweeps)));
    fractions
        .map(|(lit, sweeps)| Dimmer::FULL / sweeps * lit)
        .filter(|brightness| *brightness >= Dimmer::FULL / 4)
}

#[test]
fn a_pulse_takes_the_brightness_closest_to_an_even_rise_and_fall() {
    let [darkest, brightest] = [Dimmer::FULL / 4, Dimmer::FULL].map(lightness);
    for millis in 0..2 * PULSE_MILLIS {
        let step = f64::from(millis / 32) + 0.5;
        let height = (1.0 - (step / 32.0 * PI).cos()) / 2.0;
        let wanted = darkest + (brightest - darkest) * height;
        let distance = |brightness: u16| (lightness(brightness) - wanted).abs();
        let found = pulse_brightness(millis);
        assert!(allowed().any(|brightness| brightness == found), "{found}");
        assert!(
            allowed().all(|other| distance(found) <= distance(other) + 1e-9),
            "{found} at {millis} ms"
        );
    }
}

#[test]
fn every_brightness_of_a_pulse_repeats_within_seven_sweeps() {
    for brightness in allowed() {
        let mut dimmer = Dimmer::default();
        let sweeps: Vec<bool> = (0..420).map(|_| dimmer.is_lit(brightness)).collect();
        let lit = sweeps.iter().filter(|is_lit| **is_lit).count();
        assert_eq!(lit, usize::from(brightness));
        let repeats = |length: usize| sweeps.iter().zip(&sweeps[length..]).all(|(a, b)| a == b);
        assert!(
            (1..=usize::from(LONGEST_PATTERN)).any(repeats),
            "{brightness}"
        );
    }
}

#[test]
fn a_pulse_is_never_dark_for_more_than_three_sweeps() {
    let mut dimmer = Dimmer::default();
    let mut dark = 0;
    for sweep in 0..10_000_u32 {
        let is_lit = dimmer.is_lit(pulse_brightness(sweep * 11 / 5));
        dark = if is_lit { 0 } else { dark + 1 };
        assert!(dark <= 3, "sweep {sweep}");
    }
}

#[test]
fn no_light_and_too_much_light_keep_their_ends() {
    let mut dimmer = Dimmer::default();
    for _ in 0..1_000 {
        assert!(!dimmer.is_lit(0));
        assert!(dimmer.is_lit(u16::MAX));
    }
}
