//! An equalizer with four bands and its parameters.
//!
//! The lowest and the highest band are a shelf, which changes the level of everything below or
//! above its frequency, or a cut, which takes it away. The two bands between them are a bell,
//! which changes the level around its frequency, or a notch, which takes the frequency away.

use core::{f32::consts::PI, mem};

mod pair;
mod response;
mod section;

pub use response::Response;

use pair::PairRun;
use section::{Edge, Section, Shares, bell_section, split_band};

use crate::{
    SAMPLE_RATE, TICK_FRAMES, decibels_to_gain, parameter::parameter, ramp::Ramps, tan, unrolled,
};

parameter! {
    /// The frequency of a band, from 40 to 16,000 Hz.
    ///
    /// It is the centre of a bell or a notch. At the frequency of a shelf, the gain has half
    /// its decibels, and at that of a cut, the level is 3 dB lower.
    BandFrequency as hertz from 40.0 to 16_000.0
}

parameter! {
    /// The gain of a band, from -18 to 18 dB.
    Gain as decibels from -18.0 to 18.0
}

parameter! {
    /// The quality factor Q of a bell or a notch, from 0.25 to 4, without a unit.
    ///
    /// A higher value makes the band narrower.
    Quality as value from 0.25 to 4.0
}

/// What the lowest or the highest band does.
#[expect(
    clippy::exhaustive_enums,
    reason = "a picture of the equalizer has to know every type"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeType {
    /// It changes the level beyond its frequency.
    #[default]
    Shelf,
    /// It takes away what lies beyond its frequency, with 6 dB per octave.
    Cut6,
    /// It does so with 12 dB per octave.
    Cut12,
    /// It does so with 24 dB per octave.
    Cut24,
}

/// What one of the two bands in the middle does.
///
/// The slope is that of the sides far from the frequency. The quality factor sets the width at
/// each slope: the distance between the frequencies at which a bell has half its decibels, or at
/// which a notch lowers the level by 3 dB.
#[expect(
    clippy::exhaustive_enums,
    reason = "a picture of the equalizer has to know every type"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MiddleType {
    /// It changes the level around its frequency, with sides of 6 dB per octave.
    #[default]
    Bell6,
    /// It does so with a flatter top and sides of 12 dB per octave.
    Bell12,
    /// It takes its frequency away, with sides of 6 dB per octave.
    Notch6,
    /// It does so with sides of 12 dB per octave.
    Notch12,
}

impl EdgeType {
    /// Every type, in the order in which a list of choices names them.
    pub const ALL: [Self; 4] = [Self::Shelf, Self::Cut6, Self::Cut12, Self::Cut24];

    /// Returns whether the band has a side of 24 dB per octave, which takes a second filter.
    const fn is_steep(self) -> bool {
        matches!(self, Self::Cut24)
    }
}

impl MiddleType {
    /// Every type, in the order in which a list of choices names them.
    pub const ALL: [Self; 4] = [Self::Bell6, Self::Bell12, Self::Notch6, Self::Notch12];

    /// Returns whether the band has sides of 12 dB per octave, which take a second filter.
    const fn is_steep(self) -> bool {
        matches!(self, Self::Bell12 | Self::Notch12)
    }
}

/// The types of the four bands of an equalizer.
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller that chooses the types has to know every band"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BandTypes {
    /// The type of the lowest band.
    pub low: EdgeType,
    /// The types of the two bands in the middle.
    pub middle: [MiddleType; 2],
    /// The type of the highest band.
    pub high: EdgeType,
}

impl BandTypes {
    /// Returns whether any band has the steepest slope of its type, which needs a second filter.
    #[must_use]
    pub const fn is_steep(self) -> bool {
        let [first, second] = self.middle;
        self.low.is_steep() || first.is_steep() || second.is_steep() || self.high.is_steep()
    }

    /// The most bands that may have the steepest slope of their type, because each of them needs
    /// a second filter, and all tracks together have little time.
    pub const MOST_STEEP: usize = 1;

