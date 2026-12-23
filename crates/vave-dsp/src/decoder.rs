//! A decoder that plays compressed samples at any speed.
//!
//! The samples are in the 4-bit format IMA ADPCM, which stores each sample as a
//! step from the one before. A block has 256 bytes and holds 505 samples of one
//! channel. It starts with the first sample in 16 bits, the index of the step
//! size, and a reserved byte, which the decoder ignores.

use crate::parameter::parameter;

parameter! {
    /// The number of samples that a decoder moves ahead for each frame of its
    /// output, from 1/64 to 4.
    ///
    /// At 1, a recording plays at its original pitch if it was made at the
    /// [sample rate](crate::SAMPLE_RATE) of the output. At 2 it sounds an octave
    /// higher.
    Speed as value from 0.015_625 to 4.0
}

/// The reason why compressed samples were rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The data ends inside a block.
    Truncated,
    /// The header of a block holds an index above 88, for which there is no step
    /// size.
    StepIndex,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Truncated => "data ends inside a block",
            Self::StepIndex => "step index above 88",
        })
    }
}

impl core::error::Error for DecodeError {}

const BLOCK_BYTES: usize = 256;
const BLOCK_SAMPLES: u16 = 505;

/// The number of bits after the binary point of a position between two samples.
const FRACTION_BITS: u32 = 24;
const ONE: f32 = 16_777_216.0;

const STEP_SIZES: [u16; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10_442, 11_487, 12_635, 13_899, 15_289, 16_818, 18_500, 20_350, 22_385, 24_623, 27_086, 29_794,
    32_767,
];

/// A voice that plays one recording of compressed samples.
///
/// The decoder stores its place in the recording and never the data, so each call
/// to [`render`](Self::render) gets the same data again. Two decoders can play the
/// same data. To jump to another slice without a click, a caller starts a second
/// decoder there and fades from the first to the second.
///
/// # Examples
///
/// ```
/// use vave_dsp::decoder::{Decoder, Speed};
///
/// let mut data = [0; 512];
/// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
/// data[256..258].copy_from_slice(&(-8192_i16).to_le_bytes());
///
/// let mut decoder = Decoder::new(Speed::new(1.0)?);
/// let mut output = [0.0; 1];
/// decoder.render(&data, &mut output)?;
/// assert_eq!(output, [0.25]);
///
/// decoder.start_at(505);
/// decoder.render(&data, &mut output)?;
/// assert_eq!(output, [-0.25]);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Decoder {
    step: u32,
    fraction: u32,
    pending: u32,
    block: u32,
    place: u16,
    current: i16,
    next: i16,
    step_index: u8,
}

impl Decoder {
    /// Creates a decoder that starts at the first sample.
    #[must_use]
    pub fn new(speed: Speed) -> Self {
        let mut decoder = Self {
            step: 0,
            fraction: 0,
            pending: 0,
            block: 0,
            place: 0,
            current: 0,
            next: 0,
            step_index: 0,
        };
        decoder.set(speed);
        decoder.start_at(0);
        decoder
    }

    /// Changes the speed and goes on from the current place.
    ///
    /// The pitch jumps and the signal does not, so the change makes no click. The
    /// function is safe to call in the audio path.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a speed is positive and at most 4, so the product is at most 2 to the power of 26"
    )]
    pub fn set(&mut self, speed: Speed) {
        self.step = (speed.value() * ONE) as u32;
    }

    /// Moves to `sample`, counted from 0 at the start of the data.
    ///
    /// The decoder finds the block itself, because sample `n` lies in block `n /
    /// 505`, which starts at byte `n / 505 * 256`. A caller that lends only the
    /// data from that byte on starts at sample `n % 505` instead.
    ///
    /// A block can only be decoded from its start. The next call to
    /// [`render`](Self::render) therefore also decodes the samples of the block
    /// that lie before `sample`, which are up to 504. A place after the end of the
    /// data gives silence. The function is safe to call in the audio path.
    pub fn start_at(&mut self, sample: u32) {
        self.block = sample / u32::from(BLOCK_SAMPLES);
        self.pending = sample % u32::from(BLOCK_SAMPLES) + 2;
        self.place = 0;
        self.fraction = 0;
        self.current = 0;
        self.next = 0;
    }

    /// Replaces `output` with the next samples of `data`, from -1 to 1.
    ///
    /// `data` consists of whole blocks and is the same in each call. Between two
    /// samples the decoder interpolates in a straight line. After the last sample
    /// it gives silence. No content of `data` can make it panic. The function is
    /// safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// The part of `output` that could not be decoded is silent, and each further
    /// call returns the same error until the decoder starts elsewhere.
    ///
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of
    ///   256. Nothing is decoded then.
    /// - [`DecodeError::StepIndex`] when playback reaches a block whose header
    ///   holds an index above 88.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a fraction has 24 bits, which an f32 holds exactly"
    )]
    pub fn render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError> {
        output.fill(0.0);
        let (blocks, rest) = data.as_chunks::<BLOCK_BYTES>();
        if !rest.is_empty() {
            return Err(DecodeError::Truncated);
        }
        for sample in output {
            while self.pending > 0 {
                let next = self.read(blocks)?;
                self.current = self.next;
                self.next = next;
                self.pending -= 1;
            }
            let (current, next) = (f32::from(self.current), f32::from(self.next));
            *sample = (current + (next - current) * (self.fraction as f32 / ONE)) / 32_768.0;
            let position = self.fraction + self.step;
            self.pending = position >> FRACTION_BITS;
            self.fraction = position & ((1 << FRACTION_BITS) - 1);
        }
        Ok(())
    }

    /// Decodes the sample after `next`, which is 0 after the end of the data.
    fn read(&mut self, blocks: &[[u8; BLOCK_BYTES]]) -> Result<i16, DecodeError> {
        let block = usize::try_from(self.block)
            .ok()
            .and_then(|block| blocks.get(block));
        let Some([low, high, step_index, _, codes @ ..]) = block else {
            return Ok(0);
        };
        let Some(code_place) = self.place.checked_sub(1) else {
            step_size(*step_index)?;
            self.step_index = *step_index;
            self.place = 1;
            return Ok(i16::from_le_bytes([*low, *high]));
        };
        let pair = codes
            .get(usize::from(code_place / 2))
            .copied()
            .unwrap_or_default();
        let code = if code_place % 2 == 0 {
            pair & 0xf
        } else {
            pair >> 4
        };
        let sample = self.decode(code)?;
        self.place += 1;
        if self.place == BLOCK_SAMPLES {
            self.place = 0;
            self.block += 1;
        }
        Ok(sample)
    }

    fn decode(&mut self, code: u8) -> Result<i16, DecodeError> {
        let step = step_size(self.step_index)?;
        let mut difference = step >> 3;
        for (bit, part) in [(4, step), (2, step >> 1), (1, step >> 2)] {
            if code & bit != 0 {
                difference += part;
            }
        }
        self.step_index = match code & 7 {
            large @ 4.. => (self.step_index + 2 * (large - 3)).min(88),
            _ => self.step_index.saturating_sub(1),
        };
        Ok(if code & 8 == 0 {
            self.next.saturating_add_unsigned(difference)
        } else {
            self.next.saturating_sub_unsigned(difference)
        })
    }
}

fn step_size(index: u8) -> Result<u16, DecodeError> {
    STEP_SIZES
        .get(usize::from(index))
        .copied()
        .ok_or(DecodeError::StepIndex)
}
