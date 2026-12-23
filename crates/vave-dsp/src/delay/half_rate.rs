/// The coefficients of the all-pass sections, the slow path first.
///
/// They make an elliptic filter of the ninth order that passes everything below
/// 9,500 Hz and lowers everything above 12,540 Hz by 60 dB.
const COEFFICIENTS: [[f32; 2]; 2] = [[0.101_205_93, 0.611_678_96], [0.341_416_98, 0.867_296]];

/// A low-pass filter that halves or doubles the sample rate of one channel.
///
/// It consists of two chains of all-pass sections that run at the lower rate.
/// The slow path delays low frequencies by one sample of the higher rate more
/// than the fast path. To halve the rate, the older sample of each pair takes the
/// fast path and the newer one the slow path, and the mean of the two is the
/// result. To double it, each sample takes both paths, and the slow path gives the
/// first sample of the pair.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HalfBand([[f32; 2]; 2]);

impl HalfBand {
    pub(crate) const fn new() -> Self {
        Self([[0.0; 2]; 2])
    }

    pub(crate) fn slow(&mut self, sample: f32) -> f32 {
        all_pass(COEFFICIENTS[0], &mut self.0[0], sample)
    }

    pub(crate) fn fast(&mut self, sample: f32) -> f32 {
        all_pass(COEFFICIENTS[1], &mut self.0[1], sample)
    }
}

fn all_pass(coefficients: [f32; 2], states: &mut [f32; 2], mut sample: f32) -> f32 {
    for (coefficient, state) in coefficients.into_iter().zip(states) {
        let output = coefficient * sample + *state;
        *state = settled(sample - coefficient * output);
        sample = output;
    }
    sample
}

/// Returns `state`, or 0 when it is far below or above every sound.
///
/// Rounding can hold a decaying state at the smallest numbers for ever, and an
/// infinite state or a NaN would never leave a filter.
pub(crate) fn settled(state: f32) -> f32 {
    if (1e-12..1e12).contains(&state.abs()) {
        state
    } else {
        0.0
    }
}

/// The level below which the steps of a packed sample no longer shrink.
const UNIT: f32 = 1.0 / 16_384.0;

const UNIT_BITS: u32 = UNIT.to_bits();

/// The bits of an `f32` that a packed sample leaves out.
const LOST_BITS: u32 = 12;

/// Packs `sample` into 16 bits, as a sign and the logarithm of its level.
///
/// The packed number counts the steps from [`UNIT`] to the level plus [`UNIT`],
/// of which each octave has 2,048. The error is about 80 dB below the sound, for
/// every level down to -84 dBFS, and the smallest step is at -150 dBFS. The
/// largest sample is almost 4.
///
/// Above [`UNIT`], the rounding is to the nearest step, which changes a sample by
/// less than the smallest loss of a feedback path. Below it, the rounding is
/// towards 0, so a sound without an input falls to exactly 0.
pub(crate) fn pack(sample: f32) -> i16 {
    const OCTAVE: u32 = 1 << 23;
    const HALF_STEP: u32 = 1 << (LOST_BITS - 1);
    let distance = (sample.abs() + UNIT).to_bits().saturating_sub(UNIT_BITS);
    let rounding = if distance >= OCTAVE { HALF_STEP } else { 0 };
    let steps = ((distance + rounding) >> LOST_BITS).min(0x7fff) as i16;
    if sample < 0.0 { -steps } else { steps }
}

/// Returns the sample that [`pack`] has packed.
pub(crate) fn unpack(packed: i16) -> f32 {
    let steps = u32::from(packed.unsigned_abs());
    let level = f32::from_bits((steps << LOST_BITS) + UNIT_BITS) - UNIT;
    if packed < 0 { -level } else { level }
}
