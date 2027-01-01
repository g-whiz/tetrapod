//! An oscillator with four shapes, and its parameters.
//!
//! [`Frequency`] sets the pitch.

use core::{f32::consts::SQRT_2, mem};

use crate::{
    Frequency, SAMPLE_RATE, SteadySine, TICK_FRAMES, exp2, noise::Random, parameter::parameter,
    sine,
};

/// The largest change of the slope of a wave that a corner spreads, for one sample.
///
/// Two corners of a steep part cancel each other in part. The limit keeps that bounded if a
/// new pitch comes between them.
const STEEPEST: f32 = 8.0;
/// The slope of a saw that ends in a step, for one unit of the phase.
const SAW_SLOPE: f32 = 2.0 / TURN;
const TURN: f32 = 4_294_967_296.0;
/// Keeps a rounded quotient below the exact one.
const BELOW_ONE: f32 = 0.999_999;
const QUARTER: u32 = 1 << 30;
const HALF_TURN: u32 = 1 << 31;

/// The level of the noise at its peaks while it is white, which puts it about 3 dB below a saw.
const NOISE_LEVEL: f32 = 0.7;
/// The octaves by which the width moves the low-pass filter of the noise.
const NOISE_OCTAVES: f32 = 5.0;

parameter! {
    /// The width of a wave, from 0 to 1. What it does depends on the [`Shape`].
    Width as value from 0.0 to 1.0
}

/// The waveform of an oscillator.
#[expect(
    clippy::exhaustive_enums,
    reason = "a new shape has to be handled wherever a shape is chosen"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A sine, which a larger width clips softly. This adds odd harmonics: at a width of 1, the
    /// third is 19 dB below the fundamental, and the level rises by 1 dB. The third fades out
    /// for a pitch above 5,880 Hz.
    Sine(Width),
    /// A line that rises from -1 to 1 for the part `Width` of each cycle and falls for the
    /// rest. A width of 0 gives a falling saw, 0.5 a triangle, and 1 a rising saw.
    Saw(Width),
    /// A value of 1 for a part of each cycle, and of -1 for the rest. The width moves the part
    /// from 0.05 to 0.95, and 0.5 gives a square.
    Pulse(Width),
    /// Noise without a pitch. A larger width makes it brighter, from a low-pass filter at about
    /// 220 Hz to white noise, at the same root mean square.
    Noise(Width),
}

impl Shape {
    /// Every shape at the largest width, in the order of the lists that offer them.
    pub const ALL: [Self; 4] = [
        Self::Sine(Width::MAX),
        Self::Saw(Width::MAX),
        Self::Pulse(Width::MAX),
        Self::Noise(Width::MAX),
    ];

    /// Returns the same shape with another width.
    #[inline]
    #[must_use]
    pub const fn with_width(self, width: Width) -> Self {
        match self {
            Self::Sine(_) => Self::Sine(width),
            Self::Saw(_) => Self::Saw(width),
            Self::Pulse(_) => Self::Pulse(width),
            Self::Noise(_) => Self::Noise(width),
        }
    }

    /// Returns the width.
    #[inline]
    #[must_use]
    pub const fn width(self) -> Width {
        match self {
            Self::Sine(width) | Self::Saw(width) | Self::Pulse(width) | Self::Noise(width) => width,
        }
    }

    /// Returns the place of the peak of a saw without a step, and 0 for every other wave.
    #[inline]
    fn peak(self) -> u32 {
        match self {
            Self::Saw(Width::MIN | Width::MAX) => 0,
            Self::Saw(width) => to_phase(width.value()),
            _ => 0,
        }
    }

    /// Returns the shape with half a sample for the steeper part of a saw that would take less.
    /// Only at its ends does the width give a step, because a step anywhere else would come
    /// earlier or later than the part whose place it takes.
    #[inline(never)]
    fn with_limited_slope(self, increment: u32) -> Self {
        let Self::Saw(width) = self else {
            return self;
        };
        if matches!(width, Width::MIN | Width::MAX) {
            return self;
        }
        let (end, shortest) = (to_phase(width.value()), increment / 2);
        if end <= shortest {
            Self::Saw(Width::limited(to_f32(shortest) / TURN))
        } else if end >= u32::MAX - shortest {
            Self::Saw(Width::limited(1.0 - to_f32(shortest) / TURN))
        } else {
            self
        }
    }
}

