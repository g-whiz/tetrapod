//! Computes the breaks that the sampler plays, so that no recording is needed.

use vave_dsp::{TICK_FRAMES, decoder::STEP_SIZES, three_bit::BLOCK_SAMPLES};
use vave_engine::{Recording, RecordingError, SampleFormat, TickBuffer};

use crate::drums::{BREAK, BREAK_DRY, Hit, Recipe};

/// The number of computed breaks.
pub(crate) const COUNT: usize = 2;
const BARS: u8 = 2;
/// Half the rate of the output.
const SAMPLE_RATE: f32 = 22_050.0;
/// The length of 8 quarter notes at 165 BPM.
const SAMPLES: u32 = 64_145;
const STEPS: u32 = 32;

const BLOCK_BYTES: usize = 192;
const BLOCKS: usize = (SAMPLES as usize).div_ceil(BLOCK_SAMPLES);
/// The data of a break in 3 bits for each sample.
pub(crate) type Data = [u8; BLOCKS * BLOCK_BYTES];
#[expect(
    clippy::large_const_arrays,
    reason = "it only fills the cells of a static, where a second static would take twice the memory"
)]
pub(crate) const EMPTY: Data = [0; BLOCKS * BLOCK_BYTES];

/// The samples that a control tick gives at half the rate.
const TICK_SAMPLES: u32 = TICK_FRAMES as u32 / 2;

/// The hits of a break, one row of 32 sixteenths for each, as levels from 1 to 9.
type Rows = [&'static str; 4];

/// The hits of a break, and what they play.
type Pattern = (Rows, &'static [Recipe; 4]);

pub(crate) const PATTERNS: [Pattern; COUNT] = [
    (
        [
            "9.8.......88....9.8.......8.....",
            "....9..3.4..9..3....9..3.4....9.",
            "7.5.7.5.7.5.7.5.7.5.7.5.7.5.7.5.",
            ".......4.4.....4.......4.4..3...",
        ],
        &BREAK,
    ),
    (
        [
            "9.....9...8.....9..8..8...9.....",
            "....9.......9.......9..4....9.43",
            "8.6484648.6484648.6484648.648464",
            "......3..3....3.......3..3....3.",
        ],
        &BREAK_DRY,
    ),
];

/// Fills `data` with a break and returns it as a recording.
pub(crate) fn compute(
    (rows, recipes): &Pattern,
    data: &'static mut Data,
    line: &mut Line,
) -> Result<Recording<'static>, RecordingError> {
    let mut seeds = 11..;
    let mut hits = recipes.map(|recipe| Hit::new(recipe, seeds.next().unwrap_or_default()));
    let mut encoder = Encoder::new(data);
    line.fill(0.0);
    let mut step = 0;
    let mut last = 0.0;
    for tick in 0_u32.. {
        if tick * STEPS * TICK_SAMPLES >= step * SAMPLES {
            for (hit, row) in hits.iter_mut().zip(rows) {
                let level = row.as_bytes().get(step as usize);
                if let Some(level @ b'1'..=b'9') = level {
                    hit.strike(f32::from(level - b'0') / 9.0);
                }
            }
            step += 1;
        }
        let (mut left, mut right): (TickBuffer, TickBuffer) = Default::default();
        for hit in &mut hits {
            hit.add(&mut left, &mut right);
        }
        for pair in left.as_chunks::<2>().0 {
            let [first, second] = *pair;
            let sample = (last + second) * 0.25 + first * 0.5;
            last = second;
            let sample = add_room(line, encoder.count, sample);
            if encoder.add(sample / (1.0 + sample.abs())).is_none() {
                return Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, SAMPLES, BARS);
            }
        }
    }
    Err(RecordingError::Samples)
}

/// The samples that the echo of the room remembers.
pub(crate) type Line = [f32; 1_024];

/// Adds a short echo in four parts, which stands in for the room around the drums.
/// `number` counts the samples from 0.
fn add_room(line: &mut Line, number: usize, sample: f32) -> f32 {
    const TIMES: [usize; 4] = [397, 547, 743, 991];
    let place = number % line.len();
    let echo = |time: usize| line.get((place + line.len() - time) % line.len());
    let echoes: f32 = TIMES.into_iter().filter_map(echo).sum();
    if let Some(entry) = line.get_mut(place) {
        *entry = sample + 0.18 * echoes;
    }
    sample + 0.14 * echoes
}

/// Turns samples into blocks. Each code is the one that leads closest to its sample.
struct Encoder<'a> {
    data: &'a mut Data,
    /// The number of samples so far.
    count: usize,
    sample: i32,
    /// The index of the step size.
    step: usize,
    group: u32,
}

impl<'a> Encoder<'a> {
    fn new(data: &'a mut Data) -> Self {
        Self {
            data,
            count: 0,
            sample: 0,
            step: 0,
            group: 0,
        }
    }

    /// Adds a sample from -1 to 1. Returns `None` when all blocks are full.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the sample is limited to 16 bits"
    )]
    fn add(&mut self, sample: f32) -> Option<()> {
        let wanted = (sample * 32_768.0).clamp(-32_768.0, 32_767.0) as i32;
        let (block, place) = (self.count / BLOCK_SAMPLES, self.count % BLOCK_SAMPLES);
        if block >= BLOCKS {
            return None;
        }
        self.count += 1;
        let code = if place == 0 { 0 } else { self.code(wanted) };
        let bytes = self.data.as_chunks_mut::<BLOCK_BYTES>().0.get_mut(block)?;
        if place == 0 {
            self.sample = wanted;
            let [low, high, ..] = wanted.to_le_bytes();
            let step = u8::try_from(self.step).unwrap_or_default();
            bytes.get_mut(..3)?.copy_from_slice(&[low, high, step]);
            return Some(());
        }
        let place = place - 1;
        self.group |= code << (3 * (place % 8));
        if place % 8 == 7 {
            let [low, middle, high, _] = self.group.to_le_bytes();
            let bytes = bytes.get_mut(3 + place / 8 * 3..)?.first_chunk_mut()?;
            *bytes = [low, middle, high];
            self.group = 0;
        }
        Some(())
    }

    fn code(&mut self, wanted: i32) -> u32 {
        let step = i32::from(STEP_SIZES.get(self.step).copied().unwrap_or(7));
        let distance_of = |size: i32| (step >> 3) + (size & 1) * (step >> 1) + (size >> 1) * step;
        let distance = (wanted - self.sample).abs();
        let mut sizes = 0..4;
        let size = sizes
            .find(|size| 2 * distance < distance_of(*size) + distance_of(*size + 1))
            .unwrap_or(3);
        let is_down = wanted < self.sample;
        let signed = if is_down {
            -distance_of(size)
        } else {
            distance_of(size)
        };
        self.sample = (self.sample + signed).clamp(i16::MIN.into(), i16::MAX.into());
        self.step = match size {
            2 => self.step + 2,
            3 => self.step + 6,
            _ => self.step.saturating_sub(1),
        }
        .min(STEP_SIZES.len() - 1);
        size.cast_unsigned() | u32::from(is_down) << 2
    }
}
