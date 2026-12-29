//! An equalizer with a low shelf, two peaks, and a high shelf, and its
//! parameters.
//!
//! A shelf changes the level of everything below or above its frequency, and a
//! peak that of a band around its frequency.

use core::{
    array,
    f32::consts::{FRAC_1_SQRT_2, PI, SQRT_2},
    marker::PhantomData,
};

use crate::{SAMPLE_RATE, TICK_FRAMES, decibels_to_gain, parameter::parameter, ramp::Ramps, tan};

parameter! {
    /// The frequency of a band, from 40 to 16,000 Hz.
    ///
    /// It is the centre of a peak. At the frequency of a shelf, the gain has half
    /// its decibels.
    BandFrequency as hertz from 40.0 to 16_000.0
}

parameter! {
    /// The gain of a band, from -18 to 18 dB.
    Gain as decibels from -18.0 to 18.0
}

parameter! {
    /// The quality factor Q of a peak, from 0.25 to 4, without a unit.
    ///
    /// A higher value makes the peak narrower.
    Quality as value from 0.25 to 4.0
}

/// The setting of a shelf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    frequency: BandFrequency,
    gain: Gain,
}

impl Shelf {
    /// Creates the setting from the frequency and the gain of the shelf.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain) -> Self {
        Self { frequency, gain }
    }

    /// Returns the frequency at which the gain has half its decibels.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain far beyond the frequency.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }
}

/// The setting of a peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    frequency: BandFrequency,
    gain: Gain,
    quality: Quality,
}

impl Peak {
    /// Creates the setting from the centre, the gain at the centre, and the
    /// quality factor of the peak.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain, quality: Quality) -> Self {
        Self {
            frequency,
            gain,
            quality,
        }
    }

    /// Returns the centre.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain at the centre.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }

    /// Returns the quality factor.
    #[must_use]
    pub const fn quality(self) -> Quality {
        self.quality
    }
}

/// A stereo equalizer with a low shelf, two peaks, and a high shelf.
///
/// The four bands follow one another. Each is a [state-variable filter](crate::filter),
/// which remembers two values per channel. It stays stable while its parameters move,
/// however fast. The shelves are as steep as they can be without a bump
/// in their response.
///
/// # Examples
///
/// ```
/// use vave_dsp::eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf};
///
/// let flat = Peak::new(BandFrequency::new(1000.0)?, Gain::new(0.0)?, Quality::new(1.0)?);
/// let mut eq = Eq::new(
///     Shelf::new(BandFrequency::new(200.0)?, Gain::new(6.0206)?),
///     flat,
///     flat,
///     Shelf::new(BandFrequency::new(5000.0)?, Gain::new(-12.0)?),
/// );
/// let (mut left, mut right) = ([0.25; 4096], [0.0; 4096]);
/// eq.process(&mut left, &mut right);
/// assert!((left[4095] - 0.5).abs() < 0.001, "the low shelf doubles a constant");
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Eq {
    /// What the last change set, which saves the time to compute the same shape again.
    settings: (Shelf, Peak, Peak, Shelf),
    shape: Ramps<10, TICK_FRAMES, GROUP>,
    /// The inverse of the angle of each band to which `states` belong.
    inverses: [f32; 4],
    states: [[State; 4]; 2],
}

/// Ten numbers from which the coefficients of the bands follow with one division
/// for each band. Any mixture of two shapes is a shape too, because every number is
/// above 0.
///
/// A shelf has its frequency and the square root of its gain. A peak has its
/// frequency, the width of its numerator, and that of its denominator.
type Shape = [f32; 10];

#[derive(Clone, Copy, Debug, Default)]
struct State {
    /// The state of the band-pass, multiplied by the angle of the band.
    band: f32,
    /// The state of the low-pass.
    low: f32,
}

