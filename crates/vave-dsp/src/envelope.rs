//! An amplitude envelope, which is the course of the level of a note, and its
//! parameters.

use crate::{SAMPLE_RATE, parameter::parameter};

parameter! {
    /// The time in which an envelope rises from 0 to 1, from 0.001 to 10 seconds.
    Attack as seconds from 0.001 to 10.0
}

parameter! {
    /// The time in which the distance to the sustain level falls by 60 dB, from 0.002
    /// to 10 seconds.
    Decay as seconds from 0.002 to 10.0
}

parameter! {
    /// The level at which a held note rests, from 0 to 1.
    Sustain as value from 0.0 to 1.0
}

parameter! {
    /// The time in which a released note falls by 60 dB, from 0.03 to 10 seconds.
    Release as seconds from 0.03 to 10.0
}

/// The level of -80 dB, below which a fall to 0 ends.
const END: f32 = 0.000_1;

/// The level of a voice from the start of its note to the end of its sound.
///
/// The attack is a straight line to 1. The decay to the sustain level and the release
/// to 0 fall fast at first and then ever more slowly. A fall to 0 ends below -80 dB
/// with a level of exactly 0. This holds for a release, and for a decay with a sustain
/// level of 0.
///
/// # Examples
///
/// ```
/// use vave_dsp::envelope::{Attack, Decay, Envelope, Release, Sustain};
///
/// let mut envelope = Envelope::new(
///     Attack::new(0.001)?,
///     Decay::new(0.01)?,
///     Sustain::new(0.5)?,
///     Release::new(0.03)?,
/// );
/// envelope.start();
/// let mut block = [1.0; 2048];
/// envelope.process(&mut block);
/// assert_eq!((block[21], block[43], block[2047]), (0.5, 1.0, 0.5));
///
/// envelope.release();
/// envelope.process(&mut block);
/// assert!(envelope.is_finished());
/// assert_eq!(block[2047], 0.0);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    settings: Settings,
    stage: Stage,
}

#[derive(Clone, Copy, Debug)]
struct Settings {
    attack: Attack,
    decay: Decay,
    sustain: Sustain,
    release: Release,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Attack(Rise),
    /// The part of a decay above a level of 1.
    Excess(Fall),
    Decay(Fall),
    Release(Fall),
    Finished,
}

impl Envelope {
    /// Creates an envelope that is silent until [`start`](Self::start).
    #[must_use]
    pub const fn new(attack: Attack, decay: Decay, sustain: Sustain, release: Release) -> Self {
        Self {
            settings: Settings {
                attack,
                decay,
                sustain,
                release,
            },
            stage: Stage::Finished,
        }
    }

    /// Changes the parameters from the next frame on and keeps the present level.
    ///
    /// The function is safe to call in the audio path. It divides only when the time of
    /// the present stage changes.
    pub fn set(&mut self, attack: Attack, decay: Decay, sustain: Sustain, release: Release) {
        let before = self.settings;
        self.settings = Settings {
            attack,
            decay,
            sustain,
            release,
        };
        match &mut self.stage {
            Stage::Attack(rise) => {
                if attack != before.attack {
                    *rise = Rise::new(rise.level(), attack);
                }
            }
            Stage::Excess(fall) => {
                if sustain != before.sustain {
                    fall.set_goal(sustain.value());
                }
                if decay != before.decay {
                    fall.factor = excess_factor(decay);
                }
            }
            Stage::Decay(fall) => {
                if sustain != before.sustain {
                    fall.set_goal(sustain.value());
                }
                if decay != before.decay {
                    fall.factor = factor(decay.seconds());
                }
            }
            Stage::Release(fall) => {
                if release != before.release {
                    fall.factor = factor(release.seconds());
                }
            }
            Stage::Finished => {}
        }
    }

