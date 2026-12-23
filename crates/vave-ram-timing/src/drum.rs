use core::hint::black_box;

use vave_dsp::{
    Frequency, RangeError,
    decoder::{Decoder, Speed},
    fm::{Feedback, FmPair, Index, Ratio},
};
use vave_kernels::BLOCK_FRAMES;

/// Blocks of compressed samples, whose bytes have no pattern that matters.
static SAMPLES: [u8; 2048] = {
    let mut data = [0; 2048];
    let mut word = 0x2545_f491_u32;
    let mut place = 0;
    while place < data.len() {
        word ^= word << 13;
        word ^= word >> 17;
        word ^= word << 5;
        let byte = word.to_le_bytes()[3];
        data[place] = if place % 256 == 2 { byte >> 2 } else { byte };
        place += 1;
    }
    data
};

/// The number of blocks from one start to the next, in which the data does not end.
const BLOCKS: u8 = 16;

/// One hit of the drum kit: a compressed sample near its original speed, and a tone
/// of two oscillators. It has neither the gains of a mixer nor modulation.
///
/// ```
/// use vave_ram_timing::DrumHit;
///
/// let mut hit = DrumHit::new()?;
/// let mut output = [0.0; 128];
/// hit.render(&mut output);
/// assert!(output.iter().any(|sample| *sample != 0.0));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct DrumHit {
    transient: Decoder,
    tone: FmPair,
    blocks: u8,
}

impl DrumHit {
    /// Creates a hit that starts with the next block.
    ///
    /// # Errors
    ///
    /// Returns a [`RangeError`] if a setting lies outside its range, which the
    /// settings of this function never do.
    pub fn new() -> Result<Self, RangeError> {
        Ok(Self {
            transient: Decoder::new(Speed::new(black_box(1.05))?),
            tone: FmPair::new(
                Frequency::new(black_box(180.0))?,
                Ratio::new(black_box(2.0))?,
                Index::new(black_box(1.5))?,
                Feedback::MIN,
            ),
            blocks: 0,
        })
    }

    /// Writes the next block over `output`, and starts the hit again every few
    /// blocks. An error of the decoder gives NaN, so that it changes the results.
    pub fn render(&mut self, output: &mut [f32; BLOCK_FRAMES]) {
        if self.blocks == 0 {
            self.transient.start_at(black_box(0));
            self.blocks = BLOCKS;
        }
        self.blocks -= 1;
        let mut tone = [0.0; BLOCK_FRAMES];
        if self.transient.render(black_box(&SAMPLES), output).is_err() {
            output.fill(f32::NAN);
        }
        self.tone.render(&mut tone);
        for (sample, tone) in output.iter_mut().zip(tone) {
            *sample += tone;
        }
    }
}