/// The plain wave of an [`Oscillator`], for a picture of it.
///
/// # Examples
///
/// ```
/// use vave_dsp::oscillator::{Picture, Shape, Width};
///
/// let mut picture = Picture::new(Shape::Saw(Width::new(0.5)?));
/// assert_eq!([0.0, 0.25, 0.5].map(|turns| picture.at(turns)), [-1.0, 0.0, 1.0]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Picture {
    wave: Wave,
    level: f32,
    random: Random,
}

/// What a [`Picture`] computes once for all of its places.
#[derive(Clone, Copy, Debug)]
enum Wave {
    Noise(LowPass),
    Sine(Clip),
    Line(Line),
}

impl Picture {
    /// Begins the picture of a shape.
    #[must_use]
    pub fn new(shape: Shape) -> Self {
        let wave = match shape {
            Shape::Noise(width) => Wave::Noise(LowPass::new(width)),
            Shape::Sine(clip) => Wave::Sine(Clip::new(clip, 0)),
            Shape::Saw(_) | Shape::Pulse(_) => Wave::Line(Line::new(shape)),
        };
        Self {
            wave,
            level: 0.0,
            random: Random::new(0),
        }
    }

    /// Returns the height of the wave after a number of cycles, from -1 to 1.
    ///
    /// A noise has no cycles. Each call then gives the next sample of the same noise, limited to
    /// this range.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a picture shows a few cycles from 0 on"
    )]
    pub fn at(&mut self, turns: f32) -> f32 {
        let phase = to_phase(turns - (turns as u32 as f32));
        match self.wave {
            Wave::Noise(low_pass) => {
                self.level = low_pass.next(self.level, &mut self.random);
                self.level.clamp(-1.0, 1.0)
            }
            Wave::Sine(clip) => clip.at(phase),
            Wave::Line(line) => line.value(phase),
        }
    }
}

/// A source of a wave with little aliasing.
///
/// Aliasing is the false tones that appear when a waveform holds frequencies
/// above half the sample rate. A plain step or corner holds many, so the oscillator spreads
/// each one over the sample before and the sample after it with a polynomial
/// (`PolyBLEP` and `PolyBLAMP`). To correct the sample before a step, the output is one
/// sample late.
///
/// The pitch may change before each sample, and the phase goes on from where it is. A new
/// width or shape waits for the end of the cycle, where all waves with a pitch meet at -1, so
/// it does not click.
///
/// A new width moves in a straight line over the last control tick of the call that brings it, and
/// each cycle gets the one at its start. Without the line, a width that moves from call to call
/// would add false tones.
///
/// The noise has no cycle: its width changes at once, it starts at once from the last sample, and
/// another shape replaces it at once, where possible at a place of the wave with the last level of
/// the noise.
///
/// # Examples
///
/// ```
/// use vave_dsp::{Frequency, oscillator::{Oscillator, Shape, Width}};
///
/// let mut oscillator = Oscillator::new(Frequency::new(110.0)?);
/// let mut block = [0.0; 128];
/// oscillator.render(Shape::Saw(Width::MAX), &mut block);
///
/// oscillator.set(Frequency::new(220.0)?);
/// oscillator.render(Shape::Pulse(Width::new(0.5)?), &mut block);
/// assert!(block.iter().all(|sample| sample.abs() <= 1.0));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Oscillator {
    phase: u32,
    increment: u32,
    /// The next sample of the output.
    held: f32,
    /// The same sample without the correction of a step.
    level: f32,
    /// The shape of the present cycle, or `None` before the first sample.
    shape: Option<Shape>,
    /// The width at the end of the last call.
    width: Width,
    random: Random,
}

impl Oscillator {
    /// Creates an oscillator at the start of a cycle.
    #[must_use]
    pub const fn new(frequency: Frequency) -> Self {
        Self::with_phase(frequency, 0)
    }

