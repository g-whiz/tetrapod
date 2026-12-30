//! A distortion, which adds overtones to a signal in one of eight ways, and its parameters.

use core::{array, hint::cold_path, mem};

mod curve;
mod picture;
mod tone;

use crate::{
    StereoGain, TICK_FRAMES,
    choice_fade::ChoiceFade,
    decibels_to_gain,
    gain::POINT_FRAMES,
    parameter::parameter,
    ramp::{Line, Ramps},
    unrolled,
};
use curve::{Curve, Fold, Hard, Rectified, SineFold, Soft, Tube, nearest};
use tone::Tilt;

pub use picture::BentWave;

parameter! {
    /// The gain ahead of the curve of a distortion, from 0 to 36 dB.
    ///
    /// At 0 dB, a small signal passes with its level unchanged. [`Kind::Bits`] loses a bit
    /// for every 6 dB, and [`Kind::Rate`] an octave.
    Drive as decibels from 0.0 to 36.0
}

parameter! {
    /// What is added to the driven signal ahead of the curve, from -1 to 1.
    ///
    /// The curve then bends both halves of a wave in different ways, which adds even
    /// overtones. The output at rest is taken away again, so silence stays silent.
    Bias as value from -1.0 to 1.0
}

parameter! {
    /// The gain of the treble after the curve, from -12 to 12 dB. The bass gets the opposite
    /// gain, and 1 kHz keeps its level.
    Tone as decibels from -12.0 to 12.0
}

parameter! {
    /// The share of the distorted signal in the output, from 0 to 1. The rest is the input.
    Mix as share from 0.0 to 1.0
}

/// The way in which a distortion changes a signal.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A round curve, x - 4x^3/27 up to a driven level of 1.5 and full scale beyond.
    Soft,
    /// A round curve that ends earlier for the lower half of a wave, which also adds even
    /// overtones.
    Tube,
    /// A straight line that is cut off at full scale.
    Hard,
    /// A line that turns back at full scale, again and again.
    Fold,
    /// The same with round turns, close to a sine.
    SineFold,
    /// The size of the level, cut off at full scale, which doubles the pitch of a tone.
    Rectify,
    /// Fewer steps of the level, from 8 bits without drive down to 2 bits.
    Bits,
    /// A lower sample rate, from the whole one without drive down to a 63rd of it.
    Rate,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Self; 8] = [
        Self::Soft,
        Self::Tube,
        Self::Hard,
        Self::Fold,
        Self::SineFold,
        Self::Rectify,
        Self::Bits,
        Self::Rate,
    ];
}

/// The settings of a distortion besides its drive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    kind: Kind,
    bias: Bias,
    tone: Tone,
    mix: Mix,
}

impl Options {
    /// The soft curve alone.
    pub const PLAIN: Self = Self {
        kind: Kind::Soft,
        bias: Bias(0.0),
        tone: Tone(0.0),
        mix: Mix::MAX,
    };

    /// Creates the settings.
    #[must_use]
    pub const fn new(kind: Kind, bias: Bias, tone: Tone, mix: Mix) -> Self {
        Self {
            kind,
            bias,
            tone,
            mix,
        }
    }
}

/// The step of the driven input below which the difference of two areas would
/// have too few digits.
const SMALLEST_STEP: f32 = 0.01;

/// The steps of the level between 0 and full scale that [`Kind::Bits`] has without drive.
const LEVELS: f32 = 128.0;

const TICK: usize = TICK_FRAMES as usize;

/// The frames that a pass of a loop takes, because a jump takes as long as three
/// multiplications.
const GROUP: usize = 4;

/// The largest number of frames in a straight part of a fade.
const POINT: usize = POINT_FRAMES as usize;

/// A stereo distortion.
///
/// A curve adds overtones, and those above half the sample rate come back
/// as aliases, which are tones that do not fit the note. The distortion weakens
/// them because it does not take the curve at each sample. It takes the mean of the
/// curve along the straight line from the sample before. The mean delays the sound
/// by half a sample and also dampens the treble of a small signal, by 0.6 dB at 5
/// kHz and 2.4 dB at 10 kHz. The input that [`Mix`] adds gets the same delay and the same
/// loss, so both fit together.
///
/// [`Kind::Bits`] and [`Kind::Rate`] do nothing against aliases, which are their sound, and
/// have no such delay.
///
/// # Examples
///
/// ```
/// use vave_dsp::distortion::{Distortion, Drive};
///
/// let mut distortion = Distortion::new(Drive::new(20.0)?);
/// let (mut left, mut right) = ([0.5; 8], [-0.5; 8]);
/// distortion.process(&mut left, &mut right);
/// assert_eq!((left[7], right[7]), (1.0, -1.0));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Distortion {
    drive: Drive,
    tone: Tone,
    /// Whether the curve is all that the signal goes through.
    is_plain: bool,
    gain: Ramps<1, TICK_FRAMES>,
    channels: Channels,
    kind: ChoiceFade<Kind>,
    /// The channels of the kind that fades out.
    old_channels: Channels,
    bias: Ramps<1, TICK_FRAMES>,
    tilt: Tilt,
    mix: Ramps<1, TICK_FRAMES>,
    /// The input of the last frame.
    inputs: [f32; 2],
    hold: Hold,
}

