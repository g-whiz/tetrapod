use super::{
    BandLine, Filter, GROUP_LENGTH, Groups, Memory, Numbers, State, frame_step,
    section::{Section, Shares},
    split_both,
};
use crate::unrolled;

/// The two filters of a bell or a notch with 12 dB per octave, which run in one loop.
///
/// Neither of them needs its low-pass or its high-pass for the output.
struct Pair {
    filters: [Filter; 2],
    parts: Parts,
}

/// The shares of the band-passes, which have the angle of their filter as a factor.
#[derive(Clone, Copy)]
struct Parts {
    /// What the second filter hears of the first one.
    passed: f32,
    /// What the output adds of each filter.
    added: [f32; 2],
}

impl Parts {
    /// Returns the shares in the first frame of a group from those in its last frame.
    #[inline]
    fn at_start(self, step: Self) -> Self {
        let steps = 1.0 - GROUP_LENGTH;
        let [first, second] = self.added;
        Self {
            passed: self.passed + steps * step.passed,
            added: [
                first + steps * step.added[0],
                second + steps * step.added[1],
            ],
        }
    }

    #[inline]
    fn next(&mut self, step: Self) {
        self.passed += step.passed;
        self.added[0] += step.added[0];
        self.added[1] += step.added[1];
    }
}

impl Pair {
    /// Creates the filters from the numbers of [`split_band`](super::section::split_band).
    #[inline]
    fn new([lower, upper, damping, added, passed]: &Numbers) -> Self {
        let filters = [lower, upper].map(|angle| {
            Filter::new(&Section {
                angle: *angle,
                damping: *damping,
                shares: Shares {
                    band: *added,
                    side: 0.0,
                },
            })
        });
        let [first, second] = &filters;
        let parts = Parts {
            passed: passed * first.inverse,
            added: [first.shares.band, second.shares.band],
        };
        Self { filters, parts }
    }

    #[inline]
    fn advance(&self, states: &mut [State; 2], sample: &mut f32, parts: Parts) {
        let [first, second] = &self.filters;
        let [first_state, second_state] = states;
        let input = *sample;
        let low = first.band_pass(first_state, input - first_state.low);
        let heard = input + parts.passed * low;
        let high = second.band_pass(second_state, heard - second_state.low);
        *sample = input + parts.added[0] * low + parts.added[1] * high;
    }
}

/// A run of the two filters of a band.
pub(super) struct PairRun<'a> {
    pub(super) filters: &'a mut [Memory; 2],
}

impl PairRun<'_> {
    /// Filters as [`BandRun::process`](super::BandRun::process) does.
    #[inline]
    pub(super) fn process(
        mut self,
        channels: [&mut [f32]; 2],
        line: &BandLine<'_>,
        remaining: u16,
        moving: usize,
    ) {
        let [(left, left_rest), (right, right_rest)] = split_both(channels, moving);
        if !left.is_empty() {
            self.follow([left, right], line, remaining);
        }
        if !left_rest.is_empty() {
            self.rest([left_rest, right_rest], line.target);
        }
    }

    #[inline]
    fn turn(&mut self, pair: &Pair) {
        for (filter, memory) in pair.filters.iter().zip(self.filters.iter_mut()) {
            filter.turn(memory);
        }
    }

    /// Filters one channel after the other, in groups that share the coefficients of the
    /// states. The shares move with every frame.
    #[inline(never)]
    fn follow(&mut self, channels: [&mut [f32]; 2], line: &BandLine<'_>, remaining: u16) {
        let mut groups = Groups {
            channels,
            remaining,
        };
        let [_, _, _, mut last_added, mut last_passed] = line.before_end(groups.before());
        while let Some(group) = groups.next() {
            let numbers = line.before_end(group.end);
            let pair = Pair::new(&numbers);
            self.turn(&pair);
            let [_, _, _, added, passed] = numbers;
            let [first, second] = &pair.filters;
            let step_added = frame_step(last_added, added);
            let step = Parts {
                passed: frame_step(last_passed, passed) * first.inverse,
                added: [step_added * first.inverse, step_added * second.inverse],
            };
            (last_added, last_passed) = (added, passed);
            let mut parts = pair.parts.at_start(step);
            for _ in 0..group.passed {
                parts.next(step);
            }
            for (channel, samples) in group.channels.into_iter().enumerate() {
                self.run(
                    channel,
                    samples,
                    |states, sample, parts: &mut Parts| {
                        pair.advance(states, sample, *parts);
                        parts.next(step);
                    },
                    parts,
                );
            }
        }
    }

    #[inline(never)]
    fn rest(&mut self, channels: [&mut [f32]; 2], numbers: &Numbers) {
        let pair = Pair::new(numbers);
        self.turn(&pair);
        for (channel, samples) in channels.into_iter().enumerate() {
            self.run(
                channel,
                samples,
                |states, sample, _| {
                    pair.advance(states, sample, pair.parts);
                },
                pair.parts,
            );
        }
    }

    /// Calls `advance` with the states of a channel and each of its samples.
    #[inline]
    fn run(
        &mut self,
        channel: usize,
        samples: &mut [f32],
        mut advance: impl FnMut(&mut [State; 2], &mut f32, &mut Parts),
        mut parts: Parts,
    ) {
        let [first, second] = &mut *self.filters;
        let (first, second) = (&mut first.states, &mut second.states);
        let (Some(first), Some(second)) = (first.get_mut(channel), second.get_mut(channel)) else {
            return;
        };
        let mut states = [*first, *second];
        unrolled::each(samples, |sample| advance(&mut states, sample, &mut parts));
        (*first, *second) = (states[0].or_silent(), states[1].or_silent());
    }
}
