use core::ops::RangeInclusive;

use crate::Error;

const RATES: RangeInclusive<u32> = 8_000..=192_000;
const PCM: u16 = 1;
const EXTENSIBLE: u16 = 0xfffe;

/// The sum of the channels of a WAV file, from -1 to 1.
#[derive(Clone, Debug)]
pub struct Recording {
    samples: Vec<f64>,
    rate: u32,
}

struct Layout {
    channels: u16,
    rate: u32,
    sample_bytes: u16,
}

impl Recording {
    /// Reads a WAV file with one or two channels of 16 or 24 bits, at 8 to 192 kHz.
    ///
    /// Two channels are summed and halved, so the sum never clips.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Wav`] for any other content. A chunk that is longer than the
    /// file is refused and never read in part.
    pub fn from_wav(file: &[u8]) -> Result<Self, Error> {
        let Some((b"RIFF", rest)) = file.split_first_chunk() else {
            return Err(Error::Wav("it does not start with RIFF"));
        };
        let Some((b"WAVE", mut rest)) = rest.get(4..).and_then(<[u8]>::split_first_chunk) else {
            return Err(Error::Wav("its form is not WAVE"));
        };
        let mut layout = None;
        while let Some((name, after_name)) = rest.split_first_chunk::<4>() {
            let (length, after_length) = after_name
                .split_first_chunk()
                .ok_or(Error::Wav("a chunk has no length"))?;
            let length = usize::try_from(u32::from_le_bytes(*length)).unwrap_or(usize::MAX);
            let (chunk, after) = after_length
                .split_at_checked(length)
                .ok_or(Error::Wav("a chunk is longer than the file"))?;
            match name {
                b"fmt " => layout = Some(Layout::read(chunk)?),
                b"data" => {
                    let layout: Layout =
                        layout.ok_or(Error::Wav("the samples come before their format"))?;
                    return layout.sum(chunk);
                }
                _ => {}
            }
            rest = after.get(length % 2..).unwrap_or_default();
        }
        Err(Error::Wav("it holds no samples"))
    }

    /// Returns the samples.
    #[must_use]
    pub fn samples(&self) -> &[f64] {
        &self.samples
    }

    /// Returns the number of samples in each second.
    #[must_use]
    pub const fn rate(&self) -> u32 {
        self.rate
    }
}

impl Layout {
    fn read(chunk: &[u8]) -> Result<Self, Error> {
        let word = |place: usize| {
            let bytes = chunk.get(place..)?.first_chunk()?;
            Some(u16::from_le_bytes(*bytes))
        };
        let fields = || {
            let rate = u32::from(word(4)?) | (u32::from(word(6)?) << 16);
            Some((word(0)?, word(2)?, rate, word(12)?, word(14)?))
        };
        let (kind, channels, rate, frame_bytes, bits) =
            fields().ok_or(Error::Wav("its format is too short"))?;
        let kind = if kind == EXTENSIBLE {
            word(24)
        } else {
            Some(kind)
        };
        if kind != Some(PCM) || !matches!(bits, 16 | 24) {
            return Err(Error::Wav("its samples are not integers of 16 or 24 bits"));
        }
        if !matches!(channels, 1 | 2) {
            return Err(Error::Wav("it does not have one or two channels"));
        }
        if !RATES.contains(&rate) {
            return Err(Error::Wav("its sample rate is outside 8 to 192 kHz"));
        }
        let sample_bytes = bits / 8;
        if frame_bytes != channels * sample_bytes {
            return Err(Error::Wav("its frames have a wrong length"));
        }
        Ok(Self {
            channels,
            rate,
            sample_bytes,
        })
    }

    fn sum(&self, chunk: &[u8]) -> Result<Recording, Error> {
        let sample_bytes = usize::from(self.sample_bytes);
        let frames = chunk.chunks_exact(usize::from(self.channels) * sample_bytes);
        if !frames.remainder().is_empty() {
            return Err(Error::Wav("its last frame is not complete"));
        }
        let samples = frames.map(|frame| {
            let sum: f64 = frame.chunks_exact(sample_bytes).map(value).sum();
            sum / f64::from(self.channels)
        });
        Ok(Recording {
            samples: samples.collect(),
            rate: self.rate,
        })
    }
}

/// Returns a little-endian sample of 2 or 3 bytes, from -1 to 1.
fn value(bytes: &[u8]) -> f64 {
    let bits = bytes
        .iter()
        .fold(0, |bits, byte| (bits >> 8) | (u32::from(*byte) << 24));
    f64::from(bits.cast_signed()) / f64::from(1_u32 << 31)
}
