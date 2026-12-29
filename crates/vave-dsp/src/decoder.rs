//! A decoder that plays compressed samples at any speed.
//!
//! The samples are in the 4-bit format IMA ADPCM, which stores each sample as a
//! step from the one before. A block has 256 bytes and holds 505 samples of one
//! channel. It starts with the first sample in 16 bits, the index of the step
//! size, and a reserved byte, which the decoder ignores.

use core::hint::black_box;

use crate::{
    parameter::parameter,
    playback::{ONE_AS_F32, Playback},
};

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
    /// The data does not end with the block that holds the last sample.
    Count,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Truncated => "data ends inside a block",
            Self::StepIndex => "step index above 88",
            Self::Count => "wrong number of samples",
        })
    }
}

impl core::error::Error for DecodeError {}

const BLOCK_BYTES: usize = 256;
pub(crate) const BLOCK_SAMPLES: u32 = 505;
/// The distances between decoded samples, by step index. An encoder needs them.
pub const STEP_SIZES: [u16; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10_442, 11_487, 12_635, 13_899, 15_289, 16_818, 18_500, 20_350, 22_385, 24_623, 27_086, 29_794,
    32_767,
];

/// The number of codes that differ in more than their sign.
pub(crate) const CODE_SIZES: u32 = 8;
pub(crate) const LAST_STEP_INDEX: u32 = 88;

/// What each code does at each step index.
///
/// The upper 16 bits hold the distance to the next sample. The lower ones hold the
/// place of the first entry for the step index that follows. The entries after the
/// last step index are unused. They make the length a power of two, so that a mask
/// replaces the check of a place.
#[expect(clippy::cast_possible_truncation, reason = "every place is below 1024")]
static MOVES: [u32; 1024] = {
    let mut moves = [0; 1024];
    let mut place = 0;
    while place < STEP_SIZES.len() * CODE_SIZES as usize {
        let (index, size) = (place as u32 / CODE_SIZES, place as u32 % CODE_SIZES);
        let step = STEP_SIZES[index as usize] as u32;
        let mut distance = step >> 3;
        if size & 4 != 0 {
            distance += step;
        }
        if size & 2 != 0 {
            distance += step >> 1;
        }
        if size & 1 != 0 {
            distance += step >> 2;
        }
        let next = if size < 4 {
            index.saturating_sub(1)
        } else if index + 2 * (size - 3) < LAST_STEP_INDEX {
            index + 2 * (size - 3)
        } else {
            LAST_STEP_INDEX
        };
        moves[place] = (distance << 16) | (next * CODE_SIZES);
        place += 1;
    }
    moves
};

/// Where a decoder stands between two codes.
///
/// An encoder follows the decoder with it, so that it knows what each code leads to.
///
/// # Examples
///
/// ```
/// use vave_dsp::decoder::Place;
///
/// let start = Place::new(1_000, 0).ok_or("no such step size")?;
/// let next = start.follow(0b0111);
/// assert_eq!((next.sample(), next.step_index()), (1_011, 8));
/// assert_eq!(start.follow(0b1111).sample(), 989);
/// # Ok::<(), &str>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    sample: i16,
    moves: u32,
}

impl Place {
    /// The place before the first code of a recording that starts from silence.
    pub const START: Self = Self {
        sample: 0,
        moves: 0,
    };

    /// Creates the place after a sample, with the index of the step size for the next code.
    /// Returns `None` for an index above 88.
    #[must_use]
    pub const fn new(sample: i16, step_index: u8) -> Option<Self> {
        if step_index as u32 > LAST_STEP_INDEX {
            return None;
        }
        Some(Self {
            sample,
            moves: step_index as u32 * CODE_SIZES,
        })
    }

    /// Returns the last sample.
    #[must_use]
    pub const fn sample(self) -> i16 {
        self.sample
    }

    /// Returns the index of the step size for the next code.
    #[must_use]
    #[expect(clippy::cast_possible_truncation, reason = "an index is at most 88")]
    pub const fn step_index(self) -> u8 {
        (self.moves / CODE_SIZES) as u8
    }

