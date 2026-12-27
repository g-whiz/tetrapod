use crate::Norm;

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
    /// Starts a sum with the base value, or with the value of a lane, which
    /// replaces it.
    #[must_use]
    pub const fn new(base: f32) -> Self {
        Self(base)
    }

    /// Adds the value of a note.
    #[must_use]
    #[inline]
    pub fn offset(self, value: f32) -> Self {
        Self(self.0 + value)
    }

    /// Adds `amount` times `source`, and also times `scaling` if there is one.
    #[must_use]
    #[inline]
    pub fn connection(self, amount: f32, source: f32, scaling: Option<f32>) -> Self {
        let product = amount * source;
        Self(self.0 + scaling.map_or(product, |scaling| product * scaling))
    }

    /// Returns the sum without a limit.
    #[must_use]
    pub const fn unlimited(self) -> f32 {
        self.0
    }

    /// Returns whether both sums are the same, bit for bit.
    #[inline]
    pub(crate) const fn has_bits_of(self, other: Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }

    /// Returns the sum limited to the range from 0 to 1, and 0 for a NaN.
    #[must_use]
    #[inline]
    pub fn limited(self) -> f32 {
        let sum = if self.0 > 0.0 { self.0 } else { 0.0 };
        if sum < 1.0 { sum } else { 1.0 }
    }
}

impl From<Norm> for Sum {
    fn from(value: Norm) -> Self {
        Self(value.to_f32())
    }
}
