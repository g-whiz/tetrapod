use core::f32::consts::PI;

use super::Tone;
use crate::{SAMPLE_RATE, TICK_FRAMES, decibels_to_gain, one_pole, ramp::Ramps, tan};

/// The frequency in hertz whose level stays the same.
const PIVOT: f32 = 1000.0;

/// A filter that raises the treble and lowers the bass by the same amount, or the other way
/// round.
#[derive(Clone, Debug)]
pub(super) struct Tilt {
    /// The part of the way to the input that the low-pass goes in half a frame, the gain of
    /// the treble, and the gain of the bass above it.
    shape: Ramps<3, TICK_FRAMES>,
    lows: [f32; 2],
    /// Whether the low-pass has not followed the signal, because the filter was level. It then
    /// starts from the next sample.
    is_behind: bool,
}

impl Tilt {
    pub(super) fn new(tone: Tone) -> Self {
        Self {
            shape: Ramps::new(shape(tone)),
            lows: [0.0; 2],
            is_behind: false,
        }
    }

    pub(super) fn set(&mut self, tone: Tone) {
        self.is_behind |= self.is_level();
        self.shape.set_target(shape(tone));
    }

    /// Returns whether the filter leaves a signal as it is.
    pub(super) fn is_level(&self) -> bool {
        let [_, _, bass] = self.shape.target();
        bass == 0.0 && self.shape.moving_frames(1) == 0
    }

    /// Filters both channels in place, unless the filter is level.
    pub(super) fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.is_level() {
            return;
        }
        if self.is_behind
            && let ([left, ..], [right, ..]) = (&*left, &*right)
        {
            self.lows = [*left, *right];
            self.is_behind = false;
        }
        let [mut left_low, mut right_low] = self.lows;
        self.shape.each_frame(left, right, |left, right, shape| {
            tilt(left, &mut left_low, shape);
            tilt(right, &mut right_low, shape);
        });
        self.lows = [left_low, right_low];
    }
}

#[inline]
fn tilt(sample: &mut f32, state: &mut f32, [part, treble, bass]: [f32; 3]) {
    let low = one_pole::step(part, *sample, state);
    *sample = treble * *sample + bass * low;
}

/// Returns the shape whose level at [`PIVOT`] is 1. The filter turns at another frequency,
/// because its gains are not the same on both sides of it.
fn shape(tone: Tone) -> [f32; 3] {
    let treble = decibels_to_gain(tone.decibels());
    let angle = tan(PI * PIVOT / SAMPLE_RATE * treble);
    let bass = 1.0 / treble;
    [one_pole::part(angle), treble, bass - treble]
}