    /// Returns the types with which an equalizer has the time that it may take. From the lowest
    /// band up, [`MOST_STEEP`](Self::MOST_STEEP) bands keep the steepest slope. Each further one
    /// gets the next one below it.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::eq::{BandTypes, EdgeType, MiddleType};
    ///
    /// let wanted = BandTypes {
    ///     low: EdgeType::Cut24,
    ///     middle: [MiddleType::Bell6, MiddleType::Notch12],
    ///     high: EdgeType::Cut24,
    /// };
    /// let limited = wanted.limited();
    /// assert_eq!(limited.low, EdgeType::Cut24);
    /// assert_eq!(limited.middle, [MiddleType::Bell6, MiddleType::Notch6]);
    /// assert_eq!(limited.high, EdgeType::Cut12);
    /// ```
    #[must_use]
    pub fn limited(mut self) -> Self {
        let mut steep = 0;
        let mut is_too_much = |is_steep: bool| {
            steep += usize::from(is_steep);
            is_steep && steep > Self::MOST_STEEP
        };
        if is_too_much(self.low.is_steep()) {
            self.low = EdgeType::Cut12;
        }
        for middle in &mut self.middle {
            if is_too_much(middle.is_steep()) {
                *middle = match middle {
                    MiddleType::Bell6 | MiddleType::Bell12 => MiddleType::Bell6,
                    MiddleType::Notch6 | MiddleType::Notch12 => MiddleType::Notch6,
                };
            }
        }
        if is_too_much(self.high.is_steep()) {
            self.high = EdgeType::Cut12;
        }
        self
    }
}

/// The setting of the lowest or the highest band, which is a shelf unless
/// [`with_type`](Self::with_type) makes it a cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    frequency: BandFrequency,
    gain: Gain,
    edge: EdgeType,
}

impl Shelf {
    /// Creates the setting from the frequency and the gain of the shelf.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain) -> Self {
        Self {
            frequency,
            gain,
            edge: EdgeType::Shelf,
        }
    }

    /// Returns the same setting with another type. A cut ignores the gain.
    #[must_use]
    pub const fn with_type(self, edge: EdgeType) -> Self {
        Self { edge, ..self }
    }

    /// Returns the type.
    #[must_use]
    pub const fn edge_type(self) -> EdgeType {
        self.edge
    }

    /// Returns the frequency of the band.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain of a shelf far beyond the frequency.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }
}

/// The setting of a band in the middle, which is a bell with sides of 6 dB per octave unless
/// [`with_type`](Self::with_type) gives it another type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bell {
    frequency: BandFrequency,
    gain: Gain,
    quality: Quality,
    middle: MiddleType,
}

impl Bell {
    /// Creates the setting from the centre, the gain at the centre, and the
    /// quality factor of the bell.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain, quality: Quality) -> Self {
        Self {
            frequency,
            gain,
            quality,
            middle: MiddleType::Bell6,
        }
    }

    /// Returns the same setting with another type. A notch ignores the gain.
    #[must_use]
    pub const fn with_type(self, middle: MiddleType) -> Self {
        Self { middle, ..self }
    }

    /// Returns the type.
    #[must_use]
    pub const fn middle_type(self) -> MiddleType {
        self.middle
    }

    /// Returns the centre.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain of a bell at the centre.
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

/// A stereo equalizer with four bands.
///
/// The bands follow one another. Each is a [state-variable filter](crate::filter), or two of
/// them for a cut with 24 dB per octave and for a bell or a notch with 12 dB per octave. A
/// filter remembers two values per channel. It stays stable while its parameters move,
/// however fast. The shelves are as steep as they can be without a bump
/// in their response.
///
/// # Examples
///
/// ```
/// use vave_dsp::eq::{BandFrequency, Bell, Eq, Gain, Quality, Shelf};
///
/// let flat = Bell::new(BandFrequency::new(1000.0)?, Gain::new(0.0)?, Quality::new(1.0)?);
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
    settings: (Shelf, Bell, Bell, Shelf),
    shape: Ramps<NUMBERS, TICK_FRAMES>,
    /// The two filters of each band. Only steep types use the second one.
    filters: [[Memory; 2]; 4],
}

/// What a filter remembers.
#[derive(Clone, Copy, Debug)]
struct Memory {
    /// The inverse of the angle to which the states belong.
    inverse: f32,
    /// The states of both channels.
    states: [State; 2],
}

impl Memory {
    const SILENCE: Self = Self {
        inverse: 1.0,
        states: [State {
            band: 0.0,
            low: 0.0,
        }; 2],
    };
}

