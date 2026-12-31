//! An equalizer with a low shelf, two peaks, and a high shelf, and its
//! parameters.
//!
//! A shelf changes the level of everything below or above its frequency, and a
//! peak that of a band around its frequency.

use core::{
    f32::consts::{FRAC_1_SQRT_2, PI, SQRT_2},
    mem,
};

mod response;

pub use response::Response;

use crate::{
    SAMPLE_RATE, TICK_FRAMES, decibels_to_gain, parameter::parameter, ramp::Ramps, tan, unrolled,
};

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
    shape: Ramps<10, TICK_FRAMES>,
    /// The inverse of the angle of each band to which `states` belong.
    inverses: [f32; 4],
    /// The states of each band in both channels.
    states: [[State; 2]; 4],
}

/// The numbers of the four bands after one another, from which the coefficients follow with
/// one division for each band. Any mixture of two shapes is a shape too, because each number
/// is above 0.
///
/// The first number of a band is its frequency, as the tangent of half the angle that it turns
/// in one sample. A shelf then has the square root of its gain, and a peak has its widths in
/// the numerator and in the denominator.
type Shape = [f32; NUMBERS];

const NUMBERS: usize = 10;

#[derive(Clone, Copy, Debug, Default)]
struct State {
    /// The state of the band-pass, multiplied by the angle of the band.
    band: f32,
    /// The state of the low-pass.
    low: f32,
}

impl State {
    /// Returns the state, or one at rest if nobody can hear its decay any more.
    #[inline]
    fn or_silent(self) -> Self {
        if self.band.abs() + self.low.abs() < SILENT {
            Self::default()
        } else {
            self
        }
    }
}

impl Eq {
    /// Creates an equalizer that has heard only silence.
    #[must_use]
    pub fn new(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Self {
        let shape = shape(low, first, second, high);
        Self {
            settings: (low, first, second, high),
            shape: Ramps::new(shape),
            inverses: BANDS
                .map(|band| band.numbers(&shape)[0])
                .map(|angle| 1.0 / angle),
            states: [[State::default(); 2]; 4],
        }
    }

    /// Changes all bands, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// The function is safe to call in the audio path. It costs one call each of [`tan`] and
    /// [`decibels_to_gain`] for each band whose setting is new. The change also makes
    /// [`process`](Self::process) compute the coefficients of these bands twice. A call with
    /// the settings that are already there costs almost nothing.
    pub fn set(&mut self, low: Shelf, first: Peak, second: Peak, high: Shelf) {
        let settings = (low, first, second, high);
        let last = mem::replace(&mut self.settings, settings);
        if settings == last {
            return;
        }
        let mut shape = self.shape.target();
        let [low_band, first_band, second_band, high_band] = &BANDS;
        if low != last.0 {
            low_band.put(&mut shape, below(low));
        }
        if first != last.1 {
            first_band.put(&mut shape, around(first));
        }
        if second != last.2 {
            second_band.put(&mut shape, around(second));
        }
        if high != last.3 {
            high_band.put(&mut shape, above(high));
        }
        self.shape.set_target(shape);
    }

    /// Filters one slice of each channel in place. Both have the same length.
    ///
    /// A sample that is infinite or not a number spoils the output up to the end of the
    /// slices. The equalizer then starts again at rest. The function is safe to call in the
    /// audio path.
    #[inline(never)]
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let moving = self.shape.moving_frames(frames);
        let remaining = self.shape.remaining();
        let (target, step) = self.shape.lines();
        let states = self.inverses.iter_mut().zip(&mut self.states);
        for (band, (inverse, states)) in BANDS.iter().zip(states) {
            let line = BandLine {
                target: band.numbers(target),
                step: band.numbers(step),
            };
            let run = BandRun { inverse, states };
            let channels = [&mut left[..frames], &mut right[..frames]];
            let moving = if line.moves() { moving } else { 0 };
            match band.kind {
                Kind::LowShelf => run.process::<Below>(channels, &line, remaining, moving),
                Kind::Peak => run.process::<Neither>(channels, &line, remaining, moving),
                Kind::HighShelf => run.process::<Above>(channels, &line, remaining, moving),
            }
        }
        self.shape.skip(moving);
        self.recover();
    }

