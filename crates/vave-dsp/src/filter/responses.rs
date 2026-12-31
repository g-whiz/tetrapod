use core::mem;

use super::{Coefficients, Cutoff, Resonance, shape};
use crate::{
    TICK_FRAMES,
    choice_fade::ChoiceFade,
    one_pole,
    ramp::{Line, Ramps},
    unrolled,
};

/// What a [`Filter`] lets through, and how steeply it attenuates the rest.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Response {
    /// The frequencies below the cutoff, with 6 dB per octave above it.
    Low6,
    /// The frequencies below the cutoff, with 12 dB per octave above it.
    Low12,
    /// The frequencies below the cutoff, with 24 dB per octave above it.
    Low24,
    /// The frequencies around the cutoff, with 6 dB per octave on both sides and a gain of 1
    /// at the cutoff itself.
    Band,
    /// The frequencies above the cutoff, with 6 dB per octave below it.
    High6,
    /// The frequencies above the cutoff, with 12 dB per octave below it.
    High12,
    /// The frequencies above the cutoff, with 24 dB per octave below it.
    High24,
}

impl Response {
    /// Every response, with the low-pass filters first and the flattest one of each group
    /// ahead of the others.
    pub const ALL: [Self; 7] = [
        Self::Low6,
        Self::Low12,
        Self::Low24,
        Self::Band,
        Self::High6,
        Self::High12,
        Self::High24,
    ];

    const fn has_one_pole(self) -> bool {
        matches!(self, Self::Low6 | Self::High6)
    }
}

/// A stereo filter with a choice of slopes.
///
/// [`Response::Low12`], [`Response::Band`], and [`Response::High12`] are the outputs of one
/// stage of the second order. The filters with 24 dB per octave send its output through a
/// second one with a quality factor of 1. The gain at the cutoff is therefore the
/// [`Resonance`] for these slopes too. The filters with 6 dB per octave have one pole and lie
/// 3 dB down at the cutoff, whatever the resonance is.
///
/// The filter integrates with the trapezoidal rule. The gain at the cutoff is therefore exact,
/// and the frequencies above it are pressed together towards half the
/// [sample rate](crate::SAMPLE_RATE), where the low-pass and the band-pass reach zero. It stays
/// stable while its parameters move, however fast.
///
/// # Examples
///
/// ```
/// use vave_dsp::filter::{Cutoff, Filter, Resonance, Response};
///
/// let (cutoff, resonance) = (Cutoff::new(1000.0)?, Resonance::new(0.7)?);
/// let mut filter = Filter::new(Response::Low24, cutoff, resonance);
/// let (mut left, mut right) = ([1.0; 256], [0.0; 256]);
/// filter.process(&mut left, &mut right);
/// assert!(left[0] < 0.001 && left[255] > 0.95);
/// assert_eq!(right, [0.0; 256]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Filter {
    /// The tangent of half the angle that the cutoff turns in one sample, and the
    /// damping 1/Q.
    shape: Ramps<2, TICK_FRAMES>,
    /// The parameters from which the targets of `shape` come.
    parameters: (Cutoff, Resonance),
    response: ChoiceFade<Response>,
    states: [States; 2],
}

/// The states of one channel. Those that the present response does not need stand still.
#[derive(Clone, Copy, Debug, Default)]
struct States {
    first: [f32; 2],
    low: [f32; 2],
    high: [f32; 2],
    pole: f32,
}

impl States {
    /// Starts the parts that `new` needs and `old` does not from the sound in the others.
    fn start(&mut self, old: Response, new: Response) {
        if new.has_one_pole() && !old.has_one_pole() {
            let [_, low] = self.first;
            self.pole = low;
        }
        if old.has_one_pole() && !new.has_one_pole() {
            self.first = [0.0, self.pole];
        }
        match new {
            Response::Low24 => self.low = self.first,
            Response::High24 => self.high = [0.0; 2],
            Response::Low6
            | Response::Low12
            | Response::Band
            | Response::High6
            | Response::High12 => {}
        }
    }

