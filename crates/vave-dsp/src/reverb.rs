//! A reverb, which imitates the echoes of a room, and its parameter.

use core::{array, cell::Cell};

use crate::{
    SAMPLE_RATE, exp2,
    half_rate::{Doubler, Halver, pack, pairs, settled, unpack},
    parameter::parameter,
    ramp::Ramps,
    sine,
    unrolled::{each_with, each_with_both},
};

parameter! {
    /// The time in which the sound of a reverb falls by 60 dB at 1,000 Hz, from
    /// 0.2 to 20 s.
    Decay as seconds from 0.2 to 20.0
}

/// A piece of the line that delays a signal by `length` samples.
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    length: usize,
}

/// The peak movement of the first diffuser in each half of the tank, in samples.
const EXCURSION: usize = 6;

/// The lengths for a sample rate of 29,761 Hz: the four input diffusers, and then
/// the first diffuser, the first delay, the second diffuser, and the second delay
/// of each half of the tank.
const PLATE: [usize; 12] = [
    142, 107, 379, 277, 672, 4453, 1800, 3720, 908, 4217, 2656, 3163,
];

/// Converts a length to half the sample rate of the crate and shortens it by 2%,
/// so that all lengths fit into the line.
const fn shortened(length: usize) -> usize {
    (length * 726_375 + 500_000) / 1_000_000
}

const SPANS: [Span; PLATE.len()] = {
    let mut spans = [Span {
        start: 0,
        length: 0,
    }; PLATE.len()];
    let (mut place, mut start) = (0, 0);
    while place < PLATE.len() {
        let length = shortened(PLATE[place]);
        spans[place] = Span { start, length };
        start += length + 1;
        if place == 4 || place == 8 {
            start += EXCURSION + 1;
        }
        place += 1;
    }
    assert!(start <= Reverb::LINE_SAMPLES, "the line is too short");
    spans
};

const INPUT: [Span; 4] = [SPANS[0], SPANS[1], SPANS[2], SPANS[3]];
const LEFT: [Span; 4] = [SPANS[4], SPANS[5], SPANS[6], SPANS[7]];
const RIGHT: [Span; 4] = [SPANS[8], SPANS[9], SPANS[10], SPANS[11]];

const FIRST: usize = 1;
const DIFFUSER: usize = 2;
const SECOND: usize = 3;

/// The outputs, each a sum of seven places in the tank: a piece of the line, the
/// place in it, and the sign.
const TAPS: [[(Span, usize, f32); 7]; 2] = [
    [
        tap(RIGHT[FIRST], 266, 1.0),
        tap(RIGHT[FIRST], 2974, 1.0),
        tap(RIGHT[DIFFUSER], 1913, -1.0),
        tap(RIGHT[SECOND], 1996, 1.0),
        tap(LEFT[FIRST], 1990, -1.0),
        tap(LEFT[DIFFUSER], 187, -1.0),
        tap(LEFT[SECOND], 1066, -1.0),
    ],
    [
        tap(LEFT[FIRST], 353, 1.0),
        tap(LEFT[FIRST], 3627, 1.0),
        tap(LEFT[DIFFUSER], 1228, -1.0),
        tap(LEFT[SECOND], 2673, 1.0),
        tap(RIGHT[FIRST], 2111, -1.0),
        tap(RIGHT[DIFFUSER], 335, -1.0),
        tap(RIGHT[SECOND], 121, -1.0),
    ],
];

/// Makes an entry of [`TAPS`] from a `place` at 29,761 Hz.
const fn tap(span: Span, place: usize, sign: f32) -> (Span, usize, f32) {
    (span, shortened(place), sign)
}

/// The number of samples of the line that one pass computes, piece by piece.
///
/// No pass reads what it writes, because every piece and every place of [`TAPS`]
/// lies further back.
const PASS: usize = 64;

const _: () = {
    let mut place = 0;
    while place < SPANS.len() {
        assert!(
            SPANS[place].length > PASS + EXCURSION,
            "a piece is too short"
        );
        place += 1;
    }
    let mut channel = 0;
    while channel < 2 {
        let mut place = 0;
        while place < 7 {
            let (span, delay, _) = TAPS[channel][place];
            assert!(
                delay >= PASS && delay + PASS <= span.length,
                "a tap is too near to an end"
            );
            place += 1;
        }
        channel += 1;
    }
};

