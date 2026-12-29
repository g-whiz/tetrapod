use vave_dsp::sine;

use crate::{
    cycles::{Cycles, Ratio},
    modulator::LfoSettings,
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Shape {
    Sine,
    Triangle,
    Saw,
    Square,
}

/// How the clocks of a slot move in a control tick.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Movement {
    /// Each clock goes on by this part of a cycle, in units of 2 to the power of
    /// -32.
    By(u32),
    /// All clocks reach the same place.
    To(Cycles),
    /// Each clock reaches the place that the song gives since the start of its
    /// note.
    SinceNote { position: Cycles, ratio: Ratio },
}

/// The time of a modulator that repeats, in its own cycles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    cycles: Cycles,
}

impl Clock {
    pub(crate) const START: Self = Self::starting_at(Cycles::ZERO);

    pub(crate) const fn starting_at(cycles: Cycles) -> Self {
        Self { cycles }
    }

    pub(crate) const fn cycles(self) -> Cycles {
        self.cycles
    }

    /// Moves one tick ahead, for a clock whose note started at `note_start`.
    #[inline]
    pub(crate) fn advance(&mut self, movement: &Movement, note_start: Cycles) {
        self.cycles = match *movement {
            Movement::By(step) => self.cycles.plus(step),
            Movement::To(cycles) => cycles,
            Movement::SinceNote { position, ratio } => position.since(note_start).scaled(ratio),
        };
    }

    /// Returns the wave from -1 to 1.
    #[inline]
    pub(crate) fn wave(self, settings: &LfoSettings) -> f32 {
        let LfoSettings { phase, skew, .. } = *settings;
        let place = Cycles::fraction_of(self.cycles.fraction.wrapping_add(phase));
        let bent = if place < skew {
            0.5 * place / skew
        } else {
            0.5 + 0.5 * (place - skew) / (1.0 - skew)
        };
        match settings.shape {
            Shape::Sine => sine(turn(bent)),
            Shape::Triangle => {
                if bent < 0.25 {
                    4.0 * bent
                } else if bent < 0.75 {
                    2.0 - 4.0 * bent
                } else {
                    4.0 * bent - 4.0
                }
            }
            Shape::Saw => 2.0 * bent - 1.0,
            Shape::Square => {
                if bent < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        }
    }

    /// Returns the value of the current step, which `value_at` gives for its
    /// index. The value of the step before it goes over into it during the part
    /// `slew` of the cycle. The index starts again after `count` steps, which is at
    /// least 1.
    #[inline]
    pub(crate) fn step(self, count: u32, slew: f32, value_at: impl Fn(u32) -> f32) -> f32 {
        let index = |step: u32| {
            if step < count {
                step
            } else {
                step.checked_rem(count).unwrap_or(step)
            }
        };
        let step = self.cycles.whole;
        let current = value_at(index(step));
        self.glide(slew, current, || {
            value_at(index(step.checked_sub(1).unwrap_or(count - 1)))
        })
    }

    /// Returns `current`, into which the value that `previous` gives goes over during the
    /// part `share` of the cycle.
    #[inline]
    pub(super) fn glide(self, share: f32, current: f32, previous: impl FnOnce() -> f32) -> f32 {
        let place = Cycles::fraction_of(self.cycles.fraction);
        if place < share {
            let previous = previous();
            previous + (current - previous) * (place / share)
        } else {
            current
        }
    }
}

/// Returns the phase of `turns`, which lies between 0 and 1.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the product lies between 0 and 2 to the power of 24"
)]
#[inline]
pub(super) fn turn(turns: f32) -> u32 {
    ((turns * 16_777_216.0) as u32) << 8
}