/// The driven input of the last frame, and the area under the curve up to it.
#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    input: f32,
    area: f32,
}

/// Both channels, and one that hears silence. Its output is what the bias gives alone.
///
/// While the kind has no curve, all three stay at 0.
#[derive(Clone, Copy, Debug, Default)]
struct Channels {
    stereo: [Channel; 2],
    silent: Channel,
}

impl Channels {
    /// Returns the channels as if they had gone through the curve of `kind` all along.
    ///
    /// Each channel bends its last input again, because a second list of the curves would take
    /// about 0.5 KB.
    fn with_kind(mut self, kind: Kind) -> Self {
        for channel in self.stereo.iter_mut().chain([&mut self.silent]) {
            let mut input = [channel.input];
            *channel = Channel::default();
            channel.bend(kind, &mut input, Finish::NONE);
        }
        self
    }
}

/// The sample that [`Kind::Rate`] repeats.
#[derive(Clone, Copy, Debug)]
struct Hold {
    samples: [f32; 2],
    /// The part of the time until the next sample that has passed.
    elapsed: f32,
}

impl Distortion {
    /// Creates a distortion with the soft curve alone that has heard only silence.
    #[must_use]
    pub fn new(drive: Drive) -> Self {
        Self::with_options(drive, Options::PLAIN)
    }

    /// Creates a distortion that has heard only silence.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::distortion::{Bias, Distortion, Drive, Kind, Mix, Options, Tone};
    ///
    /// let options = Options::new(Kind::Hard, Bias::new(0.0)?, Tone::new(0.0)?, Mix::new(0.5)?);
    /// let mut distortion = Distortion::with_options(Drive::new(20.0)?, options);
    /// let (mut left, mut right) = ([0.5; 8], [-0.5; 8]);
    /// distortion.process(&mut left, &mut right);
    /// assert_eq!((left[7], right[7]), (0.75, -0.75));
    /// # Ok::<(), vave_dsp::RangeError>(())
    /// ```
    #[must_use]
    pub fn with_options(drive: Drive, options: Options) -> Self {
        Self {
            drive,
            tone: options.tone,
            is_plain: options
                == Options {
                    kind: options.kind,
                    ..Options::PLAIN
                },
            gain: Ramps::new([decibels_to_gain(drive.decibels())]),
            channels: Channels::default(),
            kind: ChoiceFade::new(options.kind),
            old_channels: Channels::default(),
            bias: Ramps::new([options.bias.value()]),
            tilt: Tilt::new(options.tone),
            mix: Ramps::new([options.mix.share()]),
            inputs: [0.0; 2],
            hold: Hold {
                samples: [0.0; 2],
                elapsed: 1.0,
            },
        }
    }

    /// Changes the drive, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// The drive that is already set changes nothing, so a change that has begun goes on. A new
    /// one costs one [`decibels_to_gain`]. [`Kind::Bits`] and [`Kind::Rate`] follow it at once.
    /// The function is safe to call in the audio path.
    pub fn set(&mut self, drive: Drive) {
        if drive != self.drive {
            self.drive = drive;
            self.gain.set_target([decibels_to_gain(drive.decibels())]);
        }
    }

    /// Changes the other settings.
    ///
    /// The bias, the tone, and the mix take effect gradually over the next [`TICK_FRAMES`]
    /// frames. A new kind fades in over [`Crossfade::FRAMES`](crate::Crossfade::FRAMES)
    /// frames, in which both kinds cost their time. Another one during a fade waits until it
    /// is over, and then only the newest one counts. A setting that stays the same goes on with
    /// its change. The function is safe to call in the audio path.
    pub fn set_options(&mut self, options: Options) {
        if options.tone != self.tone {
            self.tone = options.tone;
            self.tilt.set(options.tone);
        }
        self.bias.set_target([options.bias.value()]);
        self.mix.set_target([options.mix.share()]);
        self.kind.wanted = options.kind;
        self.is_plain = false;
    }