const INPUT_DIFFUSION: [f32; 2] = [0.75, 0.625];
const MOVING_DIFFUSION: f32 = -0.7;
const TANK_DIFFUSION: f32 = 0.5;

/// The share of the last value in the low-pass filter of each half of the tank,
/// which makes high frequencies decay faster.
const DAMPING: f32 = 0.2;

/// The octaves by which the filters and the moving diffusers lower a sound of
/// 1,000 Hz in each sample.
const OWN_LOSS: f32 = 0.000_004_9;

const TAP_GAIN: f32 = 0.6;

/// The change of the phase of the moving diffusers in each sample, for 1 Hz.
const MOVEMENT: u32 = 194_705;

const QUARTER_TURN: u32 = 1 << 30;

/// The number of samples between two places of the moving diffusers that come from
/// [`sine`]. The places between them lie on a straight line, which is at most 0.0001
/// samples away from the sine.
const STRIDE: u32 = 32;

/// The gains that make every path through the reverb lose the same level in the
/// same time.
///
/// Both halves of the tank share the gains of their pieces, which belong to the
/// mean of the two lengths, and so do the input diffusers of each pair.
///
/// The first six belong to the two pairs of input diffusers, and to the first
/// diffuser, the first delay, the second diffuser, and the second delay of the tank.
/// The others belong to the [`TAPS`] of the left and then the right output.
type Gains = [f32; 20];

/// A stereo reverb, which gives only the echoes.
///
/// Diffusers spread the mean of both channels over time and feed it into a loop
/// of delays, from which each channel takes echoes at places of its own. High
/// frequencies decay faster than low ones. The echoes run at half the sample rate
/// in 16-bit memory that the caller lends, so they hold nothing above about
/// 11,000 Hz. Without an input, they fall to exactly 0. A new decay time takes
/// effect over 12 ms.
///
/// A long decay adds up many echoes, so a loud input can make an output far above
/// the full scale. The caller lowers what it sends to the reverb or the output.
/// The tank clips at four times the full scale.
///
/// # Examples
///
/// ```
/// use vave_dsp::reverb::{Decay, Reverb};
///
/// let mut reverb = Reverb::new(Decay::new(1.5)?);
/// let mut line = vec![0; Reverb::LINE_SAMPLES];
/// let (mut left, mut right) = ([0.0; 4410], [0.0; 4410]);
/// (left[0], right[0]) = (1.0, 1.0);
/// reverb.process(&mut left, &mut right, &mut line);
/// assert!(left[1000..].iter().any(|sample| *sample != 0.0));
/// assert_ne!(left, right);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Reverb {
    halver: Halver,
    doublers: [Doubler; 2],
    is_second: bool,
    decay: Decay,
    gains: Ramps<20, 256>,
    /// The frames by which the gains moved in the last pass.
    moved: u16,
    tank: Tank,
}

#[derive(Clone, Copy, Debug)]
struct Tank {
    damped: [f32; 2],
    position: usize,
}

impl Reverb {
    /// The number of 16-bit samples that a reverb needs as its line, which are
    /// 32 KiB.
    pub const LINE_SAMPLES: usize = 16_384;

    /// The number of frames in each block of [`render_next`](Self::render_next).
    pub const BLOCK_FRAMES: usize = 2 * PASS;

    /// Creates a reverb that has heard nothing yet.
    #[must_use]
    pub fn new(decay: Decay) -> Self {
        Self {
            halver: Halver::new(),
            doublers: [Doubler::new(); 2],
            is_second: false,
            decay,
            gains: Ramps::new(gains(decay)),
            moved: 0,
            tank: Tank {
                damped: [0.0; 2],
                position: 0,
            },
        }
    }

