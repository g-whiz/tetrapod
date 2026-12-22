use core::{error::Error, f64::consts::TAU, fmt};

const FRAME_RATE: f64 = 24_000_000.0 / 544.0;
const FULL_SCALE: f64 = 32_768.0;

const FREQUENCY_HZ: f64 = 1000.0;
const FREQUENCY_TOLERANCE_HZ: f64 = 0.01;
const LEVEL_DBFS: f64 = -40.0;
const LEVEL_TOLERANCE_DB: f64 = 0.01;
const OFFSET_LIMIT: f64 = 1.0;
const RESIDUAL_LIMIT: f64 = 0.5;

const BLOCK_FRAMES: usize = 256;

/// The number of silent frames at the start of a recording, about 17 ms.
///
/// The output plays three blocks before the tone: the two buffers that the board
/// support crate fills with silence, and the silent block that the firmware
/// hands over first.
pub const SILENT_FRAMES: usize = 3 * BLOCK_FRAMES;

/// The number of frames after [`SILENT_FRAMES`] that hold the tone, about 1 s.
pub const TONE_FRAMES: usize = 44_118;

/// The sine that fits one channel best.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    /// The frequency in hertz.
    pub frequency_hz: f64,
    /// The peak level in decibels relative to full scale.
    pub level_dbfs: f64,
    /// The mean of the samples, in steps of a 16-bit sample.
    pub offset: f64,
    /// The root mean square of what the sine leaves over, in steps of a 16-bit
    /// sample.
    pub residual: f64,
}

impl fmt::Display for Tone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:.4} Hz, {:.4} dBFS, offset {:.3}, residual {:.3}",
            self.frequency_hz, self.level_dbfs, self.offset, self.residual
        )
    }
}

/// The reason why a recording is not the expected tone.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToneError {
    /// The recording is shorter than [`SILENT_FRAMES`] and [`TONE_FRAMES`]
    /// together.
    TooShort {
        /// The number of frames in the recording.
        frames: usize,
    },
    /// A sample is not zero before the tone starts.
    NotMuted {
        /// The position of the first such frame.
        frame: usize,
    },
    /// A channel holds no oscillation.
    Silent {
        /// The channel, where 0 is the left one.
        channel: usize,
    },
    /// The frequency of a channel is outside the limits.
    Frequency {
        /// The channel, where 0 is the left one.
        channel: usize,
        /// What was measured.
        tone: Tone,
    },
    /// The level of a channel is outside the limits.
    Level {
        /// The channel, where 0 is the left one.
        channel: usize,
        /// What was measured.
        tone: Tone,
    },
    /// The mean of a channel is too far from zero.
    Offset {
        /// The channel, where 0 is the left one.
        channel: usize,
        /// What was measured.
        tone: Tone,
    },
    /// A channel holds noise, distortion, or a gap.
    Residual {
        /// The channel, where 0 is the left one.
        channel: usize,
        /// What was measured.
        tone: Tone,
    },
}

impl fmt::Display for ToneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { frames } => write!(f, "only {frames} frames were recorded"),
            Self::NotMuted { frame } => write!(f, "the start is not silent at frame {frame}"),
            Self::Silent { channel } => write!(f, "channel {channel} is silent"),
            Self::Frequency { channel, tone } => {
                write!(f, "wrong frequency on channel {channel}: {tone}")
            }
            Self::Level { channel, tone } => write!(f, "wrong level on channel {channel}: {tone}"),
            Self::Offset { channel, tone } => {
                write!(f, "wrong offset on channel {channel}: {tone}")
            }
            Self::Residual { channel, tone } => {
                write!(f, "wrong waveform on channel {channel}: {tone}")
            }
        }
    }
}

impl Error for ToneError {}

/// Checks that both channels of `frames` are silent for [`SILENT_FRAMES`] and
/// then hold a steady sine of 1,000 Hz with a peak of -40 dB relative to full
/// scale.
///
/// The frames are taken at the nominal rate of the FM-1, about 44,117.647 Hz.
/// The frequency may be off by 0.01 Hz and the level by 0.01 dB. The offset may
/// reach 1 step of a 16-bit sample, and the residual 0.5 steps.
///
/// # Errors
///
/// Returns the [`ToneError`] of the first limit that a channel exceeds. The
/// residual is judged first, because the other figures of a signal that is no
/// sine mean nothing.
pub fn check_tone(frames: &[[i16; 2]]) -> Result<[Tone; 2], ToneError> {
    let (Some(start), Some(tone)) = (
        frames.get(..SILENT_FRAMES),
        frames.get(SILENT_FRAMES..SILENT_FRAMES + TONE_FRAMES),
    ) else {
        return Err(ToneError::TooShort {
            frames: frames.len(),
        });
    };
    if let Some(frame) = start.iter().position(|frame| *frame != [0; 2]) {
        return Err(ToneError::NotMuted { frame });
    }
    Ok([check_channel(tone, 0)?, check_channel(tone, 1)?])
}

