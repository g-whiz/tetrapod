use vave_dsp::decoder::{DecodeError, Decoder, Samples};

/// The reason why a recording was rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingError {
    /// The compressed samples are damaged.
    Data(DecodeError),
    /// The recording has no samples, or its data does not end with the block of the last
    /// one.
    Samples,
    /// The sample rate is not a finite number above 0.
    SampleRate,
    /// The number of beats is not a finite number above 0.
    Beats,
}

impl core::fmt::Display for RecordingError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Data(_) => "damaged samples",
            Self::Samples => "wrong number of samples",
            Self::SampleRate => "invalid sample rate",
            Self::Beats => "invalid number of beats",
        })
    }
}

impl core::error::Error for RecordingError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Data(error) => Some(error),
            Self::Samples | Self::SampleRate | Self::Beats => None,
        }
    }
}

/// Compressed samples of one channel for a break or a drum hit, in the format of
/// [`Decoder`].
///
/// The data can only be played through [`render`](Self::render), which stops at the end
/// of the recording.
///
/// # Examples
///
/// ```
/// use vave_engine::{Recording, RecordingError};
///
/// let data = [0; 512];
/// let recording = Recording::new(&data, 44_100.0, 1000, 4.0)?;
/// assert_eq!(recording.samples(), 1000);
/// assert_eq!(
///     Recording::new(&data, 44_100.0, 1011, 4.0).err(),
///     Some(RecordingError::Samples)
/// );
/// # Ok::<(), RecordingError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Recording<'a> {
    checked: Samples<'a>,
    sample_rate: f32,
    samples: u32,
    beats: f32,
}

impl<'a> Recording<'a> {
    /// Checks a recording of `samples` samples that lasts `beats` quarter notes.
    ///
    /// `sample_rate` is in hertz. Only the last block of `data` can hold more samples than
    /// the recording has, and those are not played. The function reads every block, so it belongs to the loading of
    /// samples and not to the audio path.
    ///
    /// # Errors
    ///
    /// Returns the first fault that it finds.
    pub fn new(
        data: &'a [u8],
        sample_rate: f32,
        samples: u32,
        beats: f32,
    ) -> Result<Self, RecordingError> {
        let checked = Samples::new(data, samples).map_err(|error| match error {
            DecodeError::Count => RecordingError::Samples,
            error => RecordingError::Data(error),
        })?;
        if samples == 0 {
            return Err(RecordingError::Samples);
        }
        let is_valid = |number: f32| number > 0.0 && number.is_finite();
        if !is_valid(sample_rate) {
            return Err(RecordingError::SampleRate);
        }
        if !is_valid(beats) {
            return Err(RecordingError::Beats);
        }
        Ok(Self {
            checked,
            sample_rate,
            samples,
            beats,
        })
    }

    /// Replaces `output` with the next samples of `decoder`, from -1 to 1.
    ///
    /// After the last sample of the recording it gives silence. The function is safe to
    /// call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::decoder::{Decoder, Speed};
    /// use vave_engine::Recording;
    ///
    /// let mut data = [0; 256];
    /// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
    /// let recording = Recording::new(&data, 44_100.0, 3, 1.0)?;
    ///
    /// let mut output = [1.0; 4];
    /// recording.render(&mut Decoder::new(Speed::new(1.0)?), &mut output)?;
    /// assert_eq!(output, [0.25, 0.25, 0.25, 0.0]);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// The errors are those of [`Decoder::render_samples`].
    pub fn render(&self, decoder: &mut Decoder, output: &mut [f32]) -> Result<(), DecodeError> {
        decoder.render_samples(&self.checked, output)
    }

    /// Returns the number of samples in each second, in hertz.
    #[must_use]
    pub const fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Returns the number of samples.
    #[must_use]
    pub const fn samples(&self) -> u32 {
        self.samples
    }

    /// Returns the length in quarter notes at the original tempo.
    #[must_use]
    pub const fn beats(&self) -> f32 {
        self.beats
    }
}