    /// Starts again at rest if a state is not finite. Such a value reaches the last band
    /// with the next frame, so the others need no check.
    #[inline]
    fn recover(&mut self) {
        let [.., [left, right]] = &self.states;
        if !(left.low + right.low).is_finite() {
            self.states = [[State::default(); 2]; 4];
        }
    }
}

/// The number of frames that share the coefficients of the states while the bands change.
const GROUP: u16 = 16;

const GROUP_LENGTH: f32 = GROUP as f32;

/// The states below which a band falls silent, 400 dB below full scale. A decay would
/// otherwise reach the subnormal numbers, with which many processors are slow.
const SILENT: f32 = 1e-20;

/// What a band raises.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    LowShelf,
    Peak,
    HighShelf,
}

impl Kind {
    /// The numbers of a band in a [`Shape`].
    const fn numbers(self) -> usize {
        match self {
            Self::LowShelf | Self::HighShelf => 2,
            Self::Peak => 3,
        }
    }
}

/// A band of the equalizer.
struct Band {
    kind: Kind,
    /// The place of its first number in a [`Shape`].
    start: usize,
}

const BANDS: [Band; 4] = [
    Band {
        kind: Kind::LowShelf,
        start: 0,
    },
    Band {
        kind: Kind::Peak,
        start: 2,
    },
    Band {
        kind: Kind::Peak,
        start: 5,
    },
    Band {
        kind: Kind::HighShelf,
        start: 8,
    },
];

const _: () = {
    let mut end = 0;
    let mut place = 0;
    while place < BANDS.len() {
        assert!(BANDS[place].start == end, "the bands follow one another");
        end += BANDS[place].kind.numbers();
        place += 1;
    }
    assert!(end == NUMBERS, "the bands fill a shape");
};

impl Band {
    /// Writes the numbers of this band into `shape`.
    #[inline]
    fn put<const N: usize>(&self, shape: &mut Shape, numbers: [f32; N]) {
        debug_assert_eq!(N, self.kind.numbers());
        shape[self.start..][..N].copy_from_slice(&numbers);
    }

    /// Returns the numbers of this band. A shelf has only two, so its last one is 0.
    #[inline]
    fn numbers(&self, shape: &Shape) -> [f32; 3] {
        let last = if self.kind == Kind::Peak {
            shape[self.start + 2]
        } else {
            0.0
        };
        [shape[self.start], shape[self.start + 1], last]
    }
}

/// The numbers of a band on their way.
struct BandLine {
    target: [f32; 3],
    step: [f32; 3],
}

impl BandLine {
    #[inline]
    fn moves(&self) -> bool {
        self.step.iter().any(|step| *step != 0.0)
    }