    /// Changes the decay time, also that of the sound in the line.
    ///
    /// The function is safe to call in the audio path. A new decay time costs one
    /// division and 20 calls of [`exp2`]. The time that is already set costs one
    /// comparison.
    pub fn set(&mut self, decay: Decay) {
        if decay != self.decay {
            self.decay = decay;
            self.gains.set_target(gains(decay));
        }
    }

    /// Replaces the input in `left` and `right` with its echoes.
    ///
    /// The caller fills `line` with zeros before the first call and then lends the
    /// same memory each time. The reverb uses the first
    /// [`LINE_SAMPLES`](Self::LINE_SAMPLES) samples, and a shorter line gives
    /// silence. The slices have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], line: &mut [i16]) {
        each_with(left, right, |left, right| *left += right);
        self.run(left, right, line);
    }

    /// Writes the echoes of the next block over `left` and `right`, before anything is sent to
    /// the reverb in that block.
    ///
    /// `last` holds what was sent in the block before, or nothing at the first call. All
    /// echoes lie further back than a block, so blocks in a row have the same bits as with
    /// [`set`](Self::set) and [`process`](Self::process). A reverb that renders this way does
    /// so in every block, and `line` is the same memory each time.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::reverb::{Decay, Reverb};
    ///
    /// let decay = Decay::new(1.5)?;
    /// let mut reverb = Reverb::new(decay);
    /// let mut line = [0; Reverb::LINE_SAMPLES];
    /// let [mut left, mut right] = [[0.0; Reverb::BLOCK_FRAMES]; 2];
    /// reverb.render_next(None, decay, &mut left, &mut right, &mut line);
    /// assert_eq!(left, [0.0; Reverb::BLOCK_FRAMES]);
    ///
    /// let sent = [1.0; Reverb::BLOCK_FRAMES];
    /// for _ in 0..8 {
    ///     reverb.render_next(Some([&sent, &sent]), decay, &mut left, &mut right, &mut line);
    /// }
    /// assert_ne!(left, [0.0; Reverb::BLOCK_FRAMES]);
    /// # Ok::<(), vave_dsp::RangeError>(())
    /// ```
    #[inline(never)]
    pub fn render_next(
        &mut self,
        last: Option<[&[f32; Self::BLOCK_FRAMES]; 2]>,
        decay: Decay,
        left: &mut [f32; Self::BLOCK_FRAMES],
        right: &mut [f32; Self::BLOCK_FRAMES],
        line: &mut [i16; Self::LINE_SAMPLES],
    ) {
        let cells = Cell::from_mut(line).as_array_of_cells();
        let mut samples = [[0.0; PASS]; 2];
        if let Some([first, second]) = last {
            each_with_both(left, [first, second], |sum, first, second| {
                *sum = first + second;
            });
            let [input, other] = &mut samples;
            self.halver.process(self.is_second, 0.25, left, input);
            self.feed(input, other, cells);
        }
        self.set(decay);
        let [first, second] = &mut samples;
        self.echo([&mut *first, second], cells);
        self.double([&*first, second], [left, right]);
    }

    /// Replaces the sum of both channels in `left` with the echoes, and writes those of the
    /// right channel over `right`.
    #[inline(never)]
    fn run(&mut self, left: &mut [f32], right: &mut [f32], line: &mut [i16]) {
        let Some(line) = line.first_chunk_mut() else {
            left.fill(0.0);
            right.fill(0.0);
            return;
        };
        let cells = Cell::from_mut(line).as_array_of_cells();
        for (left, right) in left.chunks_mut(2 * PASS).zip(right.chunks_mut(2 * PASS)) {
            let count = pairs(self.is_second, left.len());
            let mut input = [0.0; PASS];
            let mut samples = [[0.0; PASS]; 2];
            self.halver.process(self.is_second, 0.25, left, &mut input);
            let [first, second] = &mut samples;
            let (Some(input), Some(first), Some(second)) = (
                input.get_mut(..count),
                first.get_mut(..count),
                second.get_mut(..count),
            ) else {
                return;
            };
            self.echo([&mut *first, second], cells);
            let odd = left.len() % 2 == 1;
            self.double([&*first, second], [left, right]);
            self.feed(input, first, cells);
            self.is_second ^= odd;
        }
    }

    /// Brings the echoes of both channels to the full sample rate.
    #[inline]
    fn double(&mut self, samples: [&[f32]; 2], outputs: [&mut [f32]; 2]) {
        for ((doubler, samples), output) in self.doublers.iter_mut().zip(samples).zip(outputs) {
            doubler.process(self.is_second, samples, output);
        }
    }

    /// Writes the echoes of the next pass over both channels, and moves the gains on.
    #[inline]
    fn echo(&mut self, channels: [&mut [f32]; 2], line: &[Cell<i16>; Reverb::LINE_SAMPLES]) {
        let [left, _] = &channels;
        let count = left.len();
        let (start, before) = (self.gains.values(), self.gains.remaining());
        self.gains.skip(count);
        self.moved = before - self.gains.remaining();
        match Way::new(start, self.gains.values(), count) {
            Way::Rest(gains) => self.tank.echo(channels, &gains, line),
            Way::Glide(gains) => self.tank.echo(channels, &gains, line),
        }
    }

    /// Feeds `input` to the tank as the pass whose echoes came last. Uses `input` and `other`
    /// for its own values.
    #[inline]
    fn feed(
        &mut self,
        input: &mut [f32],
        other: &mut [f32],
        line: &[Cell<i16>; Reverb::LINE_SAMPLES],
    ) {
        let start = self.gains.values_before(self.moved);
        match Way::new(start, self.gains.values(), input.len()) {
            Way::Rest(gains) => self.tank.feed(input, other, &gains, line),
            Way::Glide(gains) => self.tank.feed(input, other, &gains, line),
        }
    }
}

