use core::fmt::Debug;

use vave_dsp::RangeError;

/// Checks that a parameter keeps every value from `min` to `max` and refuses
/// all others.
pub(crate) fn assert_range<T: Debug>(
    new: impl Fn(f32) -> Result<T, RangeError>,
    get: impl Fn(T) -> f32,
    min: f32,
    max: f32,
) {
    for value in [min, f32::midpoint(min, max), max] {
        let kept = new(value).map(&get);
        assert_eq!(kept, Ok(value), "{value} is in the range");
    }
    for value in [
        min.next_down(),
        max.next_up(),
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::NAN,
        -f32::NAN,
    ] {
        assert!(new(value).is_err(), "{value} is accepted");
    }
}

#[test]
#[should_panic(expected = "NaN is accepted")]
fn a_parameter_that_accepts_nan_is_detected() {
    let new = |value: f32| {
        if value < 0.0 || value > 1.0 {
            Err(vave_dsp::Frequency::new(0.0).unwrap_err())
        } else {
            Ok(value)
        }
    };
    assert_range(new, |value| value, 0.0, 1.0);
}

#[test]
#[should_panic(expected = "1 is in the range")]
fn a_range_without_its_end_is_detected() {
    let new = |value: f32| {
        if (0.0..1.0).contains(&value) {
            Ok(value)
        } else {
            Err(vave_dsp::Frequency::new(0.0).unwrap_err())
        }
    };
    assert_range(new, |value| value, 0.0, 1.0);
}