impl Eq {
    /// Creates an equalizer that has heard only silence.
    #[must_use]
    pub fn new(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Self {
        let shape = shape(low, first, second, high);
        Self {
            settings: (low, first, second, high),
            shape: Ramps::new(shape),
            inverses: [
                Filter::<Below>::new(numbers::<Below>(0, |place| shape[place])).inverse,
                Filter::<Neither>::new(numbers::<Neither>(1, |place| shape[place])).inverse,
                Filter::<Neither>::new(numbers::<Neither>(2, |place| shape[place])).inverse,
                Filter::<Above>::new(numbers::<Above>(3, |place| shape[place])).inverse,
            ],
            states: [[State::default(); 4]; 2],
        }
    }

    /// Changes all bands, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// The function is safe to call in the audio path. It costs four calls each of
    /// [`tan`] and [`decibels_to_gain`]. The change also makes [`process`](Self::process)
    /// compute the coefficients of each band that moves twice. A call with the settings that are
    /// already there costs almost nothing.
    pub fn set(&mut self, low: Shelf, first: Peak, second: Peak, high: Shelf) {
        let settings = (low, first, second, high);
        if settings != self.settings {
            self.settings = settings;
            self.shape.set_target(shape(low, first, second, high));
        }
    }

    /// Filters one slice of each channel in place. Both have the same length.
    ///
    /// A sample that is infinite or not a number spoils the output up to the end of the
    /// slices. The equalizer then starts again at rest. The function is safe to call in the
    /// audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let moving = self.shape.moving_frames(left.len().min(right.len()));
        self.run::<Below>(0, moving, left, right);
        self.run::<Neither>(1, moving, left, right);
        self.run::<Neither>(2, moving, left, right);
        self.run::<Above>(3, moving, left, right);
        self.shape.skip(moving);
        self.recover();
        self.fall_silent();
    }

    /// Filters both channels with one band, which moves in the first `moving` frames if
    /// any of its numbers does.
    #[inline(never)]
    fn run<S: Side>(&mut self, band: usize, moving: usize, left: &mut [f32], right: &mut [f32]) {
        let Self {
            shape,
            inverses,
            states: [left_states, right_states],
            ..
        } = self;
        let states = [&mut left_states[band], &mut right_states[band]];
        let mut run = Run {
            states,
            inverse: &mut inverses[band],
        };
        let start = STARTS[band];
        let moving = if shape.moves(start..start + S::NUMBERS) {
            moving
        } else {
            0
        };
        let (mut moving_left, left) = left.split_at_mut(moving);
        let (mut moving_right, right) = right.split_at_mut(moving);
        let numbers_at = |frames| numbers::<S>(band, |place| shape.value_before_end(place, frames));
        let mut last = None;
        for group in shape.groups(moving) {
            let filter = Filter::<S>::new(numbers_at(group.end));
            let before = last.unwrap_or_else(|| S::weights(numbers_at(group.end + GROUP)));
            let steps = filter.steps_from(before);
            last = Some(filter.weights);
            let (left_group, left_rest) = moving_left.split_at_mut(group.frames);
            let (right_group, right_rest) = moving_right.split_at_mut(group.frames);
            run.process(&filter, [left_group, right_group], &steps, group.later);
            (moving_left, moving_right) = (left_rest, right_rest);
        }
        if !left.is_empty() {
            let filter = Filter::<S>::new(numbers_at(0));
            run.process(&filter, [left, right], &AtRest, 0);
        }
    }

    /// Starts again at rest if a state is not finite. Such a value reaches the last band
    /// with the next frame, so the others need no check.
    #[inline]
    fn recover(&mut self) {
        let [[.., left], [.., right]] = &self.states;
        if !(left.low + right.low).is_finite() {
            self.states = [[State::default(); 4]; 2];
        }
    }

    /// Ends the decay of the bands that nobody can hear any more.
    #[inline]
    fn fall_silent(&mut self) {
        for state in self.states.as_flattened_mut() {
            if state.band.abs() + state.low.abs() < SILENT {
                *state = State::default();
            }
        }
    }
}

/// The states of one band in both channels, and the inverse of the angle to which they
/// belong.
struct Run<'a> {
    states: [&'a mut State; 2],
    inverse: &'a mut f32,
}

impl Run<'_> {
    /// Filters samples of both channels that end `later` frames before the end of their
    /// group.
    #[inline]
    fn process<S: Side>(
        &mut self,
        filter: &Filter<S>,
        channels: [&mut [f32]; 2],
        motion: &impl Motion,
        later: u16,
    ) {
        self.turn(filter);
        for (state, samples) in self.states.iter_mut().zip(channels) {
            filter.process(state, samples, motion, later);
        }
    }

    /// Makes the states belong to the angle of `filter`.
    #[inline]
    #[expect(
        clippy::float_cmp,
        reason = "an angle that stays the same leaves every bit of the states"
    )]
    fn turn<S>(&mut self, filter: &Filter<S>) {
        if filter.inverse != *self.inverse {
            let ratio = filter.angle * *self.inverse;
            for state in &mut self.states {
                state.band *= ratio;
            }
            *self.inverse = filter.inverse;
        }
    }
}

/// The first number of each band in a [`Shape`].
const STARTS: [usize; 4] = [0, 2, 5, 8];

/// Returns the numbers of a band. The last one of a shelf is 0.
#[inline]
fn numbers<S: Side>(band: usize, number: impl Fn(usize) -> f32) -> [f32; 3] {
    array::from_fn(|place| {
        if place < S::NUMBERS {
            number(STARTS[band] + place)
        } else {
            0.0
        }
    })
}