/// The gains in one pass.
enum Way {
    Rest([Rest; 20]),
    Glide([Glide; 20]),
}

impl Way {
    #[inline]
    fn new(start: Gains, end: Gains, count: usize) -> Self {
        if start.map(f32::to_bits) == end.map(f32::to_bits) {
            return Self::Rest(end.map(Rest));
        }
        let part = 1.0 / as_f32(count.max(1));
        Self::Glide(array::from_fn(|place| Glide {
            value: start[place],
            step: (end[place] - start[place]) * part,
        }))
    }
}

/// A gain with a value for each sample of a pass.
trait Gain: Copy {
    fn next(&mut self) -> f32;
}

/// A gain that does not move.
#[derive(Clone, Copy)]
struct Rest(f32);

impl Gain for Rest {
    #[inline]
    fn next(&mut self) -> f32 {
        self.0
    }
}

/// A gain that moves by the same step in each sample.
#[derive(Clone, Copy)]
struct Glide {
    value: f32,
    step: f32,
}

impl Gain for Glide {
    #[inline]
    fn next(&mut self) -> f32 {
        self.value += self.step;
        self.value
    }
}

impl Tank {
    /// Feeds `input` to the tank, which is the mean of both channels. Uses it and
    /// `other` for the values between the steps.
    ///
    /// Each step runs over all samples before the next one starts, so its loop is
    /// short and keeps its numbers in registers.
    fn feed<G: Gain>(
        &mut self,
        input: &mut [f32],
        other: &mut [f32],
        gains: &[G; 20],
        line: &[Cell<i16>; Reverb::LINE_SAMPLES],
    ) {
        let [
            first_input,
            second_input,
            moving,
            first,
            diffuser,
            second,
            ..,
        ] = *gains;
        let halves = [moving, first, diffuser];
        let line = self.line(line);
        line.read(RIGHT[SECOND], RIGHT[SECOND].length, other, Taken(second));
        for (place, span) in INPUT.into_iter().enumerate() {
            let pair = place / 2;
            line.pass(
                span,
                input,
                Lattice {
                    gain: [first_input, second_input][pair],
                    coefficient: INPUT_DIFFUSION[pair],
                },
            );
        }
        each_with(other, input, |crossed, sample| *crossed += sample);
        self.cross(0, halves, &line, other);
        line.read(LEFT[SECOND], LEFT[SECOND].length, input, Added(second));
        self.cross(1, halves, &line, input);
        self.position = self.position.wrapping_sub(input.len());
    }