    /// Filters samples with 6 or 24 dB per octave. All other responses leave them as they are.
    ///
    /// Both calls of a stereo filter and those of a mono one share this code, because the
    /// flash has little room.
    #[inline(never)]
    fn filter(&mut self, response: Response, shape: [f32; 2], samples: &mut [f32]) {
        match response {
            Response::Low6 => {
                let part = one_pole::part(shape[0]);
                unrolled::each_in_pairs(samples, |sample| {
                    *sample = one_pole::step(part, *sample, &mut self.pole);
                });
            }
            Response::High6 => {
                let part = one_pole::part(shape[0]);
                unrolled::each_in_pairs(samples, |sample| {
                    *sample -= one_pole::step(part, *sample, &mut self.pole);
                });
            }
            Response::Low24 => {
                let (first, second) = (Coefficients::new(shape), Coefficients::second(shape));
                unrolled::each_in_pairs(samples, |sample| {
                    let [low, _] = first.step(*sample, &mut self.first);
                    [*sample, _] = second.step(low, &mut self.low);
                });
            }
            Response::High24 => {
                let (first, second) = (Coefficients::new(shape), Coefficients::second(shape));
                unrolled::each_in_pairs(samples, |sample| {
                    let [low, band] = first.step(*sample, &mut self.first);
                    let high = *sample - low - band;
                    let [low, band] = second.step(high, &mut self.high);
                    *sample = high - low - band;
                });
            }
            Response::Low12 | Response::Band | Response::High12 => {}
        }
    }

    /// Filters samples with both responses, whose shares move along `line`.
    #[inline(never)]
    fn fade(
        &mut self,
        [old, new]: [Response; 2],
        shape: [f32; 2],
        mut line: Line<1>,
        samples: &mut [f32],
    ) {
        let stages = Stages::new(shape);
        for sample in samples {
            let [low, band] = stages.first.step(*sample, &mut self.first);
            let taps = Taps {
                input: *sample,
                low,
                band,
                pole: one_pole::step(stages.part, *sample, &mut self.pole),
            };
            let [old_share] = line.advance();
            let [old, new] = [old, new].map(|response| stages.finish(response, &taps, self));
            *sample = new + old_share * (old - new);
        }
    }
}

impl Filter {
    /// Creates a filter at rest.
    #[must_use]
    pub fn new(response: Response, cutoff: Cutoff, resonance: Resonance) -> Self {
        Self {
            shape: Ramps::new(shape(cutoff, resonance)),
            parameters: (cutoff, resonance),
            response: ChoiceFade::new(response),
            states: [States::default(); 2],
        }
    }

    /// Changes the parameters and keeps the sound that is in the filter.
    ///
    /// The cutoff and the resonance move in a straight line over the next
    /// [`TICK_FRAMES`] frames. A change of the response fades from one to the other over
    /// [`Crossfade::FRAMES`](crate::Crossfade::FRAMES) frames, in which both cost their time.
    /// Another change during this time waits until it is over, and then only the newest one
    /// counts. The function is safe to call in the audio path.
    pub fn set(&mut self, response: Response, cutoff: Cutoff, resonance: Resonance) {
        if (cutoff, resonance) != self.parameters {
            self.shape.set_target(shape(cutoff, resonance));
            self.parameters = (cutoff, resonance);
        }
        self.response.wanted = response;
    }

