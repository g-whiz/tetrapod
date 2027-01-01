//! The levels of the frequencies in the last moments of a sound.
//!
//! The audio path adds each block to a [`Ring`]. Between the blocks, a [`Spectrum`] computes the
//! levels from it in steps.

use core::sync::atomic::{AtomicU16, Ordering};

use crate::{SAMPLE_RATE, exp2, log2, sine};

/// The number of the levels. Each one stands for the same part of an octave, and all of them for
/// the ten octaves from 20 Hz on.
pub const LEVELS: usize = 51;
/// The level of silence, in decibels. No level is lower.
pub const LOWEST_LEVEL: f32 = -120.0;

/// The samples of a spectrum, which are 46 ms.
const SAMPLES: usize = 2048;
const POINTS: usize = SAMPLES / 2;
const QUARTER: usize = SAMPLES / 4;
/// The number of points in a group between both parts of the transform.
const MIDDLE: usize = 64;

/// The first quarter of a sine whose period is [`SAMPLES`], with its peak.
static SINE: [f32; QUARTER + 1] = {
    const STEP: u32 = 1 << (u32::BITS - SAMPLES.ilog2());
    let mut table = [0.0; QUARTER + 1];
    let (mut place, mut phase) = (0, 0);
    while place <= QUARTER {
        table[place] = sine(phase);
        place += 1;
        phase += STEP;
    }
    table
};

/// The last samples of a sound with two channels, as half of their sum.
///
/// A sound that is opposite on both sides cancels in this sum. One processor adds samples and
/// another one may read them, but only between two blocks. Otherwise a reader finds samples of
/// different ages, and nothing worse.
#[derive(Debug)]
pub struct Ring {
    samples: [AtomicU16; SAMPLES],
    /// The place of the oldest sample.
    next: AtomicU16,
}

impl Default for Ring {
    fn default() -> Self {
        Self::new()
    }
}

impl Ring {
    /// Creates a ring with silence.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            samples: [const { AtomicU16::new(0) }; SAMPLES],
            next: AtomicU16::new(0),
        }
    }

    /// Adds samples from -1 to 1 in the place of the oldest ones. Louder ones are limited.
    ///
    /// The function is safe to call in the audio path. It stays out of its callers, so that a track
    /// without a ring keeps its code as short as it can be.
    #[inline(never)]
    pub fn add(&self, left: &[f32], right: &[f32]) {
        const HALF: f32 = 0.5 * 32_767.0;
        let mut next = usize::from(self.next.load(Ordering::Relaxed));
        for (left, right) in left.iter().zip(right) {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the cast limits what is louder than full scale"
            )]
            let sample = ((left + right) * HALF) as i16;
            if let Some(place) = self.samples.get(next % SAMPLES) {
                place.store(sample.cast_unsigned(), Ordering::Relaxed);
            }
            next += 1;
        }
        let next = u16::try_from(next % SAMPLES).unwrap_or(0);
        self.next.store(next, Ordering::Relaxed);
    }

    /// Replaces all samples with silence.
    pub fn clear(&self) {
        for sample in &self.samples {
            sample.store(0, Ordering::Relaxed);
        }
    }

    /// Returns the samples from the oldest to the newest.
    fn samples(&self) -> impl Iterator<Item = f32> {
        let next = usize::from(self.next.load(Ordering::Relaxed)) % SAMPLES;
        let (late, early) = self.samples.split_at(next);
        let samples = early.iter().chain(late);
        samples.map(|sample| f32::from(sample.load(Ordering::Relaxed).cast_signed()))
    }
}

/// What the next step of a [`Spectrum`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Load,
    TransformSmall,
    TransformLarge,
    Read,
}