    /// Distorts one slice of each channel in place. Both have the same length.
    ///
    /// The samples have to be finite. The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.process_with_gains([1.0; 2], left, right);
    }

    /// Distorts one slice of each channel in place, and then applies `level` to them.
    ///
    /// The result is the same as that of [`process`](Self::process) and
    /// [`StereoGain::process`] after it, but for rounding. While `level` rests, the samples
    /// are read and written only once. The function is safe to call in the audio path.
    pub fn process_with_level(
        &mut self,
        level: &mut StereoGain,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        if let Some(gains) = level.resting() {
            self.process_with_gains(gains, left, right);
        } else {
            self.process(left, right);
            level.process(left, right);
        }
    }

    #[inline]
    fn process_with_gains(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        let ([.., left_input], [.., right_input]) = (&*left, &*right) else {
            return;
        };
        let inputs = [*left_input, *right_input];
        if self.is_plain && self.kind.new == Kind::Soft {
            self.process_plain(gains, left, right);
        } else {
            self.process_other(gains, left, right);
        }
        self.inputs = inputs;
    }

    /// Runs the soft curve without any option. Its loops apply the drive too,
    /// because most songs use only this curve.
    #[inline(never)]
    fn process_plain(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let moving = self.gain.moving_frames(frames);
        let line = self.gain.line();
        self.gain.skip(frames);
        let [target] = self.gain.target();
        let channels = [left, right].into_iter().zip(&mut self.channels.stereo);
        for ((samples, channel), gain) in channels.zip(gains) {
            let (moving, rest) = samples[..frames].split_at_mut(moving);
            if !moving.is_empty() {
                channel.run_with_line(moving, line, gain);
            }
            if !rest.is_empty() {
                channel.run_at_rest(rest, target, gain);
            }
        }
    }

    #[inline(never)]
    fn process_other(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        if !self.is_plain {
            self.process_with_options(gains, left, right);
            return;
        }
        let input = Input {
            gain: &self.gain,
            bias: None,
            gains,
        };
        let voice = (self.kind.new, &mut self.channels, &mut self.hold);
        input.bend_by(voice, left, right);
        self.gain.skip(frames);
    }

    fn process_with_options(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.chunks_mut(TICK).zip(right.chunks_mut(TICK)) {
            if self.mix.rest_at([1.0]) {
                self.bend_with_fade(gains, left, right);
                self.tilt.process(left, right);
            } else {
                self.process_with_input(gains, left, right);
            }
        }
        self.is_plain = !self.kind.is_fading()
            && !self.is_biased()
            && self.tilt.is_level()
            && self.mix.rest_at([1.0]);
    }

    /// Returns whether the bias is not 0, or was not 0 in the frame before.
    fn is_biased(&self) -> bool {
        !self.bias.rest_at([0.0]) || !self.channels.silent.rests_at(0.0)
    }

    /// Mixes the distorted signal with its input, for up to a tick.
    fn process_with_input(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        let [left_input, right_input] = &mut self.inputs;
        let sums = [
            sums_of_pairs(left, left_input),
            sums_of_pairs(right, right_input),
        ];
        let [mix] = self.mix.target();
        let is_moving = self.mix.moving_frames(1) > 0;
        let share = if is_moving { 1.0 } else { mix };
        self.bend_with_fade(gains.map(|gain| gain * share), left, right);
        self.tilt.process(left, right);
        let frames = left.len();
        for ((samples, sums), gain) in [left, right].into_iter().zip(&sums).zip(gains) {
            add_input(&self.mix, samples, sums.as_flattened(), gain);
        }
        self.mix.skip(frames);
    }

    /// Runs the curve over both channels, and the one before it too while it fades out.
    fn bend_with_fade(&mut self, gains: [f32; 2], left: &mut [f32], right: &mut [f32]) {
        let mut done = 0;
        while done < left.len() {
            let kind = self.kind.new;
            let fading = self.kind.moving_frames(left.len() - done);
            if self.kind.new != kind {
                self.old_channels = self.channels;
                self.channels = self.channels.with_kind(self.kind.new);
                if self.kind.new == Kind::Rate {
                    self.hold.elapsed = 1.0;
                }
            }
            let end = if fading > 0 {
                done + fading
            } else {
                left.len()
            };
            let (left, right) = (&mut left[done..end], &mut right[done..end]);
            let input = Input {
                gain: &self.gain,
                bias: self.is_biased().then_some(&self.bias),
                gains,
            };
            let new = (self.kind.new, &mut self.channels, &mut self.hold);
            if fading > 0 {
                let mut old = [[0.0; POINT]; 2];
                let [old_left, old_right] = &mut old;
                let (old_left, old_right) = (&mut old_left[..fading], &mut old_right[..fading]);
                old_left.copy_from_slice(left);
                old_right.copy_from_slice(right);
                input.bend_by(new, left, right);
                let last = (self.kind.old, &mut self.old_channels, &mut self.hold);
                input.bend_by(last, old_left, old_right);
                fade_from(left, old_left, self.kind.old_share());
                fade_from(right, old_right, self.kind.old_share());
                self.kind.skip(fading);
            } else {
                input.bend_by(new, left, right);
            }
            self.gain.skip(end - done);
            self.bias.skip(end - done);
            done = end;
        }
    }
}