    /// Creates an oscillator at a place in its cycle, where 2 to the power of 32 is one
    /// cycle.
    ///
    /// Oscillators of almost the same pitch sound like one loud one while their phases are
    /// equal, so notes that several of them play start in different places.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::{Frequency, oscillator::{Oscillator, Shape, Width}};
    ///
    /// let mut late = Oscillator::with_phase(Frequency::new(100.0)?, 1 << 31);
    /// let mut block = [0.0; 4];
    /// late.render(Shape::Saw(Width::MAX), &mut block);
    /// assert!(block[3].abs() < 0.05);
    /// # Ok::<(), vave_dsp::RangeError>(())
    /// ```
    #[must_use]
    pub const fn with_phase(frequency: Frequency, phase: u32) -> Self {
        Self {
            phase,
            increment: increment(frequency.hertz()),
            held: 0.0,
            level: 0.0,
            shape: None,
            width: Width::MIN,
            random: Random::new(0),
        }
    }

    /// Returns the oscillator with the noise that belongs to `seed`.
    ///
    /// Two oscillators with the same seed play the same noise, which adds up to a louder one.
    /// Every other seed gives different samples.
    #[must_use]
    pub const fn with_seed(self, seed: u32) -> Self {
        Self {
            random: Random::new(seed),
            ..self
        }
    }

    /// Changes the pitch from the next sample on and keeps the phase.
    ///
    /// The function is safe to call in the audio path, also for each sample.
    pub fn set(&mut self, frequency: Frequency) {
        self.increment = increment(frequency.hertz());
    }

    /// Writes the next samples over `output`.
    ///
    /// The function is safe to call in the audio path.
    pub fn render(&mut self, shape: Shape, output: &mut [f32]) {
        self.run(shape, output, |output, sample| *output = sample);
    }

    /// Adds the next samples to `output`, which saves the memory for a second signal.
    ///
    /// The function is safe to call in the audio path.
    pub fn add(&mut self, shape: Shape, output: &mut [f32]) {
        self.run(shape, output, |output, sample| *output += sample);
    }

    /// Moves `output` by `amount` of the way to the next samples. An amount of 0 leaves it as it
    /// is, and one of 1 replaces it.
    ///
    /// The result is the same as that of [`render`](Self::render) into a second buffer and
    /// [`Ramp::blend`](crate::Ramp::blend) with a ramp that rests. The function is safe to
    /// call in the audio path.
    pub fn blend(&mut self, shape: Shape, amount: f32, output: &mut [f32]) {
        self.run(shape, output, |output, sample| {
            *output += amount * (sample - *output);
        });
    }

    #[inline]
    fn run(&mut self, shape: Shape, output: &mut [f32], put: impl Fn(&mut f32, f32)) {
        if let Shape::Noise(width) = shape {
            (self.shape, self.width) = (Some(shape), width);
            self.run_noise(width, output, put);
            return;
        }
        if matches!(self.shape, None | Some(Shape::Noise(_))) {
            self.width = shape.width();
            self.start(shape);
        }
        let mut rest = output;
        while !rest.is_empty() {
            rest = match self.shape {
                Some(Shape::Saw(width @ (Width::MIN | Width::MAX))) => {
                    self.run_saw(width, shape, rest, &put)
                }
                Some(Shape::Saw(width)) => {
                    self.run_triangle(to_phase(width.value()), shape, rest, &put)
                }
                Some(Shape::Pulse(width)) => self.run_pulse(pulse_end(width), shape, rest, &put),
                Some(Shape::Sine(clip)) => self.run_sine(clip, shape, rest, &put),
                None | Some(Shape::Noise(_)) => return,
            };
        }
        self.width = shape.width();
    }

    /// Returns the shape of a cycle that begins `past` samples before the last `left` ones of the
    /// call.
    #[inline]
    fn moved(&self, shape: Shape, left: usize, past: f32) -> Shape {
        if shape.width() == self.width {
            shape
        } else {
            shape.with_width(between(self.width, shape.width(), left, past))
        }
    }

    /// Starts a wave at the present phase, with half of the step to it in the next sample.
    #[cold]
    #[inline(never)]
    fn start(&mut self, shape: Shape) {
        let shape = shape.with_limited_slope(self.increment);
        let was_noise = self.shape.is_some();
        self.shape = Some(shape);
        let line = Line::new(shape);
        if was_noise {
            self.join(shape, &line);
        }
        let level = self.plain(&line);
        self.held += 0.5 * (level - self.level);
        self.level = level;
    }