/// The numbers of the four bands, from which the coefficients follow with
/// one or two divisions for each filter. Any mixture of two shapes of the same types is a shape
/// too, because each angle and each damping is above 0.
///
/// The first number of a band is its frequency, as the tangent of half the angle that it turns
/// in one sample. A shelf then has the square root of its gain, and a bell with 6 dB per octave
/// has its widths in the numerator and in the denominator. One with 12 dB per octave has
/// the numbers of [`split_band`], whose shares may have any sign.
type Shape = [f32; NUMBERS];

const NUMBERS: usize = 14;

/// The numbers of the largest band.
type Numbers = [f32; 5];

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
    pub fn new(low: Shelf, first: Bell, second: Bell, high: Shelf) -> Self {
        Self {
            settings: (low, first, second, high),
            shape: Ramps::new(shape(low, first, second, high)),
            filters: [[Memory::SILENCE; 2]; 4],
        }
    }

    /// Changes all bands, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// Only a new type of a band takes effect at once, which clicks. A caller that wants no click
    /// fades to a new equalizer instead, which has the new type from its start.
    ///
    /// The function is safe to call in the audio path. It costs one call each of [`tan`] and
    /// [`decibels_to_gain`] for each band whose setting is new. The change also makes
    /// [`process`](Self::process) compute the coefficients of these bands twice. A call with
    /// the settings that are already there costs almost nothing.
    pub fn set(&mut self, low: Shelf, first: Bell, second: Bell, high: Shelf) {
        let settings = (low, first, second, high);
        let last = mem::replace(&mut self.settings, settings);
        if settings == last {
            return;
        }
        let mut shape = self.shape.target();
        if low != last.0 {
            put(&mut shape, LOW, below(low));
        }
        if first != last.1 {
            put(&mut shape, FIRST, around(first));
        }
        if second != last.2 {
            put(&mut shape, SECOND, around(second));
        }
        if high != last.3 {
            put(&mut shape, HIGH, above(high));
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
        let remaining = self.shape.remaining();
        let moving = frames.min(remaining.into());
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        let mut pass = Pass {
            lines: self.shape.lines(),
            remaining,
            moving,
            channels: [left, right],
        };
        let (low, first, second, high) = &self.settings;
        let [low_run, first_run, second_run, high_run] = &mut self.filters;
        pass.run::<Below, LOW, 2>(Edge::below(low.edge, 0), &mut low_run[0]);
        pass.run_middle::<FIRST>(first.middle, first_run);
        pass.run_middle::<SECOND>(second.middle, second_run);
        pass.run::<Above, HIGH, 2>(Edge::above(high.edge, 0), &mut high_run[0]);
        if low.edge.is_steep() || high.edge.is_steep() {
            pass.run_second_edges([low.edge, high.edge], [&mut low_run[1], &mut high_run[1]]);
        }
        self.shape.skip(moving);
        self.recover();
    }

    /// Starts again at rest if a state is not finite. Such a value comes from the input and reaches
    /// the first filter of the last band with the next frame, so the others need no check.
    #[inline]
    fn recover(&mut self) {
        let [.., [high, _]] = &self.filters;
        let [left, right] = &high.states;
        if !(left.low + right.low).is_finite() {
            self.filters = [[Memory::SILENCE; 2]; 4];
        }
    }
}

/// The number of frames that share the coefficients of the states while the bands change.
const GROUP: u16 = 16;

const GROUP_LENGTH: f32 = GROUP as f32;

/// The states below which a band falls silent, 400 dB below full scale. A decay would
/// otherwise reach the subnormal numbers, with which many processors are slow.
const SILENT: f32 = 1e-20;

/// The place of the first number of each band in a [`Shape`]. The shelves come first, so that
/// five numbers follow each place.
const LOW: usize = 0;
const HIGH: usize = 2;
const FIRST: usize = 4;
const SECOND: usize = 9;

const _: () = assert!(
    HIGH == LOW + 2 && FIRST == HIGH + 2 && SECOND == FIRST + 5 && NUMBERS == SECOND + 5,
    "the numbers of the bands follow one another and fill the shape"
);

/// Writes the numbers of a band into `shape`.
#[inline]
fn put<const N: usize>(shape: &mut Shape, start: usize, numbers: [f32; N]) {
    shape[start..][..N].copy_from_slice(&numbers);
}