    /// Starts the attack from the present level, so a voice that still sounds does not
    /// click. From a level of 1 or more, the decay starts at once. Above 1 it falls no
    /// faster than the shortest [`Release`], which keeps the click of a quieter note low.
    ///
    /// The function is safe to call in the audio path.
    pub fn start(&mut self) {
        self.rise_from(self.level());
    }

    /// Starts the release, unless it has started before.
    ///
    /// The function is safe to call in the audio path.
    pub fn release(&mut self) {
        if let Stage::Attack(_) | Stage::Excess(_) | Stage::Decay(_) = self.stage {
            self.stage = Stage::Release(Fall::new(
                self.level(),
                0.0,
                self.settings.release.seconds(),
            ));
        }
    }

    /// Multiplies the present level by `ratio`, which is not negative. A result that is
    /// not finite becomes 1.
    ///
    /// When a sounding voice takes over a note with another gain, the old gain divided
    /// by the new one keeps its loudness. [`start`](Self::start) then begins the new
    /// note, and without it the old stage goes on. An attack ends at once if the level
    /// reaches 1. The function is safe to call in the audio path.
    #[inline(never)]
    pub fn scale(&mut self, ratio: f32) {
        let scaled = self.level() * ratio;
        let level = if scaled.is_finite() { scaled } else { 1.0 };
        match &mut self.stage {
            Stage::Attack(_) => self.rise_from(level),
            Stage::Excess(_) | Stage::Decay(_) => self.stage = self.settings.decay_from(level),
            Stage::Release(fall) => fall.distance = level,
            Stage::Finished => {}
        }
    }

    /// Multiplies `samples` by the level of each of the next frames.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, samples: &mut [f32]) {
        let mut samples = samples;
        if let Stage::Attack(rise) = &mut self.stage {
            samples = rise.process(samples);
            if rise.remaining > 0 {
                return;
            }
            self.stage = self.settings.decay_from(1.0);
        }
        if let Stage::Excess(fall) = &mut self.stage {
            samples = fall.process_above_one(samples);
            if fall.level() > 1.0 {
                return;
            }
            fall.factor = factor(self.settings.decay.seconds());
            self.stage = Stage::Decay(*fall);
        }
        match &mut self.stage {
            Stage::Decay(fall) | Stage::Release(fall) => {
                if fall.process(samples) {
                    self.stage = Stage::Finished;
                }
            }
            Stage::Attack(_) | Stage::Excess(_) | Stage::Finished => samples.fill(0.0),
        }
    }

    /// Returns the level of the last frame.
    #[must_use]
    pub fn level(&self) -> f32 {
        match &self.stage {
            Stage::Attack(rise) => rise.level(),
            Stage::Excess(fall) | Stage::Decay(fall) | Stage::Release(fall) => fall.level(),
            Stage::Finished => 0.0,
        }
    }

    /// Returns whether the level still rises to the 1 at which the attack ends.
    #[must_use]
    pub const fn is_rising(&self) -> bool {
        matches!(self.stage, Stage::Attack(_))
    }

    /// Returns whether the level stays at 0 until the next [`start`](Self::start).
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        matches!(self.stage, Stage::Finished)
    }

    fn rise_from(&mut self, level: f32) {
        self.stage = if level < 1.0 {
            Stage::Attack(Rise::new(level, self.settings.attack))
        } else {
            self.settings.decay_from(level)
        };
    }
}

impl Settings {
    fn decay_from(&self, level: f32) -> Stage {
        let mut fall = Fall::new(level, self.sustain.value(), self.decay.seconds());
        if level > 1.0 {
            fall.factor = excess_factor(self.decay);
            Stage::Excess(fall)
        } else {
            Stage::Decay(fall)
        }
    }
}

/// A straight line that reaches 1 after the `remaining` frames.
#[derive(Clone, Copy, Debug)]
struct Rise {
    step: f32,
    remaining: u32,
}