    /// Filters one slice of each channel in place.
    ///
    /// The slices have the same length, and the frames that only one of them has
    /// stay as they are. The samples have to be finite. The function is safe to
    /// call in the audio path.
    #[inline(never)]
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let (left, _) = left.split_at_mut(frames);
        let (right, _) = right.split_at_mut(frames);
        self.run(frames, [left, right]);
    }

    /// Filters a signal of one channel in place, at half the cost of
    /// [`process`](Self::process).
    ///
    /// The result is that of the left channel, whose sound the filter keeps. The
    /// samples have to be finite. The function is safe to call in the audio path.
    #[inline(never)]
    pub fn process_mono(&mut self, samples: &mut [f32]) {
        self.run(samples.len(), [samples]);
    }

    /// Filters `frames` frames of the first channels.
    fn run<const CHANNELS: usize>(&mut self, frames: usize, mut channels: [&mut [f32]; CHANNELS]) {
        let mut resting = frames;
        loop {
            let before = self.response.new;
            let fading = self.response.moving_frames(resting);
            let (old, new) = (self.response.old, self.response.new);
            if new != before {
                for states in &mut self.states {
                    states.start(old, new);
                }
            }
            if fading == 0 {
                break;
            }
            self.fade(fading, &mut channels);
            resting -= fading;
        }
        match self.response.new {
            Response::Low12 => self.run_stage(resting, channels, |_, low, _| low),
            Response::Band => self.run_stage(resting, channels, |_, _, band| band),
            Response::High12 => {
                self.run_stage(resting, channels, |input, low, band| input - low - band);
            }
            response @ (Response::Low6 | Response::Low24 | Response::High6 | Response::High24) => {
                self.each_group(resting, &mut channels, |shape, _, samples, states| {
                    states.filter(response, shape, samples);
                });
            }
        }
    }

    #[inline]
    fn run_stage<const CHANNELS: usize>(
        &mut self,
        frames: usize,
        mut channels: [&mut [f32]; CHANNELS],
        mix: impl Fn(f32, f32, f32) -> f32,
    ) {
        self.each_group(frames, &mut channels, |shape, _, samples, states| {
            Coefficients::new(shape).filter(samples, &mut states.first, &mix);
        });
    }

    /// Filters `frames` frames, which belong to one straight part of a fade.
    fn fade<const CHANNELS: usize>(
        &mut self,
        frames: usize,
        channels: &mut [&mut [f32]; CHANNELS],
    ) {
        let line = self.response.old_share();
        let responses = [self.response.old, self.response.new];
        self.each_group(frames, channels, |shape, done, samples, states| {
            states.fade(responses, shape, line.after(done), samples);
        });
        self.response.skip(frames);
    }

    /// Takes the next `frames` frames out of `channels` in groups with one shape each.
    /// `filter` gets the shape, the number of the first frame of the group, and the samples
    /// and the states of one channel after another. Every channel has at least `frames` frames,
    /// and the limit shows the compiler that no split can fail.
    #[inline]
    fn each_group<const CHANNELS: usize>(
        &mut self,
        frames: usize,
        channels: &mut [&mut [f32]; CHANNELS],
        filter: impl Fn([f32; 2], usize, &mut [f32], &mut States),
    ) {
        let mut done = 0;
        while done < frames {
            let (count, shape) = self.shape.advance_group(frames - done);
            debug_assert!(channels.iter().all(|channel| channel.len() >= count));
            let count = channels
                .iter()
                .fold(count, |count, channel| count.min(channel.len()));
            for (channel, states) in channels.iter_mut().zip(&mut self.states) {
                let (samples, rest) = mem::take(channel).split_at_mut(count);
                *channel = rest;
                filter(shape, done, samples, states);
            }
            done += count;
        }
    }
}

/// The coefficients of every part of the filter.
struct Stages {
    first: Coefficients,
    second: Coefficients,
    part: f32,
}

/// The input of a frame and the outputs of the parts that both responses of a fade can use.
struct Taps {
    input: f32,
    low: f32,
    band: f32,
    pole: f32,
}

impl Stages {
    fn new(shape: [f32; 2]) -> Self {
        Self {
            first: Coefficients::new(shape),
            second: Coefficients::second(shape),
            part: one_pole::part(shape[0]),
        }
    }

    /// Returns the output of `response`.
    fn finish(&self, response: Response, taps: &Taps, states: &mut States) -> f32 {
        let high = taps.input - taps.low - taps.band;
        match response {
            Response::Low6 => taps.pole,
            Response::High6 => taps.input - taps.pole,
            Response::Low12 => taps.low,
            Response::Band => taps.band,
            Response::High12 => high,
            Response::Low24 => {
                let [low, _] = self.second.step(taps.low, &mut states.low);
                low
            }
            Response::High24 => {
                let [low, band] = self.second.step(high, &mut states.high);
                high - low - band
            }
        }
    }
}

impl Coefficients {
    /// Returns those of a second stage with the same cutoff and a quality factor of 1.
    fn second([angle, _]: [f32; 2]) -> Self {
        Self::new([angle, 1.0])
    }
}
