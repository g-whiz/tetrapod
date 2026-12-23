use vave_dsp::decoder::{self, DecodeError};

/// The reason why a recording was rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingError {
    /// The compressed samples are damaged.
    Data(DecodeError),
    /// The recording has no samples, or fewer than it states.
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
/// [`Decoder`](vave_dsp::decoder::Decoder).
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
    data: &'a [u8],
    sample_rate: f32,
    samples: u32,
    beats: f32,
}

impl<'a> Recording<'a> {
    /// Checks a recording of `samples` samples that lasts `beats` quarter notes.
    ///
    /// `sample_rate` is in hertz. The last block of `data` can hold more samples than the
    /// recording has. The function reads every block, so it belongs to the loading of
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
        let stored = decoder::check(data).map_err(RecordingError::Data)?;
        if samples == 0 || samples > stored {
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
            data,
            sample_rate,
            samples,
            beats,
        })
    }

    /// Returns the compressed samples.
    #[must_use]
    pub const fn data(&self) -> &'a [u8] {
        self.data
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