    /// Returns the numbers at this many frames before the end.
    #[inline]
    fn before_end(&self, frames: u16) -> [f32; 3] {
        let frames = f32::from(frames);
        let ([angle, gain, last], steps) = (self.target, self.step);
        [
            angle - steps[0] * frames,
            gain - steps[1] * frames,
            last - steps[2] * frames,
        ]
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

impl Shares {
    #[inline]
    fn after(self, step: Self) -> Self {
        Self {
            band: self.band + step.band,
            side: self.side + step.side,
        }
    }

    /// Returns the shares in the first frame of a group from those in its last frame.
    #[inline]
    fn at_start(self, step: Self) -> Self {
        Self {
            band: self.band - (GROUP_LENGTH - 1.0) * step.band,
            side: self.side - (GROUP_LENGTH - 1.0) * step.side,
        }
    }
}

/// What a band raises beside the frequencies around its own.
trait Side {
    /// Returns the shares, of which the one of the band-pass is multiplied by the angle.
    fn shares(numbers: [f32; 3]) -> Shares;

    /// Returns the damping of the filter.
    fn damping(numbers: [f32; 3]) -> f32;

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
    #[inline]
    fn shares([angle, gain, _]: [f32; 3]) -> Shares {
        let side = gain * gain - 1.0;
        Shares {
            band: FRAC_1_SQRT_2 * (gain - 1.0) + 0.5 * side * angle,
            side,
        }
    }

    #[inline]
    fn damping(_: [f32; 3]) -> f32 {
        SQRT_2
    }

    #[inline]
    fn raise(sample: f32, share: f32, low: f32, _: f32) -> f32 {
        sample + share * low
    }
}

impl Side for Neither {
    #[inline]
    fn shares([_, boost, cut]: [f32; 3]) -> Shares {
        Shares {
            band: 0.5 * (boost - cut),
            side: 0.0,
        }
    }

    #[inline]
    fn damping([.., cut]: [f32; 3]) -> f32 {
        cut
    }

    #[inline]
    fn raise(sample: f32, _: f32, _: f32, _: f32) -> f32 {
        sample
    }
}

impl Side for Above {
    #[inline]
    fn shares([angle, gain, _]: [f32; 3]) -> Shares {
        let side = gain * gain - 1.0;
        Shares {
            band: FRAC_1_SQRT_2 * gain * (1.0 - gain) - 0.5 * side * angle,
            side,
        }
    }

    #[inline]
    fn damping(_: [f32; 3]) -> f32 {
        SQRT_2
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
struct Filter {
    /// The tangent of half the angle that the frequency turns in one sample.
    angle: f32,
    inverse: f32,
    /// The shares of the state and of the input in twice the band-pass, which has the angle
    /// as a factor too.
    kept: f32,
    taken: f32,
    shares: Shares,
}

impl Filter {
    /// Creates the filter from the numbers and the [shares](Side::shares) of a band.
    #[inline]
    fn new(angle: f32, damping: f32, shares: Shares) -> Self {
        let sum = 1.0 + angle * (angle + damping);
        let scale = 1.0 / (angle * sum);
        let (inverse, kept) = (sum * scale, 2.0 * angle * scale);
        Self {
            angle,
            inverse,
            kept,
            taken: angle * angle * kept,
            shares: Shares {
                band: shares.band * inverse,
                side: shares.side,
            },
        }
    }

    /// Makes the states belong to the angle of this filter. `last` is the inverse of the angle
    /// to which they belong.
    #[inline]
    #[expect(
        clippy::float_cmp,
        reason = "an angle that stays the same leaves every bit of the states"
    )]
    fn turn(&self, last: &mut f32, states: &mut [State; 2]) {
        if self.inverse != *last {
            let ratio = self.angle * *last;
            for state in states {
                state.band *= ratio;
            }
            *last = self.inverse;
        }
    }

    #[inline]
    fn advance<S: Side>(&self, state: &mut State, sample: &mut f32, shares: Shares) {
        let low = state.low;
        let rise = *sample - low;
        let band = self.kept * state.band + self.taken * rise;
        state.band = band - state.band;
        state.low = low + band;
        *sample = S::raise(*sample, shares.side, low, rise) + shares.band * band;
    }
}

/// A band and its states.
struct BandRun<'a> {
    /// The inverse of the angle to which the states belong.
    inverse: &'a mut f32,
    states: &'a mut [State; 2],
}

impl BandRun<'_> {
    /// Filters the first `moving` frames while the band moves, and the others while it rests.
    /// `remaining` is the number of frames from the start to the end of the way. Both channels
    /// have the same length.
    #[inline]
    fn process<S: Side>(
        mut self,
        channels: [&mut [f32]; 2],
        line: &BandLine,
        remaining: u16,
        moving: usize,
    ) {
        let [(left, left_rest), (right, right_rest)] =
            channels.map(|samples| split(samples, moving));
        if !left.is_empty() {
            self.follow::<S>([left, right], line, remaining);
        }
        if !left_rest.is_empty() {
            self.rest::<S>([left_rest, right_rest], line.target);
        }
    }