/// Computes the levels of the frequencies in a sound.
///
/// # Examples
///
/// ```
/// use vave_dsp::spectrum::{LEVELS, LOWEST_LEVEL, Ring, Spectrum};
///
/// let (ring, mut spectrum) = (Ring::new(), Spectrum::new());
/// ring.add(&[0.0; 128], &[0.0; 128]);
/// let levels = std::iter::repeat_with(|| spectrum.step(&ring)).flatten().next();
/// assert_eq!(levels, Some([LOWEST_LEVEL; LEVELS]));
/// ```
#[derive(Clone, Debug)]
pub struct Spectrum {
    points: [[f32; 2]; POINTS],
    step: Step,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self::new()
    }
}

impl Spectrum {
    /// Creates a spectrum, whose first step reads a ring.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            points: [[0.0; 2]; POINTS],
            step: Step::Load,
        }
    }

    /// Lets the next step read a ring, whatever the last one did.
    pub const fn restart(&mut self) {
        self.step = Step::Load;
    }

    /// Does the next of four steps, of which only the first one reads `ring`.
    ///
    /// The last one returns the levels, in decibels relative to a sine of full scale. A level that
    /// stands for several frequencies is that of the loudest one.
    pub fn step(&mut self, ring: &Ring) -> Option<[f32; LEVELS]> {
        self.step = match self.step {
            Step::Load => {
                self.load(ring);
                Step::TransformSmall
            }
            Step::TransformSmall => {
                self.transform_small();
                Step::TransformLarge
            }
            Step::TransformLarge => {
                self.transform_large();
                Step::Read
            }
            Step::Read => {
                self.step = Step::Load;
                return Some(self.levels());
            }
        };
        None
    }

    /// Takes the samples with a Hann window, two of them as one point, in the order of the
    /// transform.
    #[inline(never)]
    fn load(&mut self, ring: &Ring) {
        const SCALE: f32 = 0.5 / 32_768.0;
        let mut samples = ring.samples();
        let rising = SINE.split_at(QUARTER).0.as_chunks::<2>().0;
        let falling = SINE.split_at(1).1.as_chunks::<2>().0;
        let mut place = 0;
        let mut take = |even: f32, odd: f32| {
            let [even, odd] =
                [even, odd].map(|cosine| samples.next().unwrap_or(0.0) * ((1.0 - cosine) * SCALE));
            if let Some(point) = self.points.get_mut(swapped(place)) {
                *point = [even, odd];
            }
            place += 1;
        };
        for [b, a] in falling.iter().rev() {
            take(*a, *b);
        }
        for [a, b] in rising {
            take(-a, -b);
        }
        for [b, a] in falling.iter().rev() {
            take(-a, -b);
        }
        for [a, b] in rising {
            take(*a, *b);
        }
    }

    #[inline(never)]
    fn transform_small(&mut self) {
        for [a, b, c, d] in self.points.as_chunks_mut::<4>().0 {
            [*a, *b, *c, *d] = combined([*a, *b, *c, *d]);
        }
        self.join_groups(4, MIDDLE);
    }

    #[inline(never)]
    fn transform_large(&mut self) {
        self.join_groups(MIDDLE, POINTS);
    }

    /// Joins four transforms of `size` points each time, until they have `end` points.
    #[inline]
    fn join_groups(&mut self, size: usize, end: usize) {
        let mut size = size;
        while size < end {
            for group in self.points.chunks_exact_mut(4 * size) {
                let (low, high) = group.split_at_mut(2 * size);
                let (a, b) = low.split_at_mut(size);
                let (c, d) = high.split_at_mut(size);
                let quarters = a.iter_mut().zip(b).zip(c).zip(d);
                for (step, (((a, b), c), d)) in (0..).step_by(QUARTER / size).zip(quarters) {
                    let turned = [
                        *a,
                        product(*b, turn(step)),
                        product(*c, turn(2 * step)),
                        product(*d, turn(3 * step)),
                    ];
                    [*a, *b, *c, *d] = combined(turned);
                }
            }
            size *= 4;
        }
    }

    #[inline(never)]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a frequency lies between 0 and the number of points"
    )]
    fn levels(&self) -> [f32; LEVELS] {
        const LOWEST_FREQUENCY: f32 = 20.0;
        const POINTS_PER_HERTZ: f32 = SAMPLES as f32 / SAMPLE_RATE;
        const OCTAVES_PER_LEVEL: f32 = 10.0 / LEVELS as f32;
        const DECIBELS_PER_OCTAVE_OF_POWER: f32 = 3.010_3;
        const LEAST_POWER: f32 = 0.99e-12;
        let frequency =
            |level: f32| LOWEST_FREQUENCY * POINTS_PER_HERTZ * exp2(level * OCTAVES_PER_LEVEL);
        let mut low = frequency(0.0);
        let mut level = 0.0;
        [(); LEVELS].map(|()| {
            let high = frequency(level + 1.0);
            let (first, last) = (low as usize + 1, (high as usize).min(POINTS - 1));
            let power = if first < last {
                self.largest_power(first, last)
            } else {
                let middle = frequency(level + 0.5);
                let below = middle as usize;
                let part = middle - below as f32;
                let [low, high] = [below.max(1), below + 1].map(|at| self.largest_power(at, at));
                low + part * (high - low)
            };
            low = high;
            level += 1.0;
            (DECIBELS_PER_OCTAVE_OF_POWER * log2(power.max(LEAST_POWER))).max(LOWEST_LEVEL)
        })
    }

    /// Returns the largest power from one frequency to another one, in steps of 21.5 Hz. A sine
    /// of full scale has a power of 1.
    #[expect(clippy::cast_precision_loss, reason = "the number of samples is exact")]
    fn largest_power(&self, first: usize, last: usize) -> f32 {
        const SCALE: f32 = 2.0 / SAMPLES as f32;
        let ups = self.points.get(first..=last).unwrap_or_default();
        let downs = self.points.get(POINTS - last..=POINTS - first);
        let downs = downs.unwrap_or_default().iter().rev();
        let mut largest = 0.0_f32;
        for ((step, [a, b]), [c, d]) in (first..).zip(ups).zip(downs) {
            let [x, y] = product([b + d, c - a], turn(step));
            let (x, y) = (a + c + x, b - d + y);
            largest = largest.max(x * x + y * y);
        }
        largest * (SCALE * SCALE)
    }
}