    /// Moves the phase to where the wave rises through the level of the last sample. A pulse and a
    /// falling saw have no such place, and their own steps hide the one at their start.
    fn join(&mut self, shape: Shape, line: &Line) {
        const STEPS: u32 = 12;
        let end = match shape {
            Shape::Sine(_) => HALF_TURN,
            Shape::Saw(Width::MAX) => u32::MAX,
            _ => shape.peak(),
        };
        if end == 0 {
            return;
        }
        let mut place = 0;
        for step in 1..=STEPS {
            self.phase = place + (end >> step);
            if self.plain(line) < self.level {
                place = self.phase;
            }
        }
        self.phase = place;
    }

    /// Returns the present wave at the present phase.
    #[inline(never)]
    fn plain(&self, line: &Line) -> f32 {
        match self.shape {
            Some(Shape::Sine(clip)) => Clip::new(clip, self.increment).at(self.phase),
            _ => line.value(self.phase),
        }
    }

    /// Plays a saw that ends in a step up to the end of the output, or up to a cycle of another
    /// wave, and returns the rest. The same holds for the functions of the other waves.
    #[expect(
        clippy::inline_always,
        reason = "a call for each tick costs as much as a third of the samples"
    )]
    #[inline(always)]
    fn run_saw<'a>(
        &mut self,
        width: Width,
        shape: Shape,
        output: &'a mut [f32],
        put: impl Fn(&mut f32, f32),
    ) -> &'a mut [f32] {
        let increment = self.increment;
        let speed = to_f32(increment);
        let start = if width == Width::MAX { -1.0 } else { 1.0 };
        let step = -start * SAW_SLOPE * speed;
        let (mut phase, mut held, mut level) = (self.phase, self.held, self.level);
        let mut rest = output;
        loop {
            let frames = frames_before(phase.wrapping_neg(), increment, rest.len());
            let (even, after) = rest.split_at_mut(frames);
            fill(even, &put, || {
                level += step;
                mem::replace(&mut held, level)
            });
            phase = moved(phase, increment, frames);
            let Some((sample, after)) = after.split_first_mut() else {
                (self.phase, self.held, self.level) = (phase, held, level);
                return &mut [];
            };
            rest = after;
            let next = phase.wrapping_add(increment);
            if next >= increment {
                put(sample, held);
                level += step;
                held = level;
                phase = next;
                continue;
            }
            let after = to_f32(next) / speed;
            let shape = self.moved(shape, rest.len(), after);
            if shape == Shape::Saw(width) {
                let before = 1.0 - after;
                put(sample, held + start * (after * after));
                level = start + step * after;
                held = level - start * (before * before);
            } else {
                (self.phase, self.held, self.level) = (phase, held, level);
                put(sample, self.advance(shape));
                return rest;
            }
            phase = next;
        }
    }

    /// Plays a saw whose peak lies at `peak` in the cycle and which has no step.
    #[expect(
        clippy::inline_always,
        reason = "a call for each tick costs as much as a third of the samples"
    )]
    #[inline(always)]
    fn run_triangle<'a>(
        &mut self,
        peak: u32,
        shape: Shape,
        output: &'a mut [f32],
        put: impl Fn(&mut f32, f32),
    ) -> &'a mut [f32] {
        let increment = self.increment;
        let speed = to_f32(increment);
        let mut peak = peak;
        let [mut rise, mut fall] = slopes(peak).map(|slope| slope * speed);
        let (mut phase, mut held, mut level) = (self.phase, self.held, self.level);
        let mut rest = output;
        loop {
            let rises = phase < peak;
            let (end, step) = if rises { (peak, rise) } else { (0, -fall) };
            let frames = frames_before(end.wrapping_sub(phase), increment, rest.len());
            let (even, after) = rest.split_at_mut(frames);
            fill(even, &put, || {
                level += step;
                mem::replace(&mut held, level)
            });
            phase = moved(phase, increment, frames);
            let Some((sample, after)) = after.split_first_mut() else {
                (self.phase, self.held, self.level) = (phase, held, level);
                return &mut [];
            };
            rest = after;
            let next = phase.wrapping_add(increment);
            let wraps = next < increment;
            if !wraps && (next < peak || !rises) {
                put(sample, held);
                level += step;
                held = level;
                phase = next;
                continue;
            }
            let (mut next_peak, mut new) = (peak, shape);
            if wraps {
                new = self
                    .moved(shape, rest.len(), to_f32(next) / speed)
                    .with_limited_slope(increment);
                next_peak = new.peak();
                if !rises && next < next_peak {
                    self.shape = Some(new);
                }
            }
            if wraps && (rises || next >= next_peak) {
                (self.phase, self.held, self.level) = (phase, held, level);
                put(sample, self.advance(new));
                return rest;
            }
            let (past, start, slope);
            if wraps {
                let old_fall = fall;
                if next_peak != peak {
                    peak = next_peak;
                    [rise, fall] = slopes(peak).map(|slope| slope * speed);
                }
                (past, start, slope) = (next, -1.0, rise);
                level = rise + old_fall;
            } else {
                (past, start, slope) = (next.wrapping_sub(peak), 1.0, -fall);
                level = -(rise + fall);
            }
            let after = to_f32(past) / speed;
            let before = 1.0 - after;
            let sixth = level.clamp(-STEEPEST, STEEPEST) * (1.0 / 6.0);
            put(sample, held + after * after * after * sixth);
            level = start + slope * after;
            held = level + before * before * before * sixth;
            phase = next;
        }
    }

    /// Plays a pulse that falls at `end`.
    #[expect(
        clippy::inline_always,
        reason = "a call for each tick costs as much as a third of the samples"
    )]
    #[inline(always)]
    fn run_pulse<'a>(
        &mut self,
        end: u32,
        shape: Shape,
        output: &'a mut [f32],
        put: impl Fn(&mut f32, f32),
    ) -> &'a mut [f32] {
        let increment = self.increment;
        let speed = to_f32(increment);
        let mut end = end;
        let (mut phase, mut held) = (self.phase, self.held);
        let mut rest = output;
        loop {
            let is_high = phase < end;
            let (goal, level) = if is_high { (end, 1.0) } else { (0, -1.0) };
            let frames = frames_before(goal.wrapping_sub(phase), increment, rest.len());
            let (even, after) = rest.split_at_mut(frames);
            fill(even, &put, || mem::replace(&mut held, level));
            phase = moved(phase, increment, frames);
            let Some((sample, after)) = after.split_first_mut() else {
                (self.phase, self.held, self.level) = (phase, held, level);
                return &mut [];
            };
            rest = after;
            let next = phase.wrapping_add(increment);
            let past = if next < increment {
                let shape = self.moved(shape, rest.len(), to_f32(next) / speed);
                let next_end = match shape {
                    Shape::Pulse(width) => pulse_end(width),
                    _ => 0,
                };
                if is_high || next >= next_end {
                    (self.phase, self.held, self.level) = (phase, held, level);
                    put(sample, self.advance(shape));
                    return rest;
                }
                self.shape = Some(shape);
                end = next_end;
                next
            } else if is_high && next >= end {
                next.wrapping_sub(end)
            } else {
                put(sample, held);
                held = level;
                phase = next;
                continue;
            };
            let after = to_f32(past) / speed;
            let before = 1.0 - after;
            put(sample, held - level * (after * after));
            held = level * (before * before) - level;
            phase = next;
        }
    }

    #[expect(
        clippy::inline_always,
        reason = "a call for each tick costs as much as a third of the samples"
    )]
    #[inline(always)]
    fn run_sine<'a>(
        &mut self,
        clip: Width,
        shape: Shape,
        output: &'a mut [f32],
        put: impl Fn(&mut f32, f32),
    ) -> &'a mut [f32] {
        let mut clip = clip;
        let mut rest = output;
        let mut is_new = false;
        loop {
            let distance = self.phase.wrapping_neg();
            let frames = if shape == Shape::Sine(clip) {
                rest.len()
            } else if is_new {
                cycle_after(distance, self.increment).min(rest.len())
            } else {
                frames_before(distance, self.increment, rest.len())
            };
            let (even, after) = rest.split_at_mut(frames);
            let mut held = self.held;
            for part in even.chunks_mut(usize::from(TICK_FRAMES)) {
                let start = self.phase.wrapping_add(self.increment);
                let mut wave = ClippedSine::new(clip, start, self.increment);
                self.phase = moved(self.phase, self.increment, part.len());
                fill(part, &put, || mem::replace(&mut held, wave.advance()));
            }
            if frames > 0 {
                (self.held, self.level) = (held, held);
            }
            if after.is_empty() {
                return &mut [];
            }
            let ahead = to_f32(self.phase.wrapping_neg()) / to_f32(self.increment);
            let shape = self.moved(shape, after.len(), -ahead);
            if let Shape::Sine(next) = shape {
                self.shape = Some(shape);
                (clip, is_new) = (next, true);
                rest = after;
            } else {
                let Some((sample, after)) = after.split_first_mut() else {
                    return &mut [];
                };
                put(sample, self.advance(shape));
                return after;
            }
        }
    }

    #[inline]
    fn run_noise(&mut self, width: Width, output: &mut [f32], put: impl Fn(&mut f32, f32)) {
        let low_pass = LowPass::new(width);
        let (mut held, mut level, mut random) = (self.held, self.level, self.random);
        fill(output, put, || {
            level = low_pass.next(level, &mut random);
            mem::replace(&mut held, level)
        });
        (self.held, self.level, self.random) = (held, level, random);
    }

    /// Moves one sample ahead and takes a `shape` of another kind if the cycle ends.
    #[cold]
    #[inline(never)]
    fn advance(&mut self, shape: Shape) -> f32 {
        let speed = to_f32(self.increment);
        let from = self.phase;
        let mut line = self.shape.map_or(Line::LEVEL, Line::new);
        self.phase = from.wrapping_add(self.increment);
        let phase = self.phase;
        let wraps = phase < self.increment;
        let mut spread = Spread::NONE;
        if from < line.end && (wraps || phase >= line.end) {
            spread.add_end(phase, speed, &line);
        }
        if wraps {
            let Line { last, fall, .. } = line;
            let shape = shape.with_limited_slope(self.increment);
            self.shape = Some(shape);
            line = Line::new(shape);
            spread.add_step(phase, speed, line.start - last);
            spread.add_corner(phase, speed, line.rise + fall);
            if line.end > 0 && phase >= line.end {
                spread.add_end(phase, speed, &line);
            }
        }
        self.level = self.plain(&line);
        mem::replace(&mut self.held, self.level + spread.after) + spread.before
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the phase wraps around, so the upper bits of a count change nothing"
)]
const fn moved(phase: u32, increment: u32, frames: usize) -> u32 {
    phase.wrapping_add(increment.wrapping_mul(frames as u32))
}

