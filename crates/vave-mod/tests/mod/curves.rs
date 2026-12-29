use vave_mod::{Curve, Norm, Sum};

const CURVES: [(Curve, f32, f32); 6] = [
    (
        Curve::Linear {
            min: -24.0,
            max: 24.0,
        },
        -24.0,
        24.0,
    ),
    (
        Curve::Exponential {
            min: 20.0,
            octaves: 10.0,
        },
        20.0,
        20_480.0,
    ),
    (
        Curve::Exponential {
            min: 0.01,
            octaves: 11.965_784,
        },
        0.01,
        40.0,
    ),
    (
        Curve::Decibels {
            min: -60.0,
            max: 6.020_6,
        },
        0.0,
        2.0,
    ),
    (Curve::Square { max: 10.0 }, 0.0, 10.0),
    (Curve::Choices(&["A", "B", "C"]), 0.0, 2.0),
];

#[test]
fn curves_rise_from_their_first_to_their_last_value() {
    for (curve, first, last) in CURVES {
        let start = curve.apply(Sum::from(Norm::ZERO));
        let end = curve.apply(Sum::from(Norm::ONE));
        assert!((start - first).abs() <= 1e-5 * first.abs(), "{curve:?}");
        assert!((end - last).abs() <= 1e-5 * last.abs(), "{curve:?}");
        let mut previous = start;
        for steps in 0..=32_768 {
            let value = curve.apply(Sum::from(Norm::new(steps).unwrap()));
            assert!(value >= previous, "{curve:?} falls at {steps}");
            previous = value;
        }
    }
}

#[test]
fn a_gain_curve_is_even_in_decibels() {
    let curve = Curve::Decibels {
        min: -60.0,
        max: 0.0,
    };
    let gain = curve.apply(Sum::from(Norm::HALF));
    assert!(
        (20.0 * gain.log10() + 30.0).abs() < 1e-4,
        "the gain is {gain}"
    );
}

#[test]
fn a_sum_that_is_no_number_gives_the_lowest_value() {
    for (curve, first, last) in CURVES {
        for sum in [f32::NAN, f32::NEG_INFINITY, -0.5, -0.0] {
            assert!((curve.apply(Sum::new(sum)) - first).abs() <= 1e-5 * first.abs());
        }
        for sum in [f32::INFINITY, 1.5] {
            assert!((curve.apply(Sum::new(sum)) - last).abs() <= 1e-5 * last.abs());
        }
    }
}

#[test]
fn a_curve_gives_the_place_of_each_of_its_values() {
    for (curve, first, last) in CURVES {
        let is_choice = matches!(curve, Curve::Choices(_));
        for steps in (0..=32_768).step_by(64) {
            let place = Norm::new(steps).unwrap();
            let value = curve.apply(Sum::from(place));
            let back = curve.place_of(value);
            if is_choice {
                assert!((curve.apply(Sum::new(back)) - value).abs() < 1e-6);
            } else {
                assert!((back - place.to_f32()).abs() < 2e-4, "{curve:?} at {steps}");
            }
        }
        if !is_choice {
            assert!(curve.place_of(first - 1.0) < 1e-6, "{curve:?}");
            assert!(curve.place_of(last + 1.0) > 1.0 - 1e-6, "{curve:?}");
        }
        assert!(curve.place_of(f32::NAN) < 1e-6);
    }
    let flat = Curve::Linear { min: 2.0, max: 2.0 };
    assert!((0.0..=1.0).contains(&flat.place_of(2.0)));
}
