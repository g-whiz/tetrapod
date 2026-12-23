use vave_dsp::sine;

use crate::{
    TICK_SECONDS,
    cycles::Cycles,
    modulator::{ClockSettings, LfoSettings},
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Shape {
    Sine,
    Triangle,
    Saw,
    Square,
}

/// The time of a modulator that repeats, in its own cycles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    cycles: Cycles,
    ticks: u32,
}

impl Clock {
    pub(crate) const START: Self = Self::starting_at(Cycles::ZERO);

    pub(crate) const fn starting_at(cycles: Cycles) -> Self {
        Self { cycles, ticks: 0 }
    }

    pub(crate) const fn cycles(&self) -> Cycles {
        self.cycles
    }

    /// Moves one tick ahead, or to the place that `song` gives for a synchronized
    /// clock.
    pub(crate) fn advance(&mut self, settings: &ClockSettings, song: Cycles) {
        self.ticks = self.ticks.saturating_add(1);
        self.cycles = match settings.ratio {
            Some(ratio) => song.scaled(ratio),
            None => self.cycles.plus(settings.step),
        };
    }

    /// Returns the wave from -1 to 1.
    pub(crate) fn wave(&self, settings: &LfoSettings) -> f32 {
        let LfoSettings { phase, skew, .. } = *settings;
        let place = Cycles::fraction_of(self.cycles.fraction.wrapping_add(turn(phase)));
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

    /// Returns the factor from 0 to 1 of a fade-in that takes `seconds`.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a fade is over long before the count needs more than 24 bits"
    )]
    pub(crate) fn fade(&self, seconds: f32) -> f32 {
        let elapsed = self.ticks as f32 * TICK_SECONDS;
        if elapsed < seconds {
            elapsed / seconds
        } else {
            1.0
        }
    }

    /// Returns the value of the current step, which `value_at` gives for its
    /// index. The value of the step before it goes over into it during the part
    /// `slew` of the cycle. The index starts again after `count` steps, or never
    /// when `count` is 0.
    pub(crate) fn step(&self, count: u32, slew: f32, value_at: impl Fn(u32) -> f32) -> f32 {
        let index = |step: u32| step.checked_rem(count).unwrap_or(step);
        let current = value_at(index(self.cycles.whole));
        let place = Cycles::fraction_of(self.cycles.fraction);
        if place < slew {
            let before = match (self.cycles.whole, count) {
                (0, 0) => 0,
                (0, count) => count - 1,
                (step, _) => step - 1,
            };
            let previous = value_at(index(before));
            previous + (current - previous) * (place / slew)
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
fn turn(turns: f32) -> u32 {
    ((turns * 16_777_216.0) as u32) << 8
}
