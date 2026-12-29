use crate::{
    cycles::Cycles,
    hash::NoteStream,
    modulator::{Clock, RandomSettings},
};

/// The value of a step and the one before it.
#[derive(Clone, Copy, Debug)]
struct Pair {
    stream: NoteStream,
    step: u32,
    previous: f32,
    current: f32,
}

/// A clock whose steps have random values.
///
/// It keeps the values of the step in which it is, because one that differs little
/// from its neighbours takes several hashes. A new limit or repeat length therefore
/// counts from the next step on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RandomClock {
    pub(crate) clock: Clock,
    pair: Option<Pair>,
}

impl RandomClock {
    pub(crate) const fn new(clock: Clock) -> Self {
        Self { clock, pair: None }
    }

    /// Returns the value from -1 to 1 of the current step, into which the one before
    /// goes over during the part `smoothness` of the step.
    #[inline]
    pub(crate) fn value(&mut self, settings: &RandomSettings, stream: NoteStream) -> f32 {
        let Cycles { whole, fraction } = self.clock.cycles();
        let pair = match self.pair {
            Some(pair) if pair.step == whole && pair.stream == stream => pair,
            before => *self.pair.insert(settings.pair(before, stream, whole)),
        };
        let place = Cycles::fraction_of(fraction);
        if place < settings.smoothness {
            pair.previous + (pair.current - pair.previous) * (place / settings.smoothness)
        } else {
            pair.current
        }
    }
}

impl RandomSettings {
    #[inline(never)]
    fn pair(&self, before: Option<Pair>, stream: NoteStream, step: u32) -> Pair {
        let current = self.value_at(stream, step);
        let previous = match before {
            Some(pair) if pair.stream == stream && pair.step.wrapping_add(1) == step => {
                pair.current
            }
            _ => match step.checked_sub(1).or(self.count.checked_sub(1)) {
                Some(step) => self.value_at(stream, step),
                None => current,
            },
        };
        Pair {
            stream,
            step,
            previous,
            current,
        }
    }

    /// Returns the value of a step, which differs from those of its neighbours by at
    /// most `reach`.
    ///
    /// The value depends on nothing but the step, so it is the same after a jump. Every
    /// step whose number is a multiple of `span` has a value of its own, and so has the
    /// first one of a pattern that repeats. The one in the middle between two known steps
    /// gets a random value that both can reach, and halving the distance leads to the
    /// wanted step.
    fn value_at(&self, stream: NoteStream, step: u32) -> f32 {
        let step = step.checked_rem(self.count).unwrap_or(step);
        if self.span == 1 {
            return stream.value(step);
        }
        let (mut start, mut length) = match self.count {
            0 => (step & !(self.span - 1), self.span),
            count => (0, count),
        };
        let mut first = stream.value(start);
        let mut last = match self.count {
            0 => stream.value(start.wrapping_add(length)),
            _ => first,
        };
        let mut left = step.wrapping_sub(start);
        while left > 0 {
            let half = length / 2;
            let (ahead, behind) = (self.distance(half), self.distance(length - half));
            let low = (first - ahead).max(last - behind).max(-1.0);
            let high = (first + ahead).min(last + behind).min(1.0);
            let middle = start.wrapping_add(half);
            let value = 0.5 * (low + high) + 0.5 * (high - low) * stream.value(middle);
            if left < half {
                last = value;
                length = half;
            } else {
                first = value;
                start = middle;
                left -= half;
                length -= half;
            }
        }
        first
    }

    #[expect(clippy::cast_precision_loss, reason = "a span has at most 128 steps")]
    fn distance(&self, steps: u32) -> f32 {
        steps as f32 * self.reach
    }
}
