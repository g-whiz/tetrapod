/// A parameter value that moves to its target in a straight line, one step
/// for each sample.
///
/// Each value is computed from the target and the number of samples left, so
/// rounding errors do not add up over a long ramp and the last value is exactly
/// the target. Every value given to a ramp must be finite.
///
/// # Examples
///
/// ```
/// use vave_dsp::Ramp;
///
/// let mut cutoff = Ramp::new(100.0);
/// cutoff.set_target(200.0, 2);
/// assert_eq!(cutoff.advance(), 150.0);
/// assert_eq!(cutoff.advance(), 200.0);
/// assert!(!cutoff.is_ramping());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Ramp {
    target: f32,
    step: f32,
    remaining: u16,
}

impl Ramp {
    /// Creates a ramp that rests at `value`.
    #[must_use]
    pub const fn new(value: f32) -> Self {
        Self {
            target: value,
            step: 0.0,
            remaining: 0,
        }
    }

    /// Starts a ramp from the current value that reaches `target` after
    /// `samples` calls to [`advance`](Self::advance).
    ///
    /// A ramp that is still moving turns towards the new target from where it
    /// is. With `samples` 0, the value changes to `target` at once.
    pub fn set_target(&mut self, target: f32, samples: u16) {
        self.step = if samples == 0 {
            0.0
        } else {
            (target - self.value()) / f32::from(samples)
        };
        self.target = target;
        self.remaining = samples;
    }

    /// Moves one sample ahead and returns the new value.
    pub fn advance(&mut self) -> f32 {
        self.remaining = self.remaining.saturating_sub(1);
        self.value()
    }

    /// Returns the current value.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.target - self.step * f32::from(self.remaining)
    }

    /// Returns whether the value has yet to reach its target.
    #[must_use]
    pub const fn is_ramping(&self) -> bool {
        self.remaining > 0
    }
}