/// The frames that all bands filter, and the way of their numbers.
struct Pass<'a> {
    /// The numbers at the end, and their steps in each frame.
    lines: (&'a Shape, &'a Shape),
    /// The number of frames from the start to the end of the way.
    remaining: u16,
    /// The number of frames that move if a band moves at all.
    moving: usize,
    channels: [&'a mut [f32]; 2],
}

impl<'a> Pass<'a> {
    /// Runs a filter of the band whose first number lies at `START` and that uses `COUNT` numbers.
    #[inline]
    fn run<S: Side, const START: usize, const COUNT: usize>(
        &mut self,
        law: S::Law,
        memory: &mut Memory,
    ) {
        let Some((line, moving)) = self.line::<START, COUNT>() else {
            return;
        };
        let [left, right] = &mut self.channels;
        BandRun { memory }.process::<S>(law, [left, right], &line, self.remaining, moving);
    }

    /// Runs the filters of a band in the middle.
    #[inline]
    fn run_middle<const START: usize>(&mut self, middle: MiddleType, filters: &mut [Memory; 2]) {
        if !middle.is_steep() {
            self.run::<Neither, START, 3>((), &mut filters[0]);
        } else if let Some((line, moving)) = self.line::<START, 5>() {
            let [left, right] = &mut self.channels;
            PairRun { filters }.process([left, right], &line, self.remaining, moving);
        }
    }

    /// Runs the second filter of the lowest and of the highest band, if they are steep. Most
    /// equalizers have none, so this has a function of its own.
    #[inline(never)]
    fn run_second_edges(&mut self, [low, high]: [EdgeType; 2], memories: [&mut Memory; 2]) {
        let [low_memory, high_memory] = memories;
        if low.is_steep() {
            self.run::<Below, LOW, 2>(Edge::below(low, 1), low_memory);
        }
        if high.is_steep() {
            self.run::<Above, HIGH, 2>(Edge::above(high, 1), high_memory);
        }
    }

    /// Returns the way of a band, and the number of frames in which it moves.
    #[inline]
    fn line<const START: usize, const COUNT: usize>(&self) -> Option<(BandLine<'a>, usize)> {
        let (target, step) = self.lines;
        let (target, step) = (target[START..].first_chunk()?, step[START..].first_chunk()?);
        let line = BandLine { target, step };
        let moves = self.moving > 0 && line.step.iter().take(COUNT).any(|step| *step != 0.0);
        Some((line, if moves { self.moving } else { 0 }))
    }
}

/// The numbers of a band on their way. Those behind the two of a shelf belong to other bands.
struct BandLine<'a> {
    target: &'a Numbers,
    step: &'a Numbers,
}

impl BandLine<'_> {
    /// Returns the numbers at this many frames before the end.
    #[inline]
    fn before_end(&self, frames: u16) -> Numbers {
        let frames = f32::from(frames);
        let mut numbers = *self.target;
        for (number, step) in numbers.iter_mut().zip(self.step) {
            *number -= step * frames;
        }
        numbers
    }
}

/// What the output of a filter adds beside its band-pass.
trait Side {
    /// What makes a filter from the numbers of its band.
    type Law: Copy;

    /// Returns the filter for the numbers of its band.
    fn section(law: Self::Law, numbers: &Numbers) -> Section;

    /// Returns `sample` with this part, from the state of the low-pass and from the input
    /// less this state.
    fn raise(sample: f32, share: f32, low: f32, rise: f32) -> f32;
}

/// It adds the low-pass.
struct Below;

/// It adds nothing.
struct Neither;

/// It adds the high-pass.
struct Above;

impl Side for Below {
    type Law = Edge;

    #[inline]
    fn section(law: Self::Law, numbers: &Numbers) -> Section {
        law.low_section(numbers)
    }

    #[inline]
    fn raise(sample: f32, share: f32, low: f32, _: f32) -> f32 {
        sample + share * low
    }
}

impl Side for Neither {
    type Law = ();

    #[inline]
    fn section((): (), numbers: &Numbers) -> Section {
        bell_section(numbers)
    }

    #[inline]
    fn raise(sample: f32, _: f32, _: f32, _: f32) -> f32 {
        sample
    }
}

impl Side for Above {
    type Law = Edge;

    #[inline]
    fn section(law: Self::Law, numbers: &Numbers) -> Section {
        law.high_section(numbers)
    }