/// Returns how many samples end before the cycle that begins after `distance` is over, or one less.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the quotient is not negative"
)]
#[inline(never)]
fn cycle_after(distance: u32, increment: u32) -> usize {
    ((to_f32(distance) + TURN) / to_f32(increment) * BELOW_ONE) as u32 as usize
}

/// Returns the width on the straight line that leads from `old` to `new` in the last control tick
/// of a call.
///
/// Inside of this movement, no saw has the width of an end, whose step would be a jump there.
#[expect(
    clippy::cast_precision_loss,
    reason = "a call has far fewer samples than an f32 counts"
)]
#[inline(never)]
fn between(old: Width, new: Width, left: usize, past: f32) -> Width {
    const TICKS: f32 = 1.0 / TICK_FRAMES as f32;
    let way = ((left as f32 + past) * TICKS).clamp(0.0, 1.0);
    let width = new.value() + (old.value() - new.value()) * way;
    Width::limited(width.clamp(f32::EPSILON, 1.0 - f32::EPSILON))
}

/// Returns how many of the next `limit` samples end before the phase has moved by `distance`, or
/// one less. A division of integers would be exact and cost five times as much.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the quotient is not negative, and a larger one than the type holds becomes its limit"
)]
#[inline]
fn frames_before(distance: u32, increment: u32, limit: usize) -> usize {
    if limit <= 32 && distance / 32 > increment {
        return limit;
    }
    let frames = to_f32(distance) / to_f32(increment) * BELOW_ONE;
    (frames as u32 as usize).min(limit)
}

