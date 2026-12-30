use vave_dsp::{TICK_FRAMES, three_bit::Decoder};

use crate::{Recording, RecordingError};

const TICK: usize = TICK_FRAMES as usize;

/// What reads a recording for a chop, in one place or, while it moves to another one, in two.
///
/// # Examples
///
/// ```
/// use vave_dsp::{decoder::Speed, three_bit::Decoder};
/// use vave_engine::{Recording, SampleFormat, voices::Reader};
///
/// let mut data = [0; 384];
/// data[192..194].copy_from_slice(&16_384_i16.to_le_bytes());
/// let recording = Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 1010, 1)?;
///
/// let mut reader = Reader::from(Decoder::new(Speed::new(1.0)?));
/// reader.move_to(600, 128);
/// let mut output = [0.0; 32];
/// for _ in 0..4 {
///     assert!(reader.is_moving());
///     reader.render(&recording, &mut output)?;
/// }
/// assert!(!reader.is_moving());
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Reader {
    decoder: Decoder,
    left: Option<Left>,
}

/// The place that the reader leaves.
#[derive(Clone, Debug)]
struct Left {
    decoder: Decoder,
    /// The frames that it still sounds, and how much louder the new place gets in each.
    frames: u16,
    step: f32,
}

impl From<Decoder> for Reader {
    fn from(decoder: Decoder) -> Self {
        Self {
            decoder,
            left: None,
        }
    }
}

impl Reader {
    /// The most frames over which the sound of one place fades into that of the next one.
    pub const FADE_FRAMES: u16 = 128;

    /// Goes on at `sample`, while the sound of the old place fades out at its last speed.
    ///
    /// The fade lasts `frames`, rounded down to ticks, but at least a tick and at most
    /// [`FADE_FRAMES`](Self::FADE_FRAMES). If the reader still moves, the place before the old one
    /// is cut off.
    ///
    /// The function is safe to call in the audio path.
    pub fn move_to(&mut self, sample: u32, frames: u16) {
        let ticks = frames / TICK_FRAMES * TICK_FRAMES;
        let frames = ticks.clamp(TICK_FRAMES, Self::FADE_FRAMES);
        self.left = Some(Left {
            decoder: self.decoder.clone(),
            frames,
            step: 1.0 / f32::from(frames),
        });
        self.decoder.start_at(sample);
    }

    /// Returns whether the old place still sounds.
    #[must_use]
    pub const fn is_moving(&self) -> bool {
        self.left.is_some()
    }

    /// Returns the decoder at the new place.
    #[must_use]
    pub const fn decoder(&self) -> &Decoder {
        &self.decoder
    }

    /// Returns the decoder at the new place, for a change of its speed.
    pub const fn decoder_mut(&mut self) -> &mut Decoder {
        &mut self.decoder
    }

    /// Replaces `output` with the next frames, of which only the first 32 can hold the old
    /// place. The function is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// The errors are those of [`Recording::render_three_bit`].
    pub fn render(
        &mut self,
        recording: &Recording<'_>,
        output: &mut [f32],
    ) -> Result<(), RecordingError> {
        recording.render_three_bit(&mut self.decoder, output)?;
        if let Some(left) = &mut self.left
            && !left.fade(recording, output)?
        {
            self.left = None;
        }
        Ok(())
    }
}

impl Left {
    /// Mixes the old place in and returns whether it still sounds.
    #[inline(never)]
    fn fade(
        &mut self,
        recording: &Recording<'_>,
        output: &mut [f32],
    ) -> Result<bool, RecordingError> {
        let mut old = [0.0; TICK];
        let old = old.get_mut(..output.len().min(TICK)).unwrap_or_default();
        recording.render_three_bit(&mut self.decoder, old)?;
        let mut share = 1.0 - f32::from(self.frames) * self.step;
        let frames = usize::from(self.frames);
        for (output, old) in output.iter_mut().zip(old.iter()).take(frames) {
            share += self.step;
            *output = *old + (*output - *old) * share;
        }
        let played = u16::try_from(old.len()).unwrap_or(u16::MAX);
        self.frames = self.frames.saturating_sub(played);
        Ok(self.frames > 0)
    }
}