    #[inline]
    fn raise(sample: f32, share: f32, _: f32, rise: f32) -> f32 {
        sample + share * rise
    }
}

/// A filter of a band.
///
/// It is a state-variable filter with the trapezoidal rule, which adds a share of its
/// band-pass, and for most types also of its low-pass or high-pass, to its input. The sum of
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
    #[inline]
    fn new(section: &Section) -> Self {
        let Section {
            angle,
            damping,
            shares,
        } = *section;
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

    /// Makes the states belong to the angle of this filter.
    #[inline]
    #[expect(
        clippy::float_cmp,
        reason = "an angle that stays the same leaves every bit of the states"
    )]
    fn turn(&self, memory: &mut Memory) {
        if self.inverse != memory.inverse {
            let ratio = self.angle * memory.inverse;
            for state in &mut memory.states {
                state.band *= ratio;
            }
            memory.inverse = self.inverse;
        }
    }

    /// Moves the state on by a frame, from the input less the state of the low-pass. Returns
    /// twice the band-pass, which has the angle as a factor.
    #[inline]
    fn band_pass(&self, state: &mut State, rise: f32) -> f32 {
        let band = self.kept * state.band + self.taken * rise;
        state.band = band - state.band;
        state.low += band;
        band
    }

    #[inline]
    fn advance<S: Side>(&self, state: &mut State, sample: &mut f32, shares: Shares) {
        let low = state.low;
        let rise = *sample - low;
        let band = self.band_pass(state, rise);
        *sample = S::raise(*sample, shares.side, low, rise) + shares.band * band;
    }
}

/// The frames in which a band moves, in groups that share the coefficients of the states.
///
/// The groups count from the end, so a frame has the same coefficients however the frames are
/// split.
struct Groups<'a> {
    channels: [&'a mut [f32]; 2],
    /// The number of frames from the next one to the end of the way.
    remaining: u16,
}

struct Group<'a> {
    channels: [&'a mut [f32]; 2],
    /// The number of frames from the end of the group to the end of the way.
    end: u16,
    /// The number of frames of the group that lie before these samples.
    passed: u16,
}

impl<'a> Groups<'a> {
    /// Returns the number of frames from the start of the next group to the end of the way.
    #[inline]
    const fn before(&self) -> u16 {
        self.remaining.next_multiple_of(GROUP)
    }

    #[inline]
    fn next(&mut self) -> Option<Group<'a>> {
        let channels = mem::take(&mut self.channels);
        let frames = channels[0].len();
        if frames == 0 {
            return None;
        }
        let end = self.remaining.saturating_sub(1) / GROUP * GROUP;
        let left = self.remaining - end;
        let [(first, first_rest), (second, second_rest)] =
            split_both(channels, usize::from(left).min(frames));
        (self.channels, self.remaining) = ([first_rest, second_rest], end);
        Some(Group {
            channels: [first, second],
            end,
            passed: GROUP - left,
        })
    }
}

/// Returns how far a share moves in each frame of a group on its way from `last` to `new`.
#[inline]
fn frame_step(last: f32, new: f32) -> f32 {
    (1.0 / GROUP_LENGTH) * (new - last)
}

/// A run of a filter of a band.
struct BandRun<'a> {
    memory: &'a mut Memory,
}

