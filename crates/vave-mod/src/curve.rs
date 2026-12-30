use vave_dsp::{decibels_to_gain, exp2, log2, square_root};

use crate::Sum;

/// How a value from 0 to 1 becomes the value that an engine uses.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// A straight line, such as for the position between left and right.
    Linear {
        /// The value at 0.
        min: f32,
        /// The value at 1.
        max: f32,
    },
    /// The same musical interval for each step, such as for a frequency.
    Exponential {
        /// The value at 0, which is above 0.
        min: f32,
        /// The number of times that the value doubles between 0 and 1.
        octaves: f32,
    },
    /// A gain factor that is even in decibels, and 0 at 0.
    Decibels {
        /// The level just above 0, in decibels.
        min: f32,
        /// The level at 1, in decibels.
        max: f32,
    },
    /// A square, for times that start at 0.
    Square {
        /// The value at 1.
        max: f32,
    },
    /// The number of an entry of a list of names, counted from 0.
    Choices(&'static [&'static str]),
}

impl Curve {
    /// Limits `sum` and returns the value of the curve there.
    ///
    /// The result is finite for every sum. The function is safe to call in the
    /// audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{Curve, Sum};
    ///
    /// let cutoff = Curve::Exponential { min: 20.0, octaves: 10.0 };
    /// assert_eq!(cutoff.apply(Sum::new(0.5)), 640.0);
    /// ```
    #[must_use]
    pub fn apply(self, sum: Sum) -> f32 {
        PreparedCurve::new(self).apply(sum)
    }

    /// Returns the place from 0 to 1 at which the curve has this value, the reverse of
    /// [`apply`](Self::apply). A value outside the curve gives the nearest end.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::Curve;
    ///
    /// let cutoff = Curve::Exponential { min: 20.0, octaves: 10.0 };
    /// assert!((cutoff.place_of(640.0) - 0.5).abs() < 0.000_1);
    /// ```
    #[must_use]
    pub fn place_of(self, value: f32) -> f32 {
        /// The octaves of a gain for each decibel.
        const OCTAVES: f32 = 1.0 / 6.020_6;
        let part = |value: f32, min: f32, max: f32| (value - min) / (max - min);
        let place = match self {
            Self::Linear { min, max } => part(value, min, max),
            Self::Exponential { min, octaves } if value > 0.0 => log2(value / min) / octaves,
            Self::Decibels { min, max } if value > 0.0 => {
                part(log2(value), min * OCTAVES, max * OCTAVES)
            }
            Self::Square { max } if value > 0.0 => square_root(value / max),
            Self::Choices(names) => {
                let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
                (value + 0.5) / f32::from(count)
            }
            Self::Exponential { .. } | Self::Decibels { .. } | Self::Square { .. } => 0.0,
        };
        if place.is_nan() {
            0.0
        } else {
            place.clamp(0.0, 1.0)
        }
    }

    pub(crate) const fn is_valid(self) -> bool {
        match self {
            Self::Linear { min, max } => (max - min).is_finite(),
            Self::Exponential { min, octaves } => {
                min >= 0.001 && min <= 100_000.0 && octaves > 0.0 && octaves <= 16.0
            }
            Self::Decibels { min, max } => min >= -200.0 && min < max && max <= 40.0,
            Self::Square { max } => max > 0.0 && max.is_finite(),
            Self::Choices(names) => !names.is_empty() && names.len() <= 128,
        }
    }
}

/// A curve whose factors are computed, for use at each control tick.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PreparedCurve {
    Linear { min: f32, range: f32 },
    Exponential { min: f32, octaves: f32 },
    Decibels { min: f32, range: f32 },
    Square { max: f32 },
    Choices { count: f32 },
}

impl PreparedCurve {
    pub(crate) const ZERO: Self = Self::Square { max: 0.0 };

    #[expect(clippy::cast_precision_loss, reason = "a list has at most 128 names")]
    pub(crate) const fn new(curve: Curve) -> Self {
        match curve {
            Curve::Linear { min, max } => Self::Linear {
                min,
                range: max - min,
            },
            Curve::Exponential { min, octaves } => Self::Exponential { min, octaves },
            Curve::Decibels { min, max } => Self::Decibels {
                min,
                range: max - min,
            },
            Curve::Square { max } => Self::Square { max },
            Curve::Choices(names) => Self::Choices {
                count: names.len() as f32,
            },
        }
    }

    /// Returns the value of the parameter for `sum`.
    #[inline]
    pub(crate) fn apply(self, sum: Sum) -> f32 {
        let x = sum.limited();
        match self {
            Self::Linear { min, range } => min + range * x,
            Self::Exponential { min, octaves } => min * exp2(octaves * x),
            Self::Decibels { min, range } => {
                if x > 0.0 {
                    decibels_to_gain(min + range * x)
                } else {
                    0.0
                }
            }
            Self::Square { max } => max * x * x,
            Self::Choices { count } => entry(x, count),
        }
    }

    /// Writes the value of the parameter for each of `sums` over `values`.
    ///
    /// Each kind of curve has its own loop, so the kind is chosen once for all of
    /// them.
    #[inline]
    pub(crate) fn apply_each(self, sums: impl Iterator<Item = Sum>, values: &mut [f32]) {
        let pairs = values.iter_mut().zip(sums);
        match self {
            Self::Linear { min, range } => {
                let curve = Self::Linear { min, range };
                pairs.for_each(|(value, sum)| *value = curve.apply(sum));
            }
            Self::Exponential { min, octaves } => {
                let curve = Self::Exponential { min, octaves };
                pairs.for_each(|(value, sum)| *value = curve.apply(sum));
            }
            Self::Decibels { min, range } => {
                let curve = Self::Decibels { min, range };
                pairs.for_each(|(value, sum)| *value = curve.apply(sum));
            }
            Self::Square { max } => {
                let curve = Self::Square { max };
                pairs.for_each(|(value, sum)| *value = curve.apply(sum));
            }
            Self::Choices { count } => {
                let curve = Self::Choices { count };
                pairs.for_each(|(value, sum)| *value = curve.apply(sum));
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a list has at most 128 names, and the product lies between 0 and that number"
)]
fn entry(x: f32, count: f32) -> f32 {
    let entry = (x * count) as u8;
    f32::from(entry).min((count - 1.0).max(0.0))
}