fn check_channel(frames: &[[i16; 2]], channel: usize) -> Result<Tone, ToneError> {
    let samples: Vec<f64> = frames
        .iter()
        .map(|frame| f64::from(frame[channel]))
        .collect();
    let tone = measure(&samples).ok_or(ToneError::Silent { channel })?;
    if tone.residual > RESIDUAL_LIMIT {
        Err(ToneError::Residual { channel, tone })
    } else if (tone.frequency_hz - FREQUENCY_HZ).abs() > FREQUENCY_TOLERANCE_HZ {
        Err(ToneError::Frequency { channel, tone })
    } else if (tone.level_dbfs - LEVEL_DBFS).abs() > LEVEL_TOLERANCE_DB {
        Err(ToneError::Level { channel, tone })
    } else if tone.offset.abs() > OFFSET_LIMIT {
        Err(ToneError::Offset { channel, tone })
    } else {
        Ok(tone)
    }
}

/// Measures the sine in `samples`, or returns nothing when nothing oscillates.
///
/// The phase of a fit is relative to the start of its samples. Fits of both
/// halves at the estimated rate therefore differ by the phase that the estimate
/// predicts for one half, plus the error of the estimate.
fn measure(samples: &[f64]) -> Option<Tone> {
    let estimate = crossing_rate(samples)?;
    let (early, late) = samples.split_at(samples.len() / 2);
    let drift = Sine::fit(late, estimate).phase - Sine::fit(early, estimate).phase;
    let half = count(early.len());
    let error = (drift - TAU * estimate * half + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
    let rate = estimate + error / (TAU * half);
    let sine = Sine::fit(samples, rate);
    Some(Tone {
        frequency_hz: rate * FRAME_RATE,
        level_dbfs: 20.0 * (sine.amplitude / FULL_SCALE).log10(),
        offset: sine.offset,
        residual: sine.residual,
    })
}

/// Estimates the cycles per sample from the first and the last rising crossing
/// of the mean.
fn crossing_rate(samples: &[f64]) -> Option<f64> {
    let mean = samples.iter().sum::<f64>() / count(samples.len());
    let mut crossings = samples
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair[0] < mean && pair[1] >= mean)
        .map(|(index, pair)| count(index) + (mean - pair[0]) / (pair[1] - pair[0]));
    let first = crossings.next()?;
    let (cycles, last) = crossings.enumerate().last()?;
    Some(count(cycles + 1) / (last - first))
}

struct Sine {
    amplitude: f64,
    phase: f64,
    offset: f64,
    residual: f64,
}

impl Sine {
    /// Fits a sine of `rate` cycles per sample and a constant by least squares.
    fn fit(samples: &[f64], rate: f64) -> Self {
        let basis = |index: usize| {
            let (sin, cos) = (TAU * rate * count(index)).sin_cos();
            [sin, cos, 1.0]
        };
        let mut system = [[0.0; 4]; 3];
        for (index, sample) in samples.iter().enumerate() {
            let terms = basis(index);
            for (row, term) in system.iter_mut().zip(terms) {
                for (cell, other) in row.iter_mut().zip([terms[0], terms[1], terms[2], *sample]) {
                    *cell += term * other;
                }
            }
        }
        let [sin, cos, offset] = solve(system);
        let squares: f64 = samples
            .iter()
            .enumerate()
            .map(|(index, sample)| {
                let terms = basis(index);
                (sample - sin * terms[0] - cos * terms[1] - offset).powi(2)
            })
            .sum();
        Self {
            amplitude: sin.hypot(cos),
            phase: cos.atan2(sin),
            offset,
            residual: (squares / count(samples.len())).sqrt(),
        }
    }
}

/// Solves three linear equations by elimination. The matrix of a least-squares
/// fit is positive definite, so no pivot is needed.
fn solve(mut system: [[f64; 4]; 3]) -> [f64; 3] {
    for column in 0..3 {
        let pivot = system[column].map(|cell| cell / system[column][column]);
        for row in &mut system {
            let factor = row[column];
            for (cell, scaled) in row.iter_mut().zip(pivot) {
                *cell -= factor * scaled;
            }
        }
        system[column] = pivot;
    }
    system.map(|row| row[3])
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a recording has far fewer than 2 to the power of 53 samples"
)]
fn count(samples: usize) -> f64 {
    samples as f64
}