impl BandRun<'_> {
    /// Filters the first `moving` frames while the band moves, and the others while it rests.
    /// `remaining` is the number of frames from the start to the end of the way. Both channels
    /// have the same length.
    #[inline]
    fn process<S: Side>(
        mut self,
        law: S::Law,
        channels: [&mut [f32]; 2],
        line: &BandLine<'_>,
        remaining: u16,
        moving: usize,
    ) {
        let [(left, left_rest), (right, right_rest)] = split_both(channels, moving);
        if !left.is_empty() {
            self.follow::<S>(law, [left, right], line, remaining);
        }
        if !left_rest.is_empty() {
            self.rest::<S>(law, [left_rest, right_rest], line.target);
        }
    }

    /// Filters both channels together, so that the shares move once for each frame. They move
    /// with every frame, because stairs would add a tone to the change of a gain.
    #[inline(never)]
    fn follow<S: Side>(
        &mut self,
        law: S::Law,
        channels: [&mut [f32]; 2],
        line: &BandLine<'_>,
        remaining: u16,
    ) {
        let mut groups = Groups {
            channels,
            remaining,
        };
        let mut last = S::section(law, &line.before_end(groups.before())).shares;
        while let Some(group) = groups.next() {
            let section = S::section(law, &line.before_end(group.end));
            let shares = section.shares;
            let filter = Filter::new(&section);
            filter.turn(self.memory);
            let step = Shares {
                band: frame_step(last.band, shares.band) * filter.inverse,
                side: frame_step(last.side, shares.side),
            };
            last = shares;
            let mut shares = filter.shares.at_start(step);
            for _ in 0..group.passed {
                shares = shares.after(step);
            }
            let [left, right] = group.channels;
            let [mut left_state, mut right_state] = self.memory.states;
            unrolled::each_frame(left, right, |left, right| {
                filter.advance::<S>(&mut left_state, left, shares);
                filter.advance::<S>(&mut right_state, right, shares);
                shares = shares.after(step);
            });
            self.memory.states = [left_state.or_silent(), right_state.or_silent()];
        }
    }

    /// Filters one channel after the other, which leaves enough registers for all values.
    #[inline(never)]
    fn rest<S: Side>(&mut self, law: S::Law, channels: [&mut [f32]; 2], numbers: &Numbers) {
        let filter = Filter::new(&S::section(law, numbers));
        filter.turn(self.memory);
        for (state, samples) in self.memory.states.iter_mut().zip(channels) {
            let mut local = *state;
            unrolled::each(samples, |sample| {
                filter.advance::<S>(&mut local, sample, filter.shares);
            });
            *state = local.or_silent();
        }
    }
}

/// Splits off the first `count` samples of both channels.
#[inline]
fn split_both(channels: [&mut [f32]; 2], count: usize) -> [(&mut [f32], &mut [f32]); 2] {
    channels.map(|samples| split(samples, count))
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

fn shape(low: Shelf, first: Bell, second: Bell, high: Shelf) -> Shape {
    let mut shape = [0.0; NUMBERS];
    put(&mut shape, LOW, below(low));
    put(&mut shape, FIRST, around(first));
    put(&mut shape, SECOND, around(second));
    put(&mut shape, HIGH, above(high));
    shape
}

/// Returns the numbers of the lowest band.
fn below(shelf: Shelf) -> [f32; 2] {
    let angle = warped(shelf.frequency);
    if shelf.edge == EdgeType::Shelf {
        let root = fourth_root(shelf.gain);
        [angle / root, root * root]
    } else {
        [angle, 0.0]
    }
}

/// Returns the numbers of the highest band.
fn above(shelf: Shelf) -> [f32; 2] {
    let angle = warped(shelf.frequency);
    if shelf.edge == EdgeType::Shelf {
        let root = fourth_root(shelf.gain);
        [angle * root, root * root]
    } else {
        [angle, 0.0]
    }
}

/// Returns the numbers of a band in the middle.
fn around(bell: Bell) -> Numbers {
    let angle = warped(bell.frequency);
    let [boost, cut] = widths(bell);
    match bell.middle {
        MiddleType::Bell6 | MiddleType::Notch6 => [angle, boost, cut, 0.0, 0.0],
        MiddleType::Bell12 | MiddleType::Notch12 => split_band(angle, boost, cut),
    }
}

/// Returns the frequency that the bilinear transform moves to `frequency`.
fn warped(frequency: BandFrequency) -> f32 {
    tan(PI / SAMPLE_RATE * frequency.hertz())
}

/// Returns the fourth root of `gain` as a factor.
fn fourth_root(gain: Gain) -> f32 {
    decibels_to_gain(0.25 * gain.decibels())
}

/// Returns the bandwidths of the numerator and of the denominator of a band in the middle. They
/// are those of a low-pass with one or two poles that is moved to the frequency of the band.
fn widths(bell: Bell) -> [f32; 2] {
    let quality = bell.quality.value();
    let share = match bell.middle {
        MiddleType::Notch6 | MiddleType::Notch12 => return [0.0, 1.0 / quality],
        MiddleType::Bell6 => {
            let root = fourth_root(bell.gain);
            root * root
        }
        MiddleType::Bell12 => fourth_root(bell.gain),
    };
    let cut = 1.0 / (quality * share);
    [cut * share * share, cut]
}
