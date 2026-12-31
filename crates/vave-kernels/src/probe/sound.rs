use core::hint::black_box;

use vave_dsp::{
    Frequency, exp2,
    filter::{Cutoff, Filter, Resonance, Response},
    limiter::Limiter,
    oscillator::{Oscillator, Shape, Width},
};

const FRAMES: usize = 128;

/// A part of the signal processing.
#[derive(Clone, Copy)]
pub(super) enum Part {
    Limiter,
    /// The limiter four times over the same frames, which the first run has turned down.
    LimiterInTurn,
    /// A saw.
    Oscillator,
    /// A low-pass for both channels.
    Filter,
    Exp2,
}

/// The state of the parts.
pub(super) struct Parts {
    limiter: Limiter,
    others: Option<(Oscillator, Filter)>,
}

impl Parts {
    pub(super) fn new() -> Self {
        let mut others = None;
        if let (Ok(frequency), Ok(cutoff), Ok(resonance)) = (
            Frequency::new(black_box(220.0)),
            Cutoff::new(black_box(1000.0)),
            Resonance::new(black_box(2.0)),
        ) {
            let filter = Filter::new(Response::Low12, cutoff, resonance);
            others = Some((Oscillator::new(frequency), filter));
        }
        Self {
            limiter: Limiter::new(),
            others,
        }
    }
}

/// The input and the output of the parts.
#[derive(Clone, Debug)]
pub(super) struct Signal {
    left: [f32; FRAMES],
    right: [f32; FRAMES],
}

impl Signal {
    pub(super) const fn new() -> Self {
        Self {
            left: [0.0; FRAMES],
            right: [0.0; FRAMES],
        }
    }

    /// Fills the input with a ramp that falls back 4 times.
    #[expect(clippy::cast_precision_loss, reason = "the numbers are small")]
    pub(super) fn fill(&mut self) {
        for (place, (left, right)) in self.left.iter_mut().zip(&mut self.right).enumerate() {
            *left = (place % 32) as f32 / 32.0 - 0.5;
            *right = -*left;
        }
    }

    pub(super) fn run(&mut self, part: Part, state: &mut Parts) {
        let Self { left, right } = self;
        match (part, &mut state.others) {
            (Part::Limiter, _) => state.limiter.process(left, right),
            (Part::LimiterInTurn, _) => {
                for _ in 0..4 {
                    state.limiter.process(left, right);
                }
            }
            (Part::Oscillator, Some((oscillator, _))) => {
                oscillator.render(Shape::Saw(Width::MAX), left);
            }
            (Part::Filter, Some((_, filter))) => filter.process(left, right),
            (Part::Exp2, _) => {
                for sample in &mut *left {
                    *sample = exp2(*sample);
                }
            }
            (Part::Oscillator | Part::Filter, None) => {}
        }
        black_box((left, right));
    }
}