/// The number of frames that share the coefficients of the states while the bands change.
const GROUP: u16 = 16;
const GROUP_LENGTH: f32 = GROUP as f32;

/// The states below which a band falls silent, 400 dB below full scale. A decay would
/// otherwise reach the subnormal numbers, with which many processors are slow.
const SILENT: f32 = 1e-20;

/// The change of the output of a filter within a group.
trait Motion {
    /// Returns the shares for the first frame of a group from those for its last one.
    fn start(&self, end: Shares) -> Shares;

    /// Returns the shares for the next frame.
    fn next(&self, shares: Shares) -> Shares;
}

/// The motion of a filter whose band keeps its settings.
#[derive(Clone, Copy)]
struct AtRest;

impl Motion for AtRest {
    #[inline]
    fn start(&self, end: Shares) -> Shares {
        end
    }

    #[inline]
    fn next(&self, shares: Shares) -> Shares {
        shares
    }
}

/// The parts of a filter that its output adds to its input.
#[derive(Clone, Copy)]
struct Shares {
    /// The share of twice the band-pass, which has the angle as a factor.
    band: f32,
    /// The share of what the [`Side`] of the band adds.
    side: f32,
}

/// The change of the shares in each frame of a group. The shares move with every frame,
/// because stairs would add a tone to the change of a gain.
#[derive(Clone, Copy)]
struct Steps(Shares);

impl Motion for Steps {
    #[inline]
    fn start(&self, end: Shares) -> Shares {
        Shares {
            band: end.band - (GROUP_LENGTH - 1.0) * self.0.band,
            side: end.side - (GROUP_LENGTH - 1.0) * self.0.side,
        }
    }

    #[inline]
    fn next(&self, shares: Shares) -> Shares {
        Shares {
            band: shares.band + self.0.band,
            side: shares.side + self.0.side,
        }
    }
}

/// What a band raises beside the frequencies around its own.
trait Side {
    /// How many numbers of a [`Shape`] the band has. The second one of a shelf is the root of
    /// the gain far from its frequency.
    const NUMBERS: usize;

    /// Returns the damping from the numbers of the band.
    fn damping(numbers: [f32; 3]) -> f32;

    /// Returns the shares, of which that of the band-pass is multiplied by the angle. This
    /// needs no division.
    fn weights(numbers: [f32; 3]) -> Shares;

    /// Returns `sample` with this part, from the state of the low-pass and from the input
    /// less this state.
    fn raise(sample: f32, share: f32, low: f32, rise: f32) -> f32;
}

/// A low shelf also raises the low-pass.
struct Below;

/// A peak raises nothing else.
struct Neither;

/// A high shelf also raises the high-pass.
struct Above;

impl Side for Below {
    const NUMBERS: usize = 2;

    #[inline]
    fn damping(_: [f32; 3]) -> f32 {
        SQRT_2
    }

    #[inline]
    fn weights([angle, gain, _]: [f32; 3]) -> Shares {
        let side = gain * gain - 1.0;
        Shares {
            band: FRAC_1_SQRT_2 * (gain - 1.0) + 0.5 * side * angle,
            side,
        }
    }

    #[inline]
    fn raise(sample: f32, share: f32, low: f32, _: f32) -> f32 {
        sample + share * low
    }
}

impl Side for Neither {
    const NUMBERS: usize = 3;

    #[inline]
    fn damping([_, _, cut]: [f32; 3]) -> f32 {
        cut
    }

    #[inline]
    fn weights([_, boost, cut]: [f32; 3]) -> Shares {
        Shares {
            band: 0.5 * (boost - cut),
            side: 0.0,
        }
    }

    #[inline]
    fn raise(sample: f32, _: f32, _: f32, _: f32) -> f32 {
        sample
    }
}

impl Side for Above {
    const NUMBERS: usize = 2;

    #[inline]
    fn damping(_: [f32; 3]) -> f32 {
        SQRT_2
    }

    #[inline]
    fn weights([angle, gain, _]: [f32; 3]) -> Shares {
        let side = gain * gain - 1.0;
        Shares {
            band: FRAC_1_SQRT_2 * gain * (1.0 - gain) - 0.5 * side * angle,
            side,
        }
    }

    #[inline]
    fn raise(sample: f32, share: f32, _: f32, rise: f32) -> f32 {
        sample + share * rise
    }
}

