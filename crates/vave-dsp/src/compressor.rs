//! A compressor, which turns loud passages down, and its parameters.

use crate::{
    Ramp, SAMPLE_RATE, TICK_FRAMES, decibels::gain_to_decibels, decibels_to_gain,
    parameter::parameter,
};

parameter! {
    /// The level above which a compressor turns the signal down, from -60 to 0
    /// dBFS, which are decibels relative to full scale.
    Threshold as decibels from -60.0 to 0.0
}

parameter! {
    /// The number of decibels by which the input rises above the threshold for
    /// each decibel at the output, from 1 to 20.
    ///
    /// At 1, the compressor changes nothing.
    Ratio as value from 1.0 to 20.0
}

parameter! {
    /// The width of the range around the threshold in which the ratio sets in
    /// gradually, from 0 to 24 dB.
    Knee as decibels from 0.0 to 24.0
}

parameter! {
    /// The time constant with which the gain falls, from 1 to 200 ms.
    ///
    /// After this time, 63% of a sudden change has taken effect.
    Attack as milliseconds from 1.0 to 200.0
}

parameter! {
    /// The time constant with which the gain recovers, from 10 to 2,000 ms.
    ///
    /// After this time, 63% of a sudden change has taken effect.
    Release as milliseconds from 10.0 to 2_000.0
}

parameter! {
    /// The gain after the compression, from 0 to 24 dB.
    Makeup as decibels from 0.0 to 24.0
}

/// The number of frames that share one computation of the gain.
const GROUP_FRAMES: u16 = 8;

/// The number of groups over which a new makeup gain sets in.
const MAKEUP_GROUPS: u16 = TICK_FRAMES / GROUP_FRAMES;

const _: () = assert!(
    TICK_FRAMES.is_multiple_of(GROUP_FRAMES),
    "a control tick holds a whole number of groups"
);

/// A stereo compressor.
///
/// It measures the level of the louder channel and turns both down by the same
/// amount, so the stereo image keeps its place. Every 8 frames it takes the highest
/// peak since the last time, computes the gain from it, and moves there in a
/// straight line over the next 8 frames. A peak therefore acts up to 7 frames
/// late, which adds up to 0.16 ms to the attack.
///
/// # Examples
///
/// ```
/// use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};
///
/// let mut compressor = Compressor::new(
///     Threshold::new(-20.0)?,
///     Ratio::new(2.0)?,
///     Knee::new(0.0)?,
///     Attack::new(1.0)?,
///     Release::new(100.0)?,
///     Makeup::new(0.0)?,
/// );
/// let (mut left, mut right) = ([1.0; 1024], [0.5; 1024]);
/// compressor.process(&mut left, &mut right);
/// assert!((left[1023] - 0.316).abs() < 0.001, "10 dB less");
/// assert!((right[1023] - 0.158).abs() < 0.001, "10 dB less");
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Compressor {
    settings: Settings,
    makeup: Ramp,
    peak: f32,
    reduction: f32,
    gain: Ramp,
}

#[derive(Clone, Copy, Debug)]
struct Settings {
    threshold: f32,
    slope: f32,
    knee: f32,
    attack: f32,
    release: f32,
}

impl Compressor {
    /// Creates a compressor that has heard only silence.
    #[must_use]
    pub fn new(
        threshold: Threshold,
        ratio: Ratio,
        knee: Knee,
        attack: Attack,
        release: Release,
        makeup: Makeup,
    ) -> Self {
        Self {
            settings: Settings::new(threshold, ratio, knee, attack, release),
            makeup: Ramp::new(makeup.decibels()),
            peak: 0.0,
            reduction: 0.0,
            gain: Ramp::new(decibels_to_gain(makeup.decibels())),
        }
    }

    /// Changes the parameters and goes on from the current gain.
    ///
    /// The makeup gain moves to its new value over [`TICK_FRAMES`] frames. All other changes
    /// act through the attack and the release, so none of them makes the gain
    /// jump. The function is safe to call in the audio path. It costs four
    /// divisions and no other function.
    pub fn set(
        &mut self,
        threshold: Threshold,
        ratio: Ratio,
        knee: Knee,
        attack: Attack,
        release: Release,
        makeup: Makeup,
    ) {
        self.settings = Settings::new(threshold, ratio, knee, attack, release);
        self.makeup.set_target(makeup.decibels(), MAKEUP_GROUPS);
    }