    /// Writes the echoes of the next pass over the left and the right channel. They come from
    /// earlier passes, so it does not matter whether this pass is fed before or after.
    fn echo<G: Gain>(
        &self,
        channels: [&mut [f32]; 2],
        gains: &[G; 20],
        line: &[Cell<i16>; Reverb::LINE_SAMPLES],
    ) {
        let [_, _, _, _, _, _, taps @ ..] = gains;
        let line = self.line(line);
        let (gains, _) = taps.as_chunks();
        for ((echoes, places), gains) in channels.into_iter().zip(&TAPS).zip(gains) {
            line.tap(places, gains, echoes);
        }
    }

    /// Returns the line at the next pass that is fed.
    const fn line<'a>(&self, samples: &'a [Cell<i16>; Reverb::LINE_SAMPLES]) -> Line<'a> {
        Line {
            samples,
            position: self.position.wrapping_sub(1),
        }
    }

    /// Sends `samples` through the left or the right half of the tank.
    fn cross<G: Gain>(
        &mut self,
        half: usize,
        [moving_gain, first_gain, diffuser_gain]: [G; 3],
        line: &Line<'_>,
        samples: &mut [f32],
    ) {
        let ([moving, first, diffuser, second], phase) = [(LEFT, 0), (RIGHT, QUARTER_TURN)][half];
        let place = Movement::new(moving.length, phase, 0_usize.wrapping_sub(self.position));
        line.move_through(moving, place, moving_gain, samples);
        let damper = line.pass(
            first,
            samples,
            Damper {
                gain: first_gain,
                damped: self.damped[half],
            },
        );
        self.damped[half] = damper.damped;
        line.pass(
            diffuser,
            samples,
            Lattice {
                gain: diffuser_gain,
                coefficient: TANK_DIFFUSION,
            },
        );
        line.write(second, samples);
    }
}

/// The delay up to the moving end of a diffuser, sample by sample.
struct Movement {
    length: usize,
    /// The phase of the next place that comes from [`sine`].
    phase: u32,
    /// The delay with [`DIGITS`](Self::DIGITS) bits after the point.
    delay: u32,
    step: u32,
    /// The number of samples up to the next place that comes from [`sine`].
    left: u32,
}

impl Movement {
    const DIGITS: u32 = 21;

    /// Creates the movement of a diffuser of `length` samples after a number of
    /// `samples`, which was at `phase` at the start.
    ///
    /// The places that come from [`sine`] depend only on the number of samples, so
    /// they do not depend on the passes.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a phase wraps around, as the number of samples does"
    )]
    fn new(length: usize, phase: u32, samples: usize) -> Self {
        let age = samples as u32 % STRIDE;
        let turned = (samples as u32 - age + 1).wrapping_mul(MOVEMENT);
        let mut movement = Self {
            length,
            phase: phase.wrapping_add(turned),
            delay: 0,
            step: 0,
            left: 0,
        };
        movement.turn();
        movement.delay = movement.delay.wrapping_add(movement.step.wrapping_mul(age));
        movement.left -= age;
        movement
    }

    /// Takes the next two places from [`sine`].
    fn turn(&mut self) {
        self.delay = self.place();
        self.phase = self.phase.wrapping_add(MOVEMENT * STRIDE);
        let distance = self.place().wrapping_sub(self.delay);
        self.step = (distance.cast_signed() / STRIDE.cast_signed()).cast_unsigned();
        self.left = STRIDE;
    }

    /// Returns the delay for the current phase, as a multiple of [`STRIDE`].
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "each diffuser is far longer than its movement and shorter than 1024 samples"
    )]
    fn place(&self) -> u32 {
        const ONE: f32 = as_f32(1 << (Movement::DIGITS - STRIDE.trailing_zeros()));
        let delay = as_f32(self.length) + as_f32(EXCURSION) * sine(self.phase);
        (delay * ONE) as u32 * STRIDE
    }

    /// Returns the delay of the next sample in whole samples, and the rest of it.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the bits after the point fit into an f32 without loss"
    )]
    #[inline]
    fn next(&mut self) -> (usize, f32) {
        const ONE: u32 = 1 << Movement::DIGITS;
        if self.left == 0 {
            self.turn();
        }
        let delay = self.delay;
        self.delay = delay.wrapping_add(self.step);
        self.left -= 1;
        (
            (delay >> Self::DIGITS) as usize,
            (delay % ONE) as f32 * (1.0 / ONE as f32),
        )
    }
}