/// Returns how fast a wave without steps rises to its peak and falls after it, for one unit of
/// the phase.
#[inline]
fn slopes(peak: u32) -> [f32; 2] {
    [2.0 / to_f32(peak), 2.0 / to_f32(peak.wrapping_neg())]
}

const fn pulse_end(width: Width) -> u32 {
    to_phase(0.05 + 0.9 * width.value())
}

/// Puts the next samples into `output`, four in each pass, because a jump costs as much as
/// three additions.
#[inline]
fn fill(output: &mut [f32], put: impl Fn(&mut f32, f32), mut next: impl FnMut() -> f32) {
    let (groups, rest) = output.as_chunks_mut::<4>();
    for [first, second, third, fourth] in groups {
        put(first, next());
        put(second, next());
        put(third, next());
        put(fourth, next());
    }
    for sample in rest {
        put(sample, next());
    }
}

/// A line up to a phase, and another one from there to the end of the cycle. With an `end` of 0,
/// both are the same line through the whole cycle.
#[derive(Clone, Copy, Debug)]
struct Line {
    /// The value at the start of the cycle.
    start: f32,
    /// The value at its end.
    last: f32,
    /// The slope of the first line, for one unit of the phase.
    rise: f32,
    /// How fast the second line falls.
    fall: f32,
    end: u32,
}

