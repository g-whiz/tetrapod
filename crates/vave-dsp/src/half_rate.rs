/// The coefficients of the all-pass sections, the slow path first.
///
/// They make an elliptic filter of the ninth order that passes everything below
/// 9,500 Hz and lowers everything above 12,540 Hz by 60 dB.
const COEFFICIENTS: [[f32; 2]; 2] = [[0.101_205_93, 0.611_678_96], [0.341_416_98, 0.867_296]];

/// Halves the sample rate of one channel.
///
/// It is a low-pass filter that consists of two chains of all-pass sections, which
/// run at the lower rate. The slow path delays low frequencies by one sample of the
/// higher rate more than the fast path. The older sample of each pair takes the
/// fast path and the newer one the slow path, and the mean of the two is the
/// result.
///
/// A slice may end between the two frames of a pair. The caller counts the frames
/// and says whether a slice starts with the second frame of a pair.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Halver {
    paths: Paths,
    /// The fast path of the first frame of a pair that is not complete.
    first: f32,
}

/// Doubles the sample rate of one channel.
///
/// It uses the filter of [`Halver`]. Each sample takes both paths, and the slow
/// path gives the first sample of the pair.
///
/// The second frame of a pair completes an input at the lower rate and gets the
/// first of the two frames that the effect returns for it, so the pairing itself
/// delays the sound by at most one frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Doubler {
    paths: Paths,
    /// The output for the first frame of the next pair.
    next: f32,
}

/// Doubles the sample rate of one channel like a [`Doubler`], one frame later.
///
/// Both frames of a pair then follow from the same sample, so nothing but the
/// states has to wait for the next slice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LateDoubler(Paths);

/// The states of the slow and of the fast path.
#[derive(Clone, Copy, Debug)]
struct Paths([[f32; 2]; 2]);

impl Paths {
    const fn new() -> Self {
        Self([[0.0; 2]; 2])
    }

    #[inline]
    fn slow(&mut self, sample: f32) -> f32 {
        all_pass(COEFFICIENTS[0], &mut self.0[0], sample)
    }

    #[inline]
    fn fast(&mut self, sample: f32) -> f32 {
        all_pass(COEFFICIENTS[1], &mut self.0[1], sample)
    }
}

/// Returns how many pairs end in a slice of `frames`.
pub(crate) const fn pairs(is_second: bool, frames: usize) -> usize {
    usize::midpoint(frames, is_second as usize)
}

impl Halver {
    pub(crate) const fn new() -> Self {
        Self {
            paths: Paths::new(),
            first: 0.0,
        }
    }

    /// Writes the mean of each pair that ends in `input`, times twice the `gain`,
    /// to `output`.
    pub(crate) fn process(
        &mut self,
        is_second: bool,
        gain: f32,
        mut input: &[f32],
        mut output: &mut [f32],
    ) {
        let mut paths = self.paths;
        if is_second
            && let (Some(second), Some(sample)) =
                (input.split_off_first(), output.split_off_first_mut())
        {
            *sample = gain * settled(self.first + paths.slow(*second));
        }
        let (pairs, last) = input.as_chunks::<2>();
        for ([first, second], sample) in pairs.iter().zip(output) {
            *sample = gain * settled(paths.fast(*first) + paths.slow(*second));
        }
        if let [first] = last {
            self.first = paths.fast(*first);
        }
        self.paths = paths;
    }
}

impl Doubler {
    pub(crate) const fn new() -> Self {
        Self {
            paths: Paths::new(),
            next: 0.0,
        }
    }

    /// Fills `output`, for which `samples` holds one value for each pair that ends
    /// in it.
    pub(crate) fn process(&mut self, is_second: bool, mut samples: &[f32], mut output: &mut [f32]) {
        let (mut paths, mut next) = (self.paths, self.next);
        if is_second
            && let (Some(sample), Some(second)) =
                (samples.split_off_first(), output.split_off_first_mut())
        {
            *second = paths.slow(*sample);
            next = paths.fast(*sample);
        }
        let (pairs, last) = output.as_chunks_mut::<2>();
        for ([first, second], sample) in pairs.iter_mut().zip(samples) {
            *first = next;
            *second = paths.slow(*sample);
            next = paths.fast(*sample);
        }
        if let [first] = last {
            *first = next;
        }
        *self = Self { paths, next };
    }
}

impl LateDoubler {
    pub(crate) const fn new() -> Self {
        Self(Paths::new())
    }

    /// Fills `output`, for which `samples` holds one value for each pair, starting
    /// with the pair that ends or starts at the first frame.
    pub(crate) fn process(&mut self, is_second: bool, mut samples: &[f32], mut output: &mut [f32]) {
        let mut paths = self.0;
        if is_second
            && let (Some(sample), Some(second)) =
                (samples.split_off_first(), output.split_off_first_mut())
        {
            *second = paths.fast(*sample);
        }
        let (pairs, last) = output.as_chunks_mut::<2>();
        for ([first, second], sample) in pairs.iter_mut().zip(samples) {
            *first = paths.slow(*sample);
            *second = paths.fast(*sample);
        }
        if let ([first], Some(sample)) = (last, samples.get(pairs.len())) {
            *first = paths.slow(*sample);
        }
        self.0 = paths;
    }
}

#[inline]
fn all_pass(coefficients: [f32; 2], states: &mut [f32; 2], mut sample: f32) -> f32 {
    for (coefficient, state) in coefficients.into_iter().zip(states) {
        let output = coefficient * sample + *state;
        *state = settled(sample - coefficient * output);
        sample = output;
    }
    sample
}

/// Returns `state`, or 0 when it is far below or above every sound, which is outside
/// 2 to the powers of -40 and 40.
///
/// Rounding can hold a decaying state at the smallest numbers for ever, and an
/// infinite state or a NaN would never leave a filter.
#[inline]
pub(crate) fn settled(state: f32) -> f32 {
    const LOWEST: u32 = 127 - 40;
    const COUNT: u32 = 80;
    let exponent = (state.to_bits() >> 23) & 0xff;
    if exponent.wrapping_sub(LOWEST) < COUNT {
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
#[inline]
pub(crate) fn pack(sample: f32) -> i16 {
    const OCTAVE: u32 = 1 << 23;
    const HALF_STEP: u32 = 1 << (LOST_BITS - 1);
    let distance = (sample.abs() + UNIT).to_bits().wrapping_sub(UNIT_BITS);
    let rounding = if distance >= OCTAVE { HALF_STEP } else { 0 };
    let steps = ((distance + rounding) >> LOST_BITS).min(0x7fff) as i16;
    if sample < 0.0 { -steps } else { steps }
}

/// Returns the sample that [`pack`] has packed.
///
/// The sign moves over as a bit, because a jump takes longer than the rest.
#[expect(
    clippy::cast_sign_loss,
    reason = "only the sign bit of the converted number is used"
)]
#[inline]
pub(crate) fn unpack(packed: i16) -> f32 {
    const SIGN: u32 = 1 << 31;
    let steps = u32::from(packed.unsigned_abs());
    let level = f32::from_bits((steps << LOST_BITS) + UNIT_BITS) - UNIT;
    f32::from_bits(level.to_bits() | (i32::from(packed) as u32 & SIGN))
}