/// What a piece of the line does to a signal.
trait Step {
    /// Takes the next sample and the one at the end of the piece. Returns the sample
    /// for the next step and the one to write into the piece.
    fn advance(&mut self, sample: f32, delayed: f32) -> (f32, f32);
}

/// An all-pass lattice.
struct Lattice<G> {
    gain: G,
    coefficient: f32,
}

impl<G: Gain> Step for Lattice<G> {
    #[inline]
    fn advance(&mut self, sample: f32, delayed: f32) -> (f32, f32) {
        let delayed = self.gain.next() * delayed;
        let sum = sample - self.coefficient * delayed;
        (delayed + self.coefficient * sum, sum)
    }
}

/// A delay with a low-pass filter behind it.
struct Damper<G> {
    gain: G,
    damped: f32,
}

impl<G: Gain> Step for Damper<G> {
    #[inline]
    fn advance(&mut self, sample: f32, delayed: f32) -> (f32, f32) {
        let delayed = self.gain.next() * delayed;
        let damped = delayed + DAMPING * (self.damped - delayed);
        self.damped = settled(damped);
        (damped, sample)
    }
}

fn gains(decay: Decay) -> Gains {
    const OCTAVES_OF_60_DB: f32 = 9.965_784;
    let loss = OCTAVES_OF_60_DB / (decay.seconds() * 0.5 * SAMPLE_RATE) - OWN_LOSS;
    let after = |length: usize| exp2(-loss * as_f32(length));
    let mean = |one: Span, other: Span| after(usize::midpoint(one.length, other.length));
    let mut gains = [0.0; 20];
    let [
        first_input,
        second_input,
        moving,
        first,
        diffuser,
        second,
        taps @ ..,
    ] = &mut gains;
    *first_input = mean(INPUT[0], INPUT[1]);
    *second_input = mean(INPUT[2], INPUT[3]);
    [*moving, *first, *diffuser, *second] = [0, 1, 2, 3].map(|i| mean(LEFT[i], RIGHT[i]));
    for (gain, (_, place, sign)) in taps.iter_mut().zip(TAPS.iter().flatten()) {
        *gain = sign * TAP_GAIN * after(*place);
    }
    gains
}

/// What becomes of a sample when another one is read from the line.
trait Blend {
    fn blend(&mut self, sample: f32, delayed: f32) -> f32;
}

/// Replaces the sample with the other one times a gain.
struct Taken<G>(G);

impl<G: Gain> Blend for Taken<G> {
    #[inline]
    fn blend(&mut self, _: f32, delayed: f32) -> f32 {
        self.0.next() * delayed
    }
}

/// Adds the other sample times a gain.
struct Added<G>(G);

impl<G: Gain> Blend for Added<G> {
    #[inline]
    fn blend(&mut self, sample: f32, delayed: f32) -> f32 {
        sample + self.0.next() * delayed
    }
}

/// The line during one pass. All pieces move through the memory together, so a
/// sample stays where it was written while the start of its piece moves on.
struct Line<'a> {
    samples: &'a [Cell<i16>; Reverb::LINE_SAMPLES],
    /// The place of the first sample of the pass in a piece that starts at 0. The
    /// samples after it lie before it.
    position: usize,
}

/// A place in the line that moves back by one with each sample.
struct Cursor<'a> {
    samples: &'a [Cell<i16>; Reverb::LINE_SAMPLES],
    place: usize,
}

impl<'a> Cursor<'a> {
    /// Returns how many samples follow before the end of the memory.
    const fn left(&self) -> usize {
        self.place + 1
    }

    /// Returns the next `count` samples, the last one first.
    fn take(&mut self, count: usize) -> &'a [Cell<i16>] {
        let end = self.left();
        let start = end.saturating_sub(count);
        self.place = start.wrapping_sub(1) % Reverb::LINE_SAMPLES;
        self.samples.get(start..end).unwrap_or_default()
    }
}