    /// Compresses one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, mut left: &mut [f32], mut right: &mut [f32]) {
        while self.gain.is_ramping()
            && let (Some(left), Some(right)) =
                (left.split_off_first_mut(), right.split_off_first_mut())
        {
            self.peak = louder(key(*left, *right), self.peak);
            amplify(&mut self.gain, left, right);
        }
        let (left_groups, left_rest) = left.as_chunks_mut::<{ GROUP_FRAMES as usize }>();
        let (right_groups, right_rest) = right.as_chunks_mut::<{ GROUP_FRAMES as usize }>();
        for ([first_left, left @ ..], [first_right, right @ ..]) in
            left_groups.iter_mut().zip(right_groups)
        {
            self.advance(first_left, first_right);
            let (mut gain, mut peak) = (self.gain, self.peak);
            for (left, right) in left.iter_mut().zip(right) {
                peak = louder(key(*left, *right), peak);
                amplify(&mut gain, left, right);
            }
            (self.gain, self.peak) = (gain, peak);
        }
        for (left, right) in left_rest.iter_mut().zip(right_rest) {
            self.advance(left, right);
        }
    }

    /// Compresses one frame, which may be the first of a group.
    #[inline]
    fn advance(&mut self, left: &mut f32, right: &mut f32) {
        self.peak = louder(key(*left, *right), self.peak);
        if !self.gain.is_ramping() {
            self.start_group();
        }
        amplify(&mut self.gain, left, right);
    }

    /// Sets the gain for the next group and forgets the peak.
    fn start_group(&mut self) {
        let level = gain_to_decibels(self.peak);
        self.peak = 0.0;
        let goal = self.settings.reduction(level);
        let rate = if goal > self.reduction {
            self.settings.attack
        } else {
            self.settings.release
        };
        self.reduction += rate * (goal - self.reduction);
        let gain = decibels_to_gain(self.makeup.advance() - self.reduction);
        self.gain.set_target(gain, GROUP_FRAMES);
    }
}

/// Returns the level of a frame.
#[inline]
fn key(left: f32, right: f32) -> f32 {
    louder(left.abs(), right.abs())
}

#[inline]
fn amplify(gain: &mut Ramp, left: &mut f32, right: &mut f32) {
    let gain = gain.advance();
    *left *= gain;
    *right *= gain;
}

impl Settings {
    fn new(
        threshold: Threshold,
        ratio: Ratio,
        knee: Knee,
        attack: Attack,
        release: Release,
    ) -> Self {
        Self {
            threshold: threshold.decibels(),
            slope: 1.0 - 1.0 / ratio.value(),
            knee: knee.decibels(),
            attack: rate(attack.milliseconds()),
            release: rate(release.milliseconds()),
        }
    }

    /// Returns by how many decibels a constant `level` is turned down.
    fn reduction(&self, level: f32) -> f32 {
        let over = level - self.threshold;
        let inside = over + 0.5 * self.knee;
        if inside <= 0.0 {
            0.0
        } else if inside < self.knee {
            self.slope * inside * inside / (2.0 * self.knee)
        } else {
            self.slope * over
        }
    }
}

/// Returns the share of the remaining way that the gain moves in one group.
///
/// With n groups in the time constant, the exact share is 1 - exp(-1/n). The
/// fraction 1/(n + 1/2) keeps the time constant within 0.3% from 1 ms up and
/// loses no digits when n is large.
fn rate(milliseconds: f32) -> f32 {
    const GROUPS_PER_MILLISECOND: f32 = SAMPLE_RATE / 8000.0;
    1.0 / (milliseconds * GROUPS_PER_MILLISECOND + 0.5)
}

/// Returns the larger number, or `b` when `a` is a NaN.
#[inline]
fn louder(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}
