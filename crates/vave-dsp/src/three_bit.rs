//! A decoder that plays samples of 3 bits at any speed.
//!
//! The format takes three quarters of the space of the 4-bit one in [`decoder`]. A block
//! has 192 bytes and holds 505 samples of one channel, as many as a 4-bit block. It starts
//! with the first sample in 16 bits and the index of the step size in 8. Then 63 groups of 3
//! bytes follow, each with 8 codes, of which the first one is in the lowest bits.
//!
//! A code of 3 bits is one of 4 bits whose lowest bit is left out and counts as 0. The
//! step sizes and what a code does to them are therefore those of the 4-bit format, and
//! both decoders share one table.

use crate::{
    decoder::{self, BLOCK_SAMPLES as SAMPLES_PER_BLOCK, DecodeError, Speed, check, divide, step},
    playback::{ONE_AS_F32, Playback},
};

/// The number of samples in a block.
pub const BLOCK_SAMPLES: usize = SAMPLES_PER_BLOCK as usize;

/// Returns the block of a sample and the place of the sample in there, both counted from 0.
///
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::three_bit::block_of;
///
/// assert_eq!(block_of(504), (0, 504));
/// assert_eq!(block_of(505), (1, 0));
/// ```
#[must_use]
pub fn block_of(sample: u32) -> (u32, u32) {
    decoder::block_of(sample)
}

/// The number of bytes in a block.
pub const BLOCK_BYTES: usize = 192;

/// Returns a group of 8 codes as bytes. Each code has 4 bits, of which the lowest one is
/// left out.
///
/// # Examples
///
/// ```
/// use vave_dsp::three_bit::pack;
///
/// assert_eq!(pack([0b0010, 0b1110, 0, 0, 0, 0, 0, 0]), [0b11_1001, 0, 0]);
/// ```
#[must_use]
pub fn pack(codes: [u8; 8]) -> [u8; 3] {
    let codes = codes.into_iter().rev();
    let group = codes.fold(0, |group, code| (group << 3) | u32::from(code >> 1 & 7));
    let [low, middle, high, _] = group.to_le_bytes();
    [low, middle, high]
}

type Player = Playback<BLOCK_BYTES, 3>;

/// A voice that plays one recording of 3-bit samples.
///
/// It works like the [4-bit one](crate::decoder::Decoder): it stores its place in the
/// recording and never the data, so each call to [`render`](Self::render) gets the same
/// data again.
///
/// # Examples
///
/// ```
/// use vave_dsp::{decoder::Speed, three_bit::Decoder};
///
/// let mut data = [0; 384];
/// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
/// data[192..194].copy_from_slice(&(-8192_i16).to_le_bytes());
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
    playback: Player,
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
    /// Sample `n` lies in block `n / 505`, which starts at byte `n / 505 * 192`. A caller
    /// that lends only the data from that byte on starts at sample `n % 505` instead.
    ///
    /// A block can only be decoded from its start, and the interpolation also reads the
    /// three samples before `sample`. The next call to [`render`](Self::render) therefore
    /// also decodes up to 507 samples that lie before `sample`. A place after the end of
    /// the data gives silence. The function is safe to call in the audio path.
    pub fn start_at(&mut self, sample: u32) {
        self.playback.start_at(sample);
    }

    /// Replaces `output` with the next samples of `data`.
    ///
    /// `data` consists of whole blocks and is the same in each call. Between two samples
    /// the decoder interpolates like [the other one](crate::decoder::Decoder::render), which
    /// can give values up to 2.
    /// After the last sample it gives silence. No content of `data` can make it panic. The
    /// function is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// The part of `output` that could not be decoded is silent, and each further call
    /// returns the same error until the decoder starts elsewhere.
    ///
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of 192.
    ///   Nothing is decoded then.
    /// - [`DecodeError::StepIndex`] when playback reaches a block whose header holds an
    ///   index above 88.
    pub fn render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError> {
        if divide(data.len(), BLOCK_BYTES).1 != 0 {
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
        self.playback
            .silence_after_last(samples.blocks(), samples.last, output);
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
    /// use vave_dsp::{
    ///     decoder::Speed,
    ///     three_bit::{Decoder, Samples},
    /// };
    ///
    /// let samples = Samples::new(&[0; 192], 3)?;
    /// let mut decoder = Decoder::new(Speed::new(1.0)?);
    /// decoder.render_samples(&samples, &mut [0.0; 2])?;
    /// assert!(!decoder.has_played(&samples));
    /// decoder.render_samples(&samples, &mut [0.0; 1])?;
    /// assert!(decoder.has_played(&samples));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn has_played(&self, samples: &Samples<'_>) -> bool {
        let whole = self.whole_samples_behind(samples);
        whole > 0 || whole == 0 && self.playback.fraction() > 0
    }

    fn whole_samples_behind(&self, samples: &Samples<'_>) -> i32 {
        self.playback
            .whole_samples_behind(samples.blocks(), samples.last)
    }

    /// Returns how many samples lie between the next frame and the last of `samples`, with a
    /// fraction, or a negative number after the last one.
    ///
    /// The result is exact to a thousandth of a sample within 8,000 samples of the end. The
    /// function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::{
    ///     decoder::Speed,
    ///     three_bit::{Decoder, Samples},
    /// };
    ///
    /// let samples = Samples::new(&[0; 192], 101)?;
    /// let mut decoder = Decoder::new(Speed::new(1.5)?);
    /// assert_eq!(decoder.samples_left(&samples), 100.0);
    /// decoder.render_samples(&samples, &mut [0.0; 5])?;
    /// assert_eq!(decoder.samples_left(&samples), 92.5);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "rounding far from the end changes nothing"
    )]
    pub fn samples_left(&self, samples: &Samples<'_>) -> f32 {
        let whole = self.whole_samples_behind(samples);
        -(whole as f32) - self.playback.fraction() as f32 / ONE_AS_F32
    }
}

