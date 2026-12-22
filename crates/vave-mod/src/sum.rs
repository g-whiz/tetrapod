use crate::{LaneMode, Norm};

/// The sum of everything that moves one parameter, before the limit.
///
/// The sum may leave the range from 0 to 1, so that one modulator can bring back
/// what another has pushed out. Only [`limited`](Self::limited) limits it. All
/// functions are safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_mod::Sum;
///
/// let sum = Sum::new(0.75).offset(0.5).connection(-1.0, 0.5, None);
/// assert_eq!(sum.limited(), 0.75);
/// assert_eq!(sum.offset(f32::NAN).limited(), 0.0);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sum(f32);

impl Sum {
    /// Starts a sum with the base value.
    #[must_use]
    pub const fn new(base: f32) -> Self {
        Self(base)
    }

    /// Applies a lane whose value now is `value`, from 0 to 1.
    #[must_use]
    pub fn lane(self, value: f32, mode: LaneMode) -> Self {
        match mode {
            LaneMode::Replace => Self(value),
            LaneMode::Add => Self(self.0 + (2.0 * value - 1.0)),
        }
    }

    /// Adds the value of a note.
    #[must_use]
    pub fn offset(self, value: f32) -> Self {
        Self(self.0 + value)
    }

    /// Adds `amount` times `source`, and also times `scaling` if there is one.
    #[must_use]
    pub fn connection(self, amount: f32, source: f32, scaling: Option<f32>) -> Self {
        let product = amount * source;
        Self(self.0 + scaling.map_or(product, |scaling| product * scaling))
    }

    /// Returns the sum without a limit.
    #[must_use]
    pub const fn unlimited(self) -> f32 {
        self.0
    }

    /// Returns the sum limited to the range from 0 to 1, and 0 for a NaN.
    #[must_use]
    pub fn limited(self) -> f32 {
        if self.0 > 0.0 {
            if self.0 < 1.0 { self.0 } else { 1.0 }
        } else {
            0.0
        }
    }
}

impl From<Norm> for Sum {
    fn from(value: Norm) -> Self {
        Self(value.to_f32())
    }
}
