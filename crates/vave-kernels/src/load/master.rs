use vave_dsp::{
    compressor::Compressor,
    delay::{Delay, Feedback, Time},
    eq::Eq,
    reverb::{Decay, Reverb},
};

use super::{DELAY_SAMPLES, Stage, Track, chain};
use crate::{BLOCK_FRAMES, LINE_SAMPLES};

/// The memory of the shared delay and of the shared reverb.
///
/// It holds only zeros before the first block.
#[derive(Debug)]
pub struct Lines<'a> {
    delay: &'a mut [i16; DELAY_SAMPLES],
    reverb: &'a mut [i16; LINE_SAMPLES],
}

impl<'a> Lines<'a> {
    /// Creates the pair from the memory of each effect.
    pub const fn new(
        delay: &'a mut [i16; DELAY_SAMPLES],
        reverb: &'a mut [i16; LINE_SAMPLES],
    ) -> Self {
        Self { delay, reverb }
    }
}

/// The effects that all tracks share, and the master chain.
#[derive(Clone, Debug)]
pub struct Master {
    effects: Option<Effects>,
    delay: [[f32; BLOCK_FRAMES]; 2],
    reverb: [[f32; BLOCK_FRAMES]; 2],
}

#[derive(Clone, Debug)]
struct Effects {
    delay: Delay,
    reverb: Reverb,
    eq: Eq,
    compressor: Compressor,
    limiter: Compressor,
}

impl Master {
    pub(super) const fn new() -> Self {
        Self {
            effects: None,
            delay: [[0.0; BLOCK_FRAMES]; 2],
            reverb: [[0.0; BLOCK_FRAMES]; 2],
        }
    }

    pub(super) fn start(&mut self) {
        let time = Time::new(1000.5).unwrap_or(Time::MIN);
        let feedback = Feedback::new(0.5).unwrap_or(Feedback::MIN);
        self.effects = Some(Effects {
            delay: Delay::new(time, feedback),
            reverb: Reverb::new(Decay::new(2.0).unwrap_or(Decay::MIN)),
            eq: chain::equalizer([120.0, 500.0, 2500.0, 8000.0], [3.0, -3.0, 2.0, 1.5]),
            compressor: chain::compressor(-18.0, 2.0),
            limiter: chain::compressor(-3.0, 20.0),
        });
    }

    /// Writes the mix of both groups of `tracks` over `left` and `right`, and calls
    /// `observe` after each stage.
    ///
    /// Each track has rendered its block before. The function is for the audio
    /// path, whose limit it measures.
    pub fn mix(
        &mut self,
        tracks: [&[Track]; 2],
        lines: &mut Lines<'_>,
        left: &mut [f32; BLOCK_FRAMES],
        right: &mut [f32; BLOCK_FRAMES],
        observe: &mut dyn FnMut(Stage),
    ) {
        const DELAY_SEND: f32 = 0.3;
        const REVERB_SEND: f32 = 0.2;
        left.fill(0.0);
        right.fill(0.0);
        self.delay = [[0.0; BLOCK_FRAMES]; 2];
        self.reverb = [[0.0; BLOCK_FRAMES]; 2];
        for track in tracks.into_iter().flatten() {
            let (track_left, track_right) = track.output();
            let channels = [(&mut *left, track_left), (&mut *right, track_right)];
            for (((dry, samples), delay), reverb) in channels
                .into_iter()
                .zip(&mut self.delay)
                .zip(&mut self.reverb)
            {
                for (((dry, delay), reverb), sample) in
                    dry.iter_mut().zip(delay).zip(reverb).zip(samples)
                {
                    *dry += sample;
                    *delay += DELAY_SEND * sample;
                    *reverb += REVERB_SEND * sample;
                }
            }
        }
        observe(Stage::Mix);

        let Some(effects) = &mut self.effects else {
            return;
        };
        let [delay_left, delay_right] = &mut self.delay;
        effects.delay.process(delay_left, delay_right, lines.delay);
        add(left, delay_left);
        add(right, delay_right);
        observe(Stage::Delay);

        let [reverb_left, reverb_right] = &mut self.reverb;
        effects
            .reverb
            .process(reverb_left, reverb_right, lines.reverb);
        add(left, reverb_left);
        add(right, reverb_right);
        observe(Stage::Reverb);

        effects.eq.process(left, right);
        observe(Stage::MasterEq);
        effects.compressor.process(left, right);
        observe(Stage::MasterCompressor);
        effects.limiter.process(left, right);
        observe(Stage::Limiter);
    }
}

fn add(sums: &mut [f32], samples: &[f32]) {
    for (sum, sample) in sums.iter_mut().zip(samples) {
        *sum += sample;
    }
}