/// Adds the share of the old sound that `line` gives. The function stands alone for the same
/// reason as [`add_input`].
#[inline(never)]
fn fade_from(new: &mut [f32], old: &[f32], mut line: Line<1>) {
    unrolled::each_with(new, old, |new, old| {
        let [share] = line.advance();
        *new += share * (old - *new);
    });
}

/// Rounds each sample to one of `steps` in a unit, moved by `shift`, and gives each step this
/// size. The function stands alone for the same reason as [`add_input`].
#[inline(never)]
fn round(samples: &mut [f32], steps: f32, shift: f32, size: f32) {
    unrolled::each(samples, |sample| {
        *sample = nearest(*sample * steps + shift) * size;
    });
}

/// Mixes the distorted samples of a channel with the sums of its input. `gain` is the one of the
/// channel.
///
/// The samples have their share already, unless the share moves.
///
/// The function stands alone, because the compiler would else repeat its loops for each channel.
#[inline(never)]
fn add_input(mix: &Ramps<1, TICK_FRAMES>, samples: &mut [f32], sums: &[f32], gain: f32) {
    let half = 0.5 * gain;
    let is_moving = mix.moving_frames(1) > 0;
    let moving = mix.moving_frames(samples.len());
    let mut line = mix.line();
    let [mix] = mix.target();
    let (sums, rest_sums) = sums[..samples.len()].split_at(moving);
    let (samples, rest) = samples.split_at_mut(moving);
    unrolled::each_with(samples, sums, |sample, sum| {
        let [mix] = line.advance();
        *sample = *sample * mix + sum * (half * (1.0 - mix));
    });
    let input_gain = half * (1.0 - mix);
    if is_moving {
        unrolled::each_with(rest, rest_sums, |sample, sum| {
            *sample = *sample * mix + sum * input_gain;
        });
    } else {
        unrolled::each_with(rest, rest_sums, |sample, sum| *sample += sum * input_gain);
    }
}

/// Returns the sum of each sample and the one before it, for up to a tick. `before` is the
/// sample before the first one, and then the last one.
///
/// The groups are made in their place, because an array of zeros would first cost as much as
/// the sums.
#[inline]
fn sums_of_pairs(samples: &[f32], before: &mut f32) -> [[f32; GROUP]; TICK / GROUP] {
    let padded;
    let tick: &[f32; TICK] = if let Ok(tick) = samples.try_into() {
        tick
    } else {
        cold_path();
        let mut copy = [0.0; TICK];
        copy[..samples.len()].copy_from_slice(samples);
        padded = copy;
        &padded
    };
    let mut last = mem::replace(before, samples.last().copied().unwrap_or(*before));
    let mut groups = tick.as_chunks().0.iter();
    array::from_fn(|_| {
        let [first, second, third, fourth] = groups.next().copied().unwrap_or_default();
        let sums = [first + last, second + first, third + second, fourth + third];
        last = fourth;
        sums
    })
}

/// A kind with its state in both channels. Only [`Kind::Rate`] uses the last part.
type Voice<'a> = (Kind, &'a mut Channels, &'a mut Hold);

/// What happens to a signal ahead of a curve and behind it.
struct Input<'a> {
    gain: &'a Ramps<1, TICK_FRAMES>,
    /// The bias, unless it is 0.
    bias: Option<&'a Ramps<1, TICK_FRAMES>>,
    /// The gain of each channel behind the curve.
    gains: [f32; 2],
}