    /// Returns the place after the code in the lower 4 bits of `code`.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a sample is limited to 16 bits"
    )]
    pub fn follow(self, code: u8) -> Self {
        let (sample, moves) = follow(self.sample.into(), self.moves, code.into());
        Self {
            sample: sample as i16,
            moves,
        }
    }
}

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
    playback: Playback<BLOCK_BYTES, 4>,
}

impl Decoder {
    /// Creates a decoder that starts at the first sample.
    #[must_use]
    pub fn new(speed: Speed) -> Self {
        Self {
            playback: Playback::new(step(speed)),
        }
    }

    /// Changes the speed and goes on from the current place.
    ///
    /// The pitch jumps and the signal does not, so the change makes no click. The
    /// function is safe to call in the audio path.
    pub fn set(&mut self, speed: Speed) {
        self.playback.set_step(step(speed));
    }

    /// Moves to `sample`, counted from 0 at the start of the data.
    ///
    /// The decoder finds the block itself, because sample `n` lies in block `n /
    /// 505`, which starts at byte `n / 505 * 256`. A caller that lends only the
    /// data from that byte on starts at sample `n % 505` instead.
    ///
    /// A block can only be decoded from its start, and the interpolation also reads the
    /// three samples before `sample`. The next call to [`render`](Self::render)
    /// therefore also decodes up to 507 samples that lie before `sample`. A place after
    /// the end of the data gives silence. The function is safe to call in the audio path.
    pub fn start_at(&mut self, sample: u32) {
        self.playback.start_at(sample);
    }

    /// Replaces `output` with the next samples of `data`, from -1 to 1.
    ///
    /// `data` consists of whole blocks and is the same in each call. Between two
    /// samples the decoder interpolates with a filter that reads 4 samples on each
    /// side, and silence before the first sample. It can give values up to 2 there.
    /// After the last sample it gives silence. No content of `data` can make it panic.
    /// The function is safe to call in the audio path.
    ///
    /// Above a speed of 1, the frequencies above half the output rate fold back, because
    /// the filter leaves them in.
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
    pub fn render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError> {
        if !data.len().is_multiple_of(BLOCK_BYTES) {
            output.fill(0.0);
            return Err(DecodeError::Truncated);
        }
        self.playback.render(data, output)
    }

    /// Replaces `output` like [`render`](Self::render), up to the last of `samples`.
    ///
    /// Every frame after the last sample is silent. The function is safe to call in the
    /// audio path.
    ///
    /// # Errors
    ///
    /// The errors are those of [`render`](Self::render). [`Samples::new`] has checked the
    /// data, so none occurs.
    pub fn render_samples(
        &mut self,
        samples: &Samples<'_>,
        output: &mut [f32],
    ) -> Result<(), DecodeError> {
        let result = self.render(samples.data, output);
        let blocks = samples.data.len() / BLOCK_BYTES;
        self.playback
            .silence_after_last(blocks, samples.last, output);
        result
    }

    /// Returns whether the last of `samples` lies before the next frame, so that
    /// [`render_samples`](Self::render_samples) gives only silence from now on.
    ///
    /// The result holds after a call to that function with the same `samples`. The function
    /// is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::decoder::{Decoder, Samples, Speed};
    ///
    /// let samples = Samples::new(&[0; 256], 3)?;
    /// let mut decoder = Decoder::new(Speed::new(1.0)?);
    /// decoder.render_samples(&samples, &mut [0.0; 2])?;
    /// assert!(!decoder.has_played(&samples));
    /// decoder.render_samples(&samples, &mut [0.0; 1])?;
    /// assert!(decoder.has_played(&samples));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn has_played(&self, samples: &Samples<'_>) -> bool {
        let blocks = samples.data.len() / BLOCK_BYTES;
        let whole = self.playback.whole_samples_behind(blocks, samples.last);
        whole > 0 || whole == 0 && self.playback.fraction() > 0
    }
}

