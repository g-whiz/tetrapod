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
/// reader.move_to(600);
/// let mut output = [0.0; 32];
/// for _ in 0..Reader::FADE_FRAMES / output.len() {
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
    /// How loud the new place is, from 0 to 1.
    share: f32,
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
    /// The frames over which the sound of one place fades into that of the next one.
    pub const FADE_FRAMES: usize = 128;

    /// Goes on at `sample`, while the sound of the old place fades out at its last speed. If
    /// the reader still moves, the place before the old one is cut off.
    ///
    /// The function is safe to call in the audio path.
    pub fn move_to(&mut self, sample: u32) {
        self.left = Some(Left {
            decoder: self.decoder.clone(),
            share: 0.0,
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
        #[expect(
            clippy::cast_precision_loss,
            reason = "a float holds the length exactly"
        )]
        const STEP: f32 = 1.0 / Reader::FADE_FRAMES as f32;
        let mut old = [0.0; TICK];
        let old = old.get_mut(..output.len().min(TICK)).unwrap_or_default();
        recording.render_three_bit(&mut self.decoder, old)?;
        let mut share = self.share;
        for (output, old) in output.iter_mut().zip(old) {
            share += STEP;
            *output = *old + (*output - *old) * share;
        }
        self.share = share;
        Ok(share < 1.0)
    }
}
