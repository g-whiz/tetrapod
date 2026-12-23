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