/// Returns the positions that a decoder moves ahead for each frame.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a speed is positive and at most 4, so the product is at most 2 to the power of 26"
)]
pub(crate) fn step(speed: Speed) -> u32 {
    (speed.value() * ONE_AS_F32) as u32
}

/// Divides `value` by `divisor`, which is above 0, and returns the remainder too.
///
/// If the compiler knows a divisor, it can multiply by the inverse instead, with a result
/// of 64 bits. Such a multiplication can fail on the chip, so the divisor is hidden.
pub(crate) fn divide(value: usize, divisor: usize) -> (usize, usize) {
    let divisor = black_box(divisor).max(1);
    let quotient = value / divisor;
    (quotient, value - quotient * divisor)
}

/// Returns the block of a sample, in either format, and its place in there.
#[expect(
    clippy::cast_possible_truncation,
    reason = "neither result is larger than the sample, which has 32 bits"
)]
pub(crate) fn block_of(sample: u32) -> (u32, u32) {
    let (block, place) = divide(sample as usize, BLOCK_SAMPLES as usize);
    (block as u32, place as u32)
}

/// Checks `count` samples in blocks of `BYTES` bytes, in either format, and returns the
/// place of the last one in the last block.
pub(crate) fn check<const BYTES: usize>(data: &[u8], count: u32) -> Result<u16, DecodeError> {
    let (mut rest, mut blocks) = (data, 0_u32);
    let mut has_valid_steps = true;
    while let Some((block, others)) = rest.split_first_chunk::<BYTES>() {
        let step_index = block.get(2).copied().unwrap_or_default();
        has_valid_steps &= u32::from(step_index) <= LAST_STEP_INDEX;
        (rest, blocks) = (others, blocks.saturating_add(1));
    }
    if !rest.is_empty() {
        return Err(DecodeError::Truncated);
    }
    if !has_valid_steps {
        return Err(DecodeError::StepIndex);
    }
    let (last_block, last) = block_of(count.saturating_sub(1));
    let Ok(last) = u16::try_from(last) else {
        return Err(DecodeError::Count);
    };
    let needed = if count == 0 { 0 } else { last_block + 1 };
    if blocks != needed {
        return Err(DecodeError::Count);
    }
    Ok(last)
}

/// Checked samples of a recording, which can end anywhere in their last block.
///
/// # Examples
///
/// ```
/// use vave_dsp::decoder::{Decoder, Samples, Speed};
///
/// let mut data = [0; 256];
/// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
/// let samples = Samples::new(&data, 2)?;
///
/// let mut output = [1.0; 4];
/// Decoder::new(Speed::new(1.0)?).render_samples(&samples, &mut output)?;
/// assert_eq!(output, [0.25, 0.25, 0.0, 0.0]);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Samples<'a> {
    data: &'a [u8],
    /// The place of the last sample in the last block.
    last: u16,
}

impl<'a> Samples<'a> {
    /// Checks `data`, which holds `count` samples in whole blocks.
    ///
    /// The last block can hold more samples, which are not played. The function reads
    /// every block, so its time grows with the length of `data`, and it is not for the
    /// audio path.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of 256.
    /// - [`DecodeError::StepIndex`] when the header of a block holds an index above 88.
    /// - [`DecodeError::Count`] when the last of `count` samples does not lie in the last
    ///   block. No data holds no samples.
    pub fn new(data: &'a [u8], count: u32) -> Result<Self, DecodeError> {
        let last = check::<BLOCK_BYTES>(data, count)?;
        Ok(Self { data, last })
    }
}

/// Returns the sample after `sample`, and the place in [`MOVES`] for the code that
/// follows. `code` has 4 bits, and `moves` is its place.
#[inline]
pub(crate) fn follow(sample: i32, moves: u32, code: u32) -> (i32, u32) {
    let place = moves as usize + (code & 7) as usize;
    let entry = MOVES[place % MOVES.len()];
    let distance = (entry >> 16).cast_signed();
    let sign = (code << 28).cast_signed() >> 31;
    let next = sample + ((distance ^ sign) - sign);
    (next.clamp(i16::MIN.into(), i16::MAX.into()), entry & 0xffff)
}