/// Returns the cosine and the sine of a part of a turn, in steps of a [`SAMPLES`]th.
fn turn(step: usize) -> [f32; 2] {
    let at = |place: usize| SINE.get(place).copied().unwrap_or(0.0);
    let rest = step % QUARTER;
    let [sine, cosine] = [at(rest), at(QUARTER - rest)];
    match step / QUARTER % 4 {
        0 => [cosine, sine],
        1 => [-sine, cosine],
        2 => [-cosine, -sine],
        _ => [sine, -cosine],
    }
}

/// Turns a point back by an angle.
fn product([a, b]: [f32; 2], [cosine, sine]: [f32; 2]) -> [f32; 2] {
    [a * cosine + b * sine, b * cosine - a * sine]
}

/// Transforms four points.
fn combined([a, b, c, d]: [[f32; 2]; 4]) -> [[f32; 2]; 4] {
    let even = [a[0] + c[0], a[1] + c[1]];
    let left = [a[0] - c[0], a[1] - c[1]];
    let odd = [b[0] + d[0], b[1] + d[1]];
    let right = [b[1] - d[1], d[0] - b[0]];
    [
        [even[0] + odd[0], even[1] + odd[1]],
        [left[0] + right[0], left[1] + right[1]],
        [even[0] - odd[0], even[1] - odd[1]],
        [left[0] - right[0], left[1] - right[1]],
    ]
}

/// Returns a place with its five digits of base four in the other order.
const fn swapped(place: usize) -> usize {
    let bits = place.reverse_bits() >> (usize::BITS - POINTS.ilog2());
    (bits & 0x155) << 1 | (bits >> 1) & 0x155
}