/// Checked samples of a recording, which can end anywhere in their last block.
///
/// The type works like the [4-bit one](crate::decoder::Samples).
///
/// # Examples
///
/// ```
/// use vave_dsp::{
///     decoder::Speed,
///     three_bit::{Decoder, Samples},
/// };
///
/// let mut data = [0; 192];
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
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of 192.
    /// - [`DecodeError::StepIndex`] when the header of a block holds an index above 88.
    /// - [`DecodeError::Count`] when the last of `count` samples does not lie in the last
    ///   block. No data holds no samples.
    pub fn new(data: &'a [u8], count: u32) -> Result<Self, DecodeError> {
        let last = check::<BLOCK_BYTES>(data, count)?;
        Ok(Self { data, last })
    }

    /// Returns the first `count` of the samples, or all of them if there are fewer.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::three_bit::{BLOCK_SAMPLES, Samples};
    ///
    /// let samples = Samples::new(&[0; 384], 600)?.first(3);
    /// assert_eq!(samples.decode_block(0, &mut [0; BLOCK_SAMPLES]), 3);
    /// assert_eq!(samples.decode_block(1, &mut [0; BLOCK_SAMPLES]), 0);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a place in a block is below 505"
    )]
    pub fn first(&self, count: u32) -> Self {
        let Some(last) = count.checked_sub(1) else {
            return Self { data: &[], last: 0 };
        };
        let (block, last) = block_of(last);
        let blocks = self.blocks();
        let (block, last) = (block as usize, last as u16);
        if block >= blocks || (block + 1 == blocks && last >= self.last) {
            return *self;
        }
        let data = self.data.get(..(block + 1) * BLOCK_BYTES);
        Self {
            data: data.unwrap_or_default(),
            last,
        }
    }

    /// Writes the samples of a block to the start of `output`, and returns their number.
    ///
    /// Blocks count from 0. Each one but the last has [`BLOCK_SAMPLES`] samples, and one
    /// after the last has none. The function is meant for a picture of the samples. It
    /// decodes a whole block at once, which costs less than a [`Decoder`].
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::three_bit::{BLOCK_SAMPLES, Samples};
    ///
    /// let mut data = [0; 192];
    /// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
    /// let samples = Samples::new(&data, 2)?;
    ///
    /// let mut output = [0; BLOCK_SAMPLES];
    /// assert_eq!(samples.decode_block(0, &mut output), 2);
    /// assert_eq!(output[..2], [8192, 8192]);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub fn decode_block(&self, block: u32, output: &mut [i16; BLOCK_SAMPLES]) -> usize {
        let blocks = self.blocks();
        let is_present = usize::try_from(block).is_ok_and(|block| block < blocks);
        if !is_present || Player::decode_block(self.data, block, output).is_none() {
            0
        } else if block as usize + 1 == blocks {
            usize::from(self.last) + 1
        } else {
            BLOCK_SAMPLES
        }
    }

    fn blocks(&self) -> usize {
        divide(self.data.len(), BLOCK_BYTES).0
    }
}