impl Rise {
    /// Starts a line at `level`, which is below 1.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the longest attack has fewer than 500,000 frames"
    )]
    fn new(level: f32, attack: Attack) -> Self {
        let way = 1.0 - level;
        let frames = way * attack.seconds() * SAMPLE_RATE;
        let remaining = ((frames + 0.5) as u32).max(1);
        Self {
            step: way / to_f32(remaining),
            remaining,
        }
    }

    fn level(self) -> f32 {
        1.0 - self.step * to_f32(self.remaining)
    }

    /// Processes the frames of the line, and returns those after its end.
    fn process<'a>(&mut self, samples: &'a mut [f32]) -> &'a mut [f32] {
        let limit = usize::try_from(self.remaining).unwrap_or(usize::MAX);
        let (rising, rest) = samples.split_at_mut(limit.min(samples.len()));
        let (step, mut remaining) = (self.step, to_f32(self.remaining));
        multiply(rising, || {
            remaining -= 1.0;
            1.0 - step * remaining
        });
        self.remaining = self
            .remaining
            .saturating_sub(u32::try_from(rising.len()).unwrap_or(u32::MAX));
        rest
    }
}

/// A level whose distance to its goal shrinks by the same factor in each frame.
#[derive(Clone, Copy, Debug)]
struct Fall {
    distance: f32,
    goal: f32,
    factor: f32,
}

impl Fall {
    fn new(level: f32, goal: f32, seconds: f32) -> Self {
        Self {
            distance: level - goal,
            goal,
            factor: factor(seconds),
        }
    }

    fn level(&self) -> f32 {
        self.goal + self.distance
    }

    /// Changes the goal and keeps the level.
    fn set_goal(&mut self, goal: f32) {
        self.distance = self.level() - goal;
        self.goal = goal;
    }

    /// Processes the frames up to the first whose level is at most 1, and returns those
    /// after it.
    fn process_above_one<'a>(&mut self, mut samples: &'a mut [f32]) -> &'a mut [f32] {
        while self.level() > 1.0
            && let Some(sample) = samples.split_off_first_mut()
        {
            self.distance *= self.factor;
            *sample *= self.level();
        }
        samples
    }

    /// Processes all `samples`, and returns whether the level has ended at 0.
    fn process(&mut self, samples: &mut [f32]) -> bool {
        let Self {
            distance: start,
            goal,
            factor,
        } = *self;
        let mut distance = start;
        if goal > 0.0 {
            multiply(samples, || {
                distance *= factor;
                goal + distance
            });
            self.distance = distance;
            return false;
        }
        multiply(samples, || {
            distance *= factor;
            distance
        });
        self.distance = distance;
        let is_over = distance < END;
        if is_over {
            distance = start;
            for sample in samples {
                distance *= factor;
                if distance < END {
                    *sample = 0.0;
                }
            }
        }
        is_over
    }
}

/// Returns the factor for each frame of a decay above a level of 1.
fn excess_factor(decay: Decay) -> f32 {
    factor(decay.seconds().max(Release::MIN.seconds()))
}

/// Returns the factor for each frame of a fall by 60 dB in `seconds`.
///
/// With n frames, the exact factor is exp(-LN_1000 / n). The fraction keeps the time
/// within 1%, also when n is so large that the factor has few digits left.
fn factor(seconds: f32) -> f32 {
    const LN_1000: f32 = 6.907_755_4;
    let frames = seconds * SAMPLE_RATE;
    (frames - 0.5 * LN_1000) / (frames + 0.5 * LN_1000)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "an attack has fewer than 500,000 frames, which an f32 holds exactly"
)]
const fn to_f32(frames: u32) -> f32 {
    frames as f32
}

#[inline]
fn multiply(samples: &mut [f32], mut level: impl FnMut() -> f32) {
    let (groups, rest) = samples.as_chunks_mut::<4>();
    for [first, second, third, fourth] in groups {
        *first *= level();
        *second *= level();
        *third *= level();
        *fourth *= level();
    }
    for sample in rest {
        *sample *= level();
    }
}