impl<'a> Line<'a> {
    /// Returns the place that was written to `span` `delay` samples before the
    /// first sample of the pass.
    fn cursor(&self, span: Span, delay: usize) -> Cursor<'a> {
        Cursor {
            samples: self.samples,
            place: self.position.wrapping_add(span.start + delay) % Reverb::LINE_SAMPLES,
        }
    }

    /// Returns what was written to `span` `delay` samples before the sample that
    /// comes `age` samples after the first one of the pass.
    fn sample(&self, span: Span, delay: usize, age: usize) -> &Cell<i16> {
        let place = self.position.wrapping_add(span.start + delay);
        &self.samples[place.wrapping_sub(age) % Reverb::LINE_SAMPLES]
    }

    /// Passes `samples` through an all-pass lattice on `span`, whose end moves.
    fn move_through<G: Gain>(
        &self,
        span: Span,
        mut movement: Movement,
        mut gain: G,
        samples: &mut [f32],
    ) {
        let mut last = usize::MAX;
        let mut newer = 0.0;
        for (age, sample) in samples.iter_mut().enumerate() {
            let (delay, part) = movement.next();
            let older = if delay == last {
                newer
            } else {
                unpack(self.sample(span, delay + 1, age).get())
            };
            newer = unpack(self.sample(span, delay, age).get());
            last = delay;
            let delayed = gain.next() * (newer + part * (older - newer));
            let sum = *sample - MOVING_DIFFUSION * delayed;
            self.sample(span, 0, age).set(pack(sum));
            *sample = delayed + MOVING_DIFFUSION * sum;
        }
    }

    /// Blends each of `samples` with the one that was written to `span` `delay`
    /// samples before.
    #[inline]
    fn read(&self, span: Span, delay: usize, mut samples: &mut [f32], mut blend: impl Blend) {
        let mut cursor = self.cursor(span, delay);
        while let Some((run, rest)) = split_off(samples, cursor.left()) {
            samples = rest;
            let (first, packed) = cursor.take(run.len()).as_rchunks::<4>();
            let (groups, last) = run.as_chunks_mut::<4>();
            for (group, packed) in groups.iter_mut().zip(packed.iter().rev()) {
                group[0] = blend.blend(group[0], unpack(packed[3].get()));
                group[1] = blend.blend(group[1], unpack(packed[2].get()));
                group[2] = blend.blend(group[2], unpack(packed[1].get()));
                group[3] = blend.blend(group[3], unpack(packed[0].get()));
            }
            for (sample, packed) in last.iter_mut().zip(first.iter().rev()) {
                *sample = blend.blend(*sample, unpack(packed.get()));
            }
        }
    }

    /// Writes `samples` to `span`.
    fn write(&self, span: Span, mut samples: &mut [f32]) {
        let mut cursor = self.cursor(span, 0);
        while let Some((run, rest)) = split_off(samples, cursor.left()) {
            samples = rest;
            let (first, packed) = cursor.take(run.len()).as_rchunks::<4>();
            let (groups, last) = run.as_chunks::<4>();
            for (group, packed) in groups.iter().zip(packed.iter().rev()) {
                packed[3].set(pack(group[0]));
                packed[2].set(pack(group[1]));
                packed[1].set(pack(group[2]));
                packed[0].set(pack(group[3]));
            }
            for (sample, packed) in last.iter().zip(first.iter().rev()) {
                packed.set(pack(*sample));
            }
        }
    }

    /// Runs `step` for each of `samples` on `span` and returns it.
    #[inline]
    fn pass<S: Step>(&self, span: Span, mut samples: &mut [f32], mut step: S) -> S {
        let mut reads = self.cursor(span, span.length);
        let mut writes = self.cursor(span, 0);
        while let Some((run, rest)) = split_off(samples, reads.left().min(writes.left())) {
            samples = rest;
            let (first_reads, reads) = reads.take(run.len()).as_rchunks::<4>();
            let (first_writes, writes) = writes.take(run.len()).as_rchunks::<4>();
            let (groups, last) = run.as_chunks_mut::<4>();
            for ((group, reads), writes) in groups
                .iter_mut()
                .zip(reads.iter().rev())
                .zip(writes.iter().rev())
            {
                advance(&mut step, &mut group[0], &reads[3], &writes[3]);
                advance(&mut step, &mut group[1], &reads[2], &writes[2]);
                advance(&mut step, &mut group[2], &reads[1], &writes[1]);
                advance(&mut step, &mut group[3], &reads[0], &writes[0]);
            }
            for ((sample, read), write) in last
                .iter_mut()
                .zip(first_reads.iter().rev())
                .zip(first_writes.iter().rev())
            {
                advance(&mut step, sample, read, write);
            }
        }
        step
    }

    /// Writes the sum of all `places` with their `gains` over `echoes`.
    fn tap<G: Gain>(&self, places: &[(Span, usize, f32); 7], gains: &[G; 7], echoes: &mut [f32]) {
        let ([(span, place, _), places @ ..], [first_gain, gains @ ..]) = (places, gains);
        self.read(*span, *place, echoes, Taken(*first_gain));
        let (places, _) = places.as_chunks::<3>();
        let (gains, _) = gains.as_chunks::<3>();
        for (places, gains) in places.iter().zip(gains) {
            self.add(places, *gains, echoes);
        }
    }

    /// Adds three `places` with their gains to `echoes`.
    fn add<G: Gain>(
        &self,
        places: &[(Span, usize, f32); 3],
        mut gains: [G; 3],
        mut echoes: &mut [f32],
    ) {
        let [mut a, mut b, mut c] = places.map(|(span, place, _)| self.cursor(span, place));
        while let Some((run, rest)) = split_off(echoes, a.left().min(b.left()).min(c.left())) {
            echoes = rest;
            let count = run.len();
            let (groups, last) = run.as_chunks_mut::<4>();
            let (first_a, a) = a.take(count).as_rchunks::<4>();
            let (first_b, b) = b.take(count).as_rchunks::<4>();
            let (first_c, c) = c.take(count).as_rchunks::<4>();
            let packed = a.iter().rev().zip(b.iter().rev()).zip(c.iter().rev());
            for (echoes, ((a, b), c)) in groups.iter_mut().zip(packed) {
                add(&mut echoes[0], &mut gains, [&a[3], &b[3], &c[3]]);
                add(&mut echoes[1], &mut gains, [&a[2], &b[2], &c[2]]);
                add(&mut echoes[2], &mut gains, [&a[1], &b[1], &c[1]]);
                add(&mut echoes[3], &mut gains, [&a[0], &b[0], &c[0]]);
            }
            let packed = first_a
                .iter()
                .rev()
                .zip(first_b.iter().rev())
                .zip(first_c.iter().rev());
            for (echo, ((a, b), c)) in last.iter_mut().zip(packed) {
                add(echo, &mut gains, [a, b, c]);
            }
        }
    }
}

#[inline]
fn add<G: Gain>(echo: &mut f32, gains: &mut [G; 3], packed: [&Cell<i16>; 3]) {
    let sum = *echo + gains[0].next() * unpack(packed[0].get());
    let sum = sum + gains[1].next() * unpack(packed[1].get());
    *echo = sum + gains[2].next() * unpack(packed[2].get());
}

/// Splits up to `count` samples off `samples` and returns them and the rest, or
/// `None` when `samples` is empty.
#[inline]
fn split_off(samples: &mut [f32], count: usize) -> Option<(&mut [f32], &mut [f32])> {
    samples
        .split_at_mut_checked(count.min(samples.len()))
        .filter(|(run, _)| !run.is_empty())
}

#[inline]
fn advance(step: &mut impl Step, sample: &mut f32, read: &Cell<i16>, write: &Cell<i16>) {
    let (next, written) = step.advance(*sample, unpack(read.get()));
    write.set(pack(written));
    *sample = next;
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a place in the line fits into an f32 without loss"
)]
const fn as_f32(length: usize) -> f32 {
    length as f32
}