impl Line {
    /// The ends of a sine, which are as level as those of a pulse.
    const LEVEL: Self = Self {
        start: -1.0,
        last: -1.0,
        rise: 0.0,
        fall: 0.0,
        end: 0,
    };

    /// Describes the wave of a shape.
    #[inline(never)]
    fn new(shape: Shape) -> Self {
        match shape {
            Shape::Sine(_) | Shape::Noise(_) => Self::LEVEL,
            Shape::Saw(width) => Self::of_saw(width),
            Shape::Pulse(width) => Self {
                start: 1.0,
                end: pulse_end(width),
                ..Self::LEVEL
            },
        }
    }

    #[inline]
    fn of_saw(width: Width) -> Self {
        match to_phase(width.value()) {
            0 => Self {
                start: 1.0,
                rise: -SAW_SLOPE,
                fall: SAW_SLOPE,
                ..Self::LEVEL
            },
            u32::MAX => Self {
                last: 1.0,
                rise: SAW_SLOPE,
                fall: -SAW_SLOPE,
                ..Self::LEVEL
            },
            end => Self {
                rise: slopes(end)[0],
                fall: slopes(end)[1],
                end,
                ..Self::LEVEL
            },
        }
    }

    #[inline]
    fn value(&self, phase: u32) -> f32 {
        if phase < self.end || self.end == 0 {
            self.start + self.rise * to_f32(phase)
        } else {
            self.last + self.fall * to_f32(phase.wrapping_neg())
        }
    }
}

/// What the steps and corners between two samples add to both. The phase passed each one by
/// `past`, and moves by `speed` in a sample.
struct Spread {
    before: f32,
    after: f32,
}

impl Spread {
    const NONE: Self = Self {
        before: 0.0,
        after: 0.0,
    };

    #[inline]
    fn add_step(&mut self, past: u32, speed: f32, step: f32) {
        let after = to_f32(past) / speed;
        let before = 1.0 - after;
        let half = 0.5 * step;
        self.before += after * after * half;
        self.after -= before * before * half;
    }

    /// Adds a growth of the slope.
    #[inline]
    fn add_corner(&mut self, past: u32, speed: f32, slope: f32) {
        if slope == 0.0 {
            return;
        }
        let after = to_f32(past) / speed;
        let before = 1.0 - after;
        let sixth = (slope * speed).clamp(-STEEPEST, STEEPEST) * (1.0 / 6.0);
        self.before += after * after * after * sixth;
        self.after += before * before * before * sixth;
    }

    /// Adds the fall of a pulse or the peak of a saw, for the present `phase`.
    fn add_end(&mut self, phase: u32, speed: f32, line: &Line) {
        let past = phase.wrapping_sub(line.end);
        self.add_step(past, speed, line.last - line.start);
        self.add_corner(past, speed, -(line.rise + line.fall));
    }
}