impl Input<'_> {
    #[inline(never)]
    fn bend_by(&self, voice: Voice<'_>, left: &mut [f32], right: &mut [f32]) {
        let (kind, channels, hold) = voice;
        match kind {
            Kind::Bits => return self.reduce_bits(left, right),
            Kind::Rate => return self.reduce_rate(hold, left, right),
            _ => {}
        }
        let mut silence;
        let mut moving = None;
        let mut level = [0.0];
        if let Some(bias) = self.bias {
            let [target] = bias.target();
            if !channels.silent.rests_at(target) || bias.moving_frames(1) > 0 {
                silence = [0.0; TICK];
                let silence = &mut silence[..left.len().min(TICK)];
                self.drive(silence);
                channels.silent.bend(kind, silence, Finish::NONE);
                moving = Some(&*silence);
            } else {
                level = [target];
                channels.silent.bend(kind, &mut level, Finish::NONE);
            }
        }
        let [level] = level;
        let channels = [left, right].into_iter().zip(&mut channels.stereo);
        for ((samples, channel), gain) in channels.zip(self.gains) {
            self.drive(samples);
            channel.bend_around(kind, samples, moving, Finish { level, gain });
        }
    }

    /// Multiplies the samples by the drive and adds the bias.
    ///
    /// This is a pass of its own, so that each curve needs only one loop. The code of a loop
    /// for each combination of curve, bias, and movement would take 33 KB.
    #[inline(never)]
    fn drive(&self, samples: &mut [f32]) {
        let (mut line, [target]) = (self.gain.line(), self.gain.target());
        if let Some(bias) = self.bias {
            let (mut biases, [bias_target]) = (bias.line(), bias.target());
            let frames = samples.len();
            let moving = self
                .gain
                .moving_frames(frames)
                .max(bias.moving_frames(frames));
            let (moving, rest) = samples.split_at_mut(moving);
            unrolled::each_in_pairs(moving, |sample| {
                *sample = *sample * line.advance_or_rest()[0] + biases.advance_or_rest()[0];
            });
            unrolled::each(rest, |sample| *sample = *sample * target + bias_target);
            return;
        }
        let (moving, rest) = samples.split_at_mut(self.gain.moving_frames(samples.len()));
        unrolled::each(moving, |sample| *sample *= line.advance()[0]);
        unrolled::each(rest, |sample| *sample *= target);
    }

    /// Rounds each sample to a step of the level. The bias moves the steps by up to half of
    /// one.
    #[inline(never)]
    fn reduce_bits(&self, left: &mut [f32], right: &mut [f32]) {
        let [drive] = self.gain.target();
        let shift = self.bias.map_or(0.0, |bias| 0.5 * bias.target()[0]);
        let steps = LEVELS / drive;
        let step = drive * (1.0 / LEVELS);
        for (samples, gain) in [left, right].into_iter().zip(self.gains) {
            round(samples, steps, shift, step * gain);
        }
    }

    /// Repeats a frame until the time of the next one has come.
    #[inline(never)]
    fn reduce_rate(&self, hold: &mut Hold, left: &mut [f32], right: &mut [f32]) {
        let [drive] = self.gain.target();
        let part = 1.0 / drive;
        let [left_gain, right_gain] = self.gains;
        let Hold {
            samples: [mut left_sample, mut right_sample],
            mut elapsed,
        } = *hold;
        unrolled::each_frame(left, right, |left, right| {
            if elapsed >= 1.0 {
                elapsed -= 1.0;
                (left_sample, right_sample) = (*left, *right);
            }
            elapsed += part;
            (*left, *right) = (left_sample * left_gain, right_sample * right_gain);
        });
        *hold = Hold {
            samples: [left_sample, right_sample],
            elapsed,
        };
    }
}

/// What happens to the signal behind a curve.
#[derive(Clone, Copy, Debug)]
struct Finish {
    /// The level that is taken away.
    level: f32,
    /// The gain that is applied after that.
    gain: f32,
}

impl Finish {
    const NONE: Self = Self {
        level: 0.0,
        gain: 1.0,
    };
}

