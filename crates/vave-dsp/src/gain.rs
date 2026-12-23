use crate::ramp::Ramps;

/// The gains with which a signal of one channel goes to the left and to the right.
///
/// It sets the level and the pan of a voice in one pass over the samples.
///
/// # Examples
///
/// ```
/// use vave_dsp::StereoGain;
///
/// let mut gain = StereoGain::new(0.0, 0.5);
/// let (mut left, mut right) = ([1.0; 32], [1.0; 32]);
/// gain.set(1.0, 0.5);
/// gain.add(&[2.0; 32], &mut left, &mut right);
/// assert_eq!((left[15], left[31]), (2.0, 3.0));
/// assert_eq!(right, [2.0; 32]);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct StereoGain(Ramps<2, 32>);

impl StereoGain {
    /// Creates gains that rest at `left` and `right`, which are finite factors.
    #[must_use]
    pub const fn new(left: f32, right: f32) -> Self {
        Self(Ramps::new([left, right]))
    }

    /// Changes the gains, which have to be finite.
    ///
    /// They move there in a straight line over the next 32 frames, so that the change
    /// does not click. The function is safe to call in the audio path.
    pub fn set(&mut self, left: f32, right: f32) {
        self.0.set_target([left, right]);
    }

    /// Writes `input` over both channels.
    ///
    /// The slices have the same length, and the frames that only some of them have
    /// stay as they are. The function is safe to call in the audio path.
    pub fn render(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        self.run(input, left, right, |output, sample| *output = sample);
    }

    /// Adds `input` to both channels.
    ///
    /// The lengths follow the same rule as in [`render`](Self::render). The function
    /// is safe to call in the audio path.
    pub fn add(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        self.run(input, left, right, |output, sample| *output += sample);
    }

    /// Multiplies both channels by their gains in place.
    ///
    /// The lengths follow the same rule as in [`render`](Self::render). The function
    /// is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let moving = self.0.moving_frames(frames);
        let (moving_left, left) = left[..frames].split_at_mut(moving);
        let (moving_right, right) = right[..frames].split_at_mut(moving);
        let mut line = self.0.line();
        multiply(moving_left, moving_right, || line.advance());
        self.0.skip(frames);
        let gains = self.0.values();
        multiply(left, right, || gains);
    }

    #[inline]
    fn run(
        &mut self,
        input: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        put: impl Fn(&mut f32, f32),
    ) {
        let frames = input.len().min(left.len()).min(right.len());
        let moving = self.0.moving_frames(frames);
        let (moving_input, input) = input[..frames].split_at(moving);
        let (moving_left, left) = left[..frames].split_at_mut(moving);
        let (moving_right, right) = right[..frames].split_at_mut(moving);
        let mut line = self.0.line();
        run_with(moving_input, moving_left, moving_right, &put, || {
            line.advance()
        });
        self.0.skip(frames);
        let gains = self.0.values();
        run_with(input, left, right, &put, || gains);
    }
}

#[inline]
fn run_with(
    input: &[f32],
    left: &mut [f32],
    right: &mut [f32],
    put: impl Fn(&mut f32, f32),
    mut gains: impl FnMut() -> [f32; 2],
) {
    let mut put_frame = |input: f32, left: &mut f32, right: &mut f32| {
        let [left_gain, right_gain] = gains();
        put(left, input * left_gain);
        put(right, input * right_gain);
    };
    let (inputs, input) = input.as_chunks::<4>();
    let (lefts, left) = left.as_chunks_mut::<4>();
    let (rights, right) = right.as_chunks_mut::<4>();
    for (([a, b, c, d], [e, f, g, h]), [i, j, k, l]) in inputs.iter().zip(lefts).zip(rights) {
        put_frame(*a, e, i);
        put_frame(*b, f, j);
        put_frame(*c, g, k);
        put_frame(*d, h, l);
    }
    for ((input, left), right) in input.iter().zip(left).zip(right) {
        put_frame(*input, left, right);
    }
}

#[inline]
fn multiply(left: &mut [f32], right: &mut [f32], mut gains: impl FnMut() -> [f32; 2]) {
    let mut multiply_frame = |left: &mut f32, right: &mut f32| {
        let [left_gain, right_gain] = gains();
        *left *= left_gain;
        *right *= right_gain;
    };
    let (lefts, left) = left.as_chunks_mut::<4>();
    let (rights, right) = right.as_chunks_mut::<4>();
    for ([a, b, c, d], [e, f, g, h]) in lefts.iter_mut().zip(rights) {
        multiply_frame(a, e);
        multiply_frame(b, f);
        multiply_frame(c, g);
        multiply_frame(d, h);
    }
    for (left, right) in left.iter_mut().zip(right) {
        multiply_frame(left, right);
    }
}