/// The filter that takes the brightness from white noise.
#[derive(Clone, Copy, Debug)]
struct LowPass {
    /// The part of the last sample in the next one.
    rest: f32,
    /// The factor for a random word.
    gain: f32,
}

impl LowPass {
    /// The new sample has the part `share` in the output, which keeps share / (2 - share) of
    /// the power. The gain makes up for this.
    #[inline(never)]
    fn new(width: Width) -> Self {
        const WORD: f32 = 2.0 / TURN;
        let root = exp2(0.5 * NOISE_OCTAVES * (width.value() - 1.0));
        let share = root * root;
        let root_of_rest = SQRT_2 - share * (0.343_67 + share * 0.070_55);
        Self {
            rest: 1.0 - share,
            gain: WORD * NOISE_LEVEL * root * root_of_rest,
        }
    }

    #[inline]
    fn next(self, last: f32, random: &mut Random) -> f32 {
        last * self.rest + random.advance() * self.gain
    }
}

/// The sizes of the first and of the third harmonic of a clipped sine. Together they are the
/// usual soft clip `(3 x - x^3) / 2` of a sine, mixed with the sine. Their difference is always
/// 1, so the wave starts at -1.
#[derive(Clone, Copy, Debug)]
struct Clip {
    first: f32,
    third: f32,
}

impl Clip {
    /// The third harmonic fades out before it reaches half the sample rate, where it would come
    /// back as an alias.
    #[inline]
    fn new(width: Width, increment: u32) -> Self {
        const END: f32 = TURN / 6.0;
        let room = (5.0 - to_f32(increment) * (5.0 / END)).clamp(0.0, 1.0);
        let third = 0.125 * width.value() * room;
        Self {
            first: 1.0 + third,
            third,
        }
    }

    /// Returns the clipped sine at a phase, from its lowest point.
    fn at(self, phase: u32) -> f32 {
        let sine = sine(phase.wrapping_sub(QUARTER));
        self.first * sine + self.third * tripled(sine)
    }
}

/// Returns the sine of three times the angle.
#[inline]
fn tripled(sine: f32) -> f32 {
    sine * (3.0 - 4.0 * sine * sine)
}

/// A clipped sine of a steady pitch. Each harmonic follows from its last two samples, by
/// `sin(a + b) = 2 cos(b) sin(a) - sin(a - b)`. Rounding adds up, so each control tick starts a
/// new one, which keeps every sample within `0.000_06` of the formula.
struct ClippedSine {
    first: [f32; 2],
    first_turn: f32,
    third: [f32; 2],
    turn: f32,
}

impl ClippedSine {
    #[inline(never)]
    fn new(width: Width, phase: u32, increment: u32) -> Self {
        let clip = Clip::new(width, increment);
        let first = SteadySine::new(phase.wrapping_sub(QUARTER), increment);
        let side = tripled(sine(increment >> 1));
        Self {
            third: [first.sample(), first.next_sample()].map(|sine| clip.third * tripled(sine)),
            first: [first.sample(), first.next_sample()].map(|sine| clip.first * sine),
            first_turn: 2.0 - first.pull(),
            turn: 2.0 - 4.0 * side * side,
        }
    }

    #[inline]
    fn advance(&mut self) -> f32 {
        let [third, next] = self.third;
        self.third = [next, self.turn * next - third];
        let [first, next] = self.first;
        self.first = [next, self.first_turn * next - first];
        first + third
    }
}

/// Returns the part of a turn by which a phase moves in one sample, where 2 to the
/// power of 32 is one turn. `hertz` is at most half the sample rate.
pub(crate) const fn increment(hertz: f32) -> u32 {
    to_phase(hertz * (1.0 / SAMPLE_RATE))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "every caller passes a part of a turn from 0 to 1, and 1 gives the last phase"
)]
const fn to_phase(turns: f32) -> u32 {
    (turns * TURN) as u32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "24 bits place a step far more finely than a sample can show"
)]
const fn to_f32(phase: u32) -> f32 {
    phase as f32
}
