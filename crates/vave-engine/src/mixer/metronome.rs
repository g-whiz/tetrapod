use vave_dsp::SteadySine;
use vave_seq::{BLOCK_FRAMES, Click};

const FRAMES: usize = BLOCK_FRAMES as usize;

/// The increments of the phase per frame for 1,000 Hz, and for 1,500 Hz on the first beat of a
/// bar, at 750,000 / 17 frames per second.
const PLAIN: u32 = 97_352_592;
const ACCENTED: u32 = 146_028_888;
/// The largest sample of a click.
const LOUDEST: f32 = 0.25;
/// The factor of the loudness per frame, which falls to a hundredth in 40 ms.
const FALL: f32 = 0.997_394;
/// The loudness at which a click ends, 80 dB below full scale.
const SILENT: f32 = 0.000_1;

/// The voice of the clicks that count in and mark the beats of a take: a short sine, which is
/// higher on the first beat of a bar.
#[derive(Clone, Debug)]
pub(super) struct Metronome {
    sine: SteadySine,
    loudness: f32,
}

impl Metronome {
    pub(super) const fn new() -> Self {
        Self {
            sine: SteadySine::new(0, 0),
            loudness: 0.0,
        }
    }

    /// Adds the click of this block, or the rest of an earlier one, to both channels.
    pub(super) fn run(
        &mut self,
        click: Option<Click>,
        left: &mut [f32; FRAMES],
        right: &mut [f32; FRAMES],
    ) {
        let start = click.map(|click| usize::from(click.frame().number()));
        if start.is_none() && self.loudness == 0.0 {
            return;
        }
        for (frame, (left, right)) in left.iter_mut().zip(right).enumerate() {
            if let Some(click) = click.filter(|_| start == Some(frame)) {
                let increment = if click.is_accented() { ACCENTED } else { PLAIN };
                self.sine = SteadySine::new(0, increment);
                self.loudness = LOUDEST;
            }
            if self.loudness > SILENT {
                let sample = self.loudness * self.sine.advance();
                self.loudness *= FALL;
                *left += sample;
                *right += sample;
            } else {
                self.loudness = 0.0;
            }
        }
    }
}