    /// Filters both channels together, so that the shares move once for each frame. They move
    /// with every frame, because stairs would add a tone to the change of a gain.
    ///
    /// The groups count from the end, so a frame has the same coefficients however the frames
    /// are split.
    #[inline(never)]
    fn follow<S: Side>(
        &mut self,
        [mut left, mut right]: [&mut [f32]; 2],
        line: &BandLine,
        mut remaining: u16,
    ) {
        let mut last = S::shares(line.before_end(remaining.next_multiple_of(GROUP)));
        while !left.is_empty() {
            let end = remaining.saturating_sub(1) / GROUP * GROUP;
            let numbers = line.before_end(end);
            let shares = S::shares(numbers);
            let filter = Filter::new(numbers[0], S::damping(numbers), shares);
            filter.turn(self.inverse, self.states);
            let step = Shares {
                band: (1.0 / GROUP_LENGTH) * (shares.band - last.band) * filter.inverse,
                side: (1.0 / GROUP_LENGTH) * (shares.side - last.side),
            };
            last = shares;
            let mut shares = filter.shares.at_start(step);
            for _ in remaining - end..GROUP {
                shares = shares.after(step);
            }
            let count = usize::from(remaining - end).min(left.len());
            let (left_group, left_rest) = split(left, count);
            let (right_group, right_rest) = split(right, count);
            let [mut left_state, mut right_state] = *self.states;
            unrolled::each_frame(left_group, right_group, |left, right| {
                filter.advance::<S>(&mut left_state, left, shares);
                filter.advance::<S>(&mut right_state, right, shares);
                shares = shares.after(step);
            });
            *self.states = [left_state.or_silent(), right_state.or_silent()];
            (left, right) = (left_rest, right_rest);
            remaining = end;
        }
    }

    /// Filters one channel after the other, which leaves enough registers for all values.
    #[inline(never)]
    fn rest<S: Side>(&mut self, channels: [&mut [f32]; 2], numbers: [f32; 3]) {
        let filter = Filter::new(numbers[0], S::damping(numbers), S::shares(numbers));
        filter.turn(self.inverse, self.states);
        for (state, samples) in self.states.iter_mut().zip(channels) {
            let mut local = *state;
            unrolled::each(samples, |sample| {
                filter.advance::<S>(&mut local, sample, filter.shares);
            });
            *state = local.or_silent();
        }
    }
}

/// Splits off the first `count` samples, of which there have to be that many.
///
/// The limit shows the compiler that the split cannot fail, so the firmware needs no code for
/// that. The tests find a caller that asks for more.
#[inline]
fn split(samples: &mut [f32], count: usize) -> (&mut [f32], &mut [f32]) {
    debug_assert!(count <= samples.len(), "a part ends behind the samples");
    samples.split_at_mut(count.min(samples.len()))
}

fn shape(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Shape {
    let [low_band, first_band, second_band, high_band] = &BANDS;
    let mut shape = [0.0; NUMBERS];
    low_band.put(&mut shape, below(low));
    first_band.put(&mut shape, around(first));
    second_band.put(&mut shape, around(second));
    high_band.put(&mut shape, above(high));
    shape
}

/// Returns the numbers of a low shelf.
fn below(shelf: Shelf) -> [f32; 2] {
    let root = fourth_root(shelf.gain);
    [warped(shelf.frequency) / root, root * root]
}

/// Returns the numbers of a high shelf.
fn above(shelf: Shelf) -> [f32; 2] {
    let root = fourth_root(shelf.gain);
    [warped(shelf.frequency) * root, root * root]
}

/// Returns the numbers of a peak.
fn around(peak: Peak) -> [f32; 3] {
    let [boost, cut] = widths(peak);
    [warped(peak.frequency), boost, cut]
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
