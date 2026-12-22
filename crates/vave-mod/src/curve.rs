use vave_dsp::exp2;

use crate::Sum;

const DECIBELS_PER_OCTAVE: f32 = 6.020_6;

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
        let x = sum.limited();
        match self {
            Self::Linear { min, max } => min + (max - min) * x,
            Self::Exponential { min, octaves } => min * exp2(octaves * x),
            Self::Decibels { min, max } => {
                if x > 0.0 {
                    exp2((min + (max - min) * x) * (1.0 / DECIBELS_PER_OCTAVE))
                } else {
                    0.0
                }
            }
            Self::Square { max } => max * x * x,
            Self::Choices(names) => entry(x, names.len()),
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

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a list has at most 128 names, and the product lies between 0 and that number"
)]
fn entry(x: f32, count: usize) -> f32 {
    let entry = (x * count as f32) as u8;
    f32::from(entry).min(count.saturating_sub(1) as f32)
}
