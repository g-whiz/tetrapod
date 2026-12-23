use crate::{bits, random::Random};

/// The number of frames in a block of audio.
pub const BLOCK_FRAMES: usize = 128;

/// The number of 16-bit samples that a caller lends to a kernel, which are
/// 32 KiB.
pub const LINE_SAMPLES: usize = 16_384;

/// A kernel that is ready to run. Each call processes one slice of the left and
/// of the right channel in place.
pub type Process<'a> = dyn FnMut(&mut [f32], &mut [f32]) + 'a;

pub(crate) type SetUp = fn(&mut [i16; LINE_SAMPLES], &mut dyn FnMut(&mut Process<'_>));

const LOUD_BLOCKS: u8 = 6;
const SUBNORMAL_BLOCKS: u8 = 1;
const SILENT_BLOCKS: u8 = 3;

/// A kernel that processes audio block by block, so that its caller chooses the
/// input and can time single blocks.
#[derive(Clone, Copy, Debug)]
pub struct BlockKernel(SetUp);

impl BlockKernel {
    pub(crate) const fn new(set_up: SetUp) -> Self {
        Self(set_up)
    }

    /// Sets the kernel up and hands it to `drive`, which calls it once for each
    /// block.
    ///
    /// The state of the kernel lives until `drive` returns. `line` is the memory
    /// for a kernel that delays its input, and has to hold only zeros. A kernel
    /// that makes sound without an input writes to the left channel only.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_kernels::{BLOCK_FRAMES, Kernel, LINE_SAMPLES};
    ///
    /// for kernel in Kernel::ALL.into_iter().filter_map(Kernel::blocks) {
    ///     kernel.run(&mut [0; LINE_SAMPLES], &mut |process| {
    ///         for _ in 0..4 {
    ///             let (mut left, mut right) = ([0.5; BLOCK_FRAMES], [0.5; BLOCK_FRAMES]);
    ///             process(&mut left, &mut right);
    ///             assert!(left.iter().all(|sample| sample.is_finite()));
    ///         }
    ///     });
    /// }
    /// ```
    pub fn run(self, line: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
        (self.0)(line, drive);
    }

    /// Emits the output for noise at full scale, for noise of subnormal numbers,
    /// and for silence.
    #[expect(
        clippy::large_stack_arrays,
        reason = "the stack of the check image and that of a host thread hold far more than 32 KiB"
    )]
    #[inline(never)]
    pub(crate) fn emit(self, emit: &mut dyn FnMut(u32)) {
        self.run(&mut [0; LINE_SAMPLES], &mut |process| {
            let mut random = Random::new();
            for (blocks, level) in [
                (LOUD_BLOCKS, 1.0),
                (SUBNORMAL_BLOCKS, f32::MIN_POSITIVE),
                (SILENT_BLOCKS, 0.0),
            ] {
                for _ in 0..blocks {
                    let (mut left, mut right) = ([0.0; BLOCK_FRAMES], [0.0; BLOCK_FRAMES]);
                    for sample in left.iter_mut().chain(&mut right) {
                        *sample = random.sample() * level;
                    }
                    process(&mut left, &mut right);
                    for sample in left.into_iter().chain(right) {
                        emit(bits(sample));
                    }
                }
            }
        });
    }
}

/// Hands on a kernel that leaves its input as it is.
pub(crate) fn empty(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    drive(&mut |_, _| {});
}