impl Channel {
    /// Sends `samples` through `drive`, the curve, and `finish`. Each of the two functions
    /// gets one frame after another.
    ///
    /// Only a long step needs the areas at both of its ends. A quiet signal has none, so the
    /// loop computes each area when a long step asks for it.
    #[inline]
    fn run<C: Curve>(
        &mut self,
        samples: &mut [f32],
        mut drive: impl FnMut(f32) -> f32,
        mut finish: impl FnMut(f32) -> f32,
    ) {
        let mut before = *self;
        let mut is_area_known = true;
        let (pairs, last) = samples.as_chunks_mut::<2>();
        for [first, second] in pairs {
            let inputs = [drive(*first), drive(*second)];
            let steps = [inputs[0] - before.input, inputs[1] - inputs[0]];
            let are_small = steps.map(|step| step.abs() < SMALLEST_STEP);
            if !are_small[0] && !is_area_known {
                before = Self::at::<C>(before.input);
            }
            let middles = [before.input + 0.5 * steps[0], inputs[0] + 0.5 * steps[1]];
            let means = if are_small == [true; 2] {
                middles.map(C::at)
            } else {
                let middle = Self::at::<C>(inputs[0]);
                let mut means = [(middle.area - before.area) / steps[0], 0.0];
                before = middle;
                if !are_small[1] {
                    before = Self::at::<C>(inputs[1]);
                    means[1] = (before.area - middle.area) / steps[1];
                }
                if are_small[0] || are_small[1] {
                    cold_path();
                    let small = usize::from(are_small[1]);
                    means[small] = C::at(middles[small]);
                }
                means
            };
            is_area_known = !are_small[1];
            before.input = inputs[1];
            [*first, *second] = means.map(&mut finish);
        }
        if !is_area_known {
            before = Self::at::<C>(before.input);
        }
        for sample in last {
            let after = Self::at::<C>(drive(*sample));
            *sample = finish(before.mean::<C>(after));
            before = after;
        }
        *self = before;
    }

    /// Sends driven samples through the curve of a kind, takes a level away, and applies a
    /// gain. A kind without a curve leaves them as they are.
    fn bend(&mut self, kind: Kind, samples: &mut [f32], Finish { level, gain }: Finish) {
        let finish = move |mean| (mean - level) * gain;
        match kind {
            Kind::Soft => self.run::<Soft>(samples, |sample| sample, finish),
            Kind::Tube => self.run::<Tube>(samples, |sample| sample, finish),
            Kind::Hard => self.run::<Hard>(samples, |sample| sample, finish),
            Kind::Fold => self.run::<Fold>(samples, |sample| sample, finish),
            Kind::SineFold => self.run::<SineFold>(samples, |sample| sample, finish),
            Kind::Rectify => self.run::<Rectified>(samples, |sample| sample, finish),
            Kind::Bits | Kind::Rate => {}
        }
    }

    /// Sends driven samples through the curve and takes off the output for silence, which is the
    /// level of `finish` while the bias rests.
    ///
    /// The function stands alone, because the compiler would else repeat its loop for each
    /// channel.
    #[inline(never)]
    fn bend_around(
        &mut self,
        kind: Kind,
        samples: &mut [f32],
        silence: Option<&[f32]>,
        finish: Finish,
    ) {
        let Some(silence) = silence else {
            return self.bend(kind, samples, finish);
        };
        self.bend(kind, samples, Finish::NONE);
        unrolled::each_with(samples, silence, |sample, silence| {
            *sample = (*sample - silence) * finish.gain;
        });
    }

    /// Runs the soft curve with a moving drive. The function stands alone, so that the
    /// processor keeps the gains in registers.
    #[inline(never)]
    fn run_with_line(&mut self, samples: &mut [f32], mut line: Line<1>, gain: f32) {
        let drive = move |sample| sample * line.advance()[0];
        self.run::<Soft>(samples, drive, move |mean| mean * gain);
    }

    /// Runs the soft curve with a resting drive, for the same reason as
    /// [`run_with_line`](Self::run_with_line).
    #[inline(never)]
    fn run_at_rest(&mut self, samples: &mut [f32], drive: f32, gain: f32) {
        self.run::<Soft>(
            samples,
            move |sample| sample * drive,
            move |mean| mean * gain,
        );
    }

    /// Returns whether the last input was `input`.
    #[expect(
        clippy::float_cmp,
        reason = "an input that differs at all is another one"
    )]
    fn rests_at(self, input: f32) -> bool {
        self.input == input
    }

    #[inline]
    fn at<C: Curve>(input: f32) -> Self {
        Self {
            input,
            area: C::area(input),
        }
    }

    /// Returns the mean of the curve on the way to the input of `after`.
    #[inline]
    fn mean<C: Curve>(self, after: Self) -> f32 {
        let step = after.input - self.input;
        if step.abs() < SMALLEST_STEP {
            C::at(self.input + 0.5 * step)
        } else {
            (after.area - self.area) / step
        }
    }
}