/// The filter of a band.
///
/// It is a state-variable filter with the trapezoidal rule, which adds a share of its
/// band-pass, and for a shelf also of its low-pass or high-pass, to its input. The sum of
/// the squares of its two states cannot grow without an input, whatever the angle and the
/// damping do from one frame to the next, so the filter is stable while they move. A tone
/// far below the frequency of a band leaves nearly the same states at every setting, so a
/// change does not click.
///
/// The state of the band-pass is stored with the angle as a factor. This saves a
/// multiplication for each sample, and a new angle has to change the state.
struct Filter<S> {
    /// The tangent of half the angle that the frequency turns in one sample.
    angle: f32,
    inverse: f32,
    /// The shares of the state and of the input in twice the band-pass, which has the angle
    /// as a factor too.
    kept: f32,
    taken: f32,
    weights: Shares,
    shares: Shares,
    side: PhantomData<S>,
}

impl<S: Side> Filter<S> {
    #[inline]
    fn new(numbers: [f32; 3]) -> Self {
        let angle = numbers[0];
        let sum = 1.0 + angle * (angle + S::damping(numbers));
        let scale = 1.0 / (angle * sum);
        let (inverse, kept) = (sum * scale, 2.0 * angle * scale);
        let weights = S::weights(numbers);
        Self {
            angle,
            inverse,
            kept,
            taken: angle * angle * kept,
            weights,
            shares: Shares {
                band: weights.band * inverse,
                side: weights.side,
            },
            side: PhantomData,
        }
    }

    /// Returns the steps of a group that begins with the weights `last`, which may belong
    /// to another angle.
    #[inline]
    fn steps_from(&self, last: Shares) -> Steps {
        const SHARE: f32 = 1.0 / GROUP_LENGTH;
        Steps(Shares {
            band: SHARE * (self.weights.band - last.band) * self.inverse,
            side: SHARE * (self.weights.side - last.side),
        })
    }

    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32, shares: Shares) {
        let low = state.low;
        let rise = *sample - low;
        let band = self.kept * state.band + self.taken * rise;
        state.band = band - state.band;
        state.low = low + band;
        *sample = S::raise(*sample, shares.side, low, rise) + shares.band * band;
    }

    /// Filters 8 frames without a jump, because each one takes as long as four
    /// multiplications. Returns the shares for the next frame.
    #[expect(
        clippy::inline_always,
        reason = "the frames are computed in registers, which a call would save and load"
    )]
    #[inline(always)]
    fn process_eight(
        &self,
        state: &mut State,
        samples: &mut [f32; 8],
        mut shares: Shares,
        motion: &impl Motion,
    ) -> Shares {
        let mut advance = |sample| {
            self.advance(state, sample, shares);
            shares = motion.next(shares);
        };
        let [first, second, third, fourth, fifth, sixth, seventh, eighth] = samples;
        advance(first);
        advance(second);
        advance(third);
        advance(fourth);
        advance(fifth);
        advance(sixth);
        advance(seventh);
        advance(eighth);
        shares
    }

    #[inline]
    fn process(&self, state: &mut State, samples: &mut [f32], motion: &impl Motion, later: u16) {
        let mut local = *state;
        let mut shares = motion.start(self.shares);
        for _ in samples.len() + usize::from(later)..GROUP.into() {
            shares = motion.next(shares);
        }
        let (eights, rest) = samples.as_chunks_mut();
        for eight in eights {
            shares = self.process_eight(&mut local, eight, shares, motion);
        }
        for sample in rest {
            self.advance(&mut local, sample, shares);
            shares = motion.next(shares);
        }
        *state = local;
    }
}

fn shape(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Shape {
    let (low_root, high_root) = (fourth_root(low.gain), fourth_root(high.gain));
    let [first_boost, first_cut] = widths(first);
    let [second_boost, second_cut] = widths(second);
    [
        warped(low.frequency) / low_root,
        low_root * low_root,
        warped(first.frequency),
        first_boost,
        first_cut,
        warped(second.frequency),
        second_boost,
        second_cut,
        warped(high.frequency) * high_root,
        high_root * high_root,
    ]
}

/// Returns the frequency that the bilinear transform moves to `frequency`.
fn warped(frequency: BandFrequency) -> f32 {
    tan(PI / SAMPLE_RATE * frequency.hertz())
}

/// Returns the fourth root of `gain` as a factor.
fn fourth_root(gain: Gain) -> f32 {
    decibels_to_gain(0.25 * gain.decibels())
}

/// Returns the bandwidths of the numerator and of the denominator of a peak.
fn widths(peak: Peak) -> [f32; 2] {
    let root = fourth_root(peak.gain);
    let square = root * root;
    let cut = 1.0 / (peak.quality.value() * square);
    [cut * square * square, cut]
}
