//! Holds what a device image for the emulator and the runner on the host must
//! agree on.
//!
//! Each [`Kernel`] runs a fixed computation on fixed input and emits its
//! results as 32-bit words. The same code runs in a device image and on the
//! host, so a word that differs points at the compiler or the processor. Rust
//! does not define the bits of a computed NaN, so every NaN is emitted as
//! [`CANONICAL_NAN`].
//!
//! The other items describe the log of the emulator, through which an image
//! reports: the register that it writes to, the line that announces the test
//! tone, and the words around the results. The module [`record`] holds the
//! messages that carry the results of a benchmark over USB.
//!
//! The crate is portable. It builds on `vave-dsp` and `vave-mod`, uses only
//! `core`, and holds no unsafe code. The default build of the firmware does not
//! depend on it.
//!
//! ```
//! use vave_kernels::Kernel;
//!
//! for kernel in Kernel::ALL {
//!     let mut words = 0;
//!     kernel.run(&mut |_| words += 1);
//!     println!("{} emits {words} words", kernel.name());
//! }
//! ```
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod blocks;
mod digest;
mod dsp;
mod filters;
mod floats;
mod integers;
mod modulation;
mod random;
pub mod record;

pub use blocks::{BLOCK_FRAMES, BlockKernel, LINE_SAMPLES, Process};
pub use digest::Digest;

/// The bits that stand for every NaN in the results.
pub const CANONICAL_NAN: u32 = 0x7fc0_0000;

/// The address of the register that the emulator appends to its log.
///
/// On the chip the same register records the cause of a fault, so only an image
/// for the emulator may write to it.
pub const LOG_REGISTER: usize = 0x01ee_e244;

/// The line that the firmware logs before it plays the test tone.
pub const TONE_LINE: &str = "vave-firmware: 1000 Hz sine at -40 dBFS";

/// The words that precede the results in the log of a device image.
pub const RESULTS_START: [u32; 2] = [u32::from_le_bytes(*b"DSP "), u32::from_le_bytes(*b"BEGN")];

/// The words that follow the results in the log of a device image.
pub const RESULTS_END: [u32; 2] = [u32::from_le_bytes(*b"DSP "), u32::from_le_bytes(*b"DONE")];

/// A computation whose results must match bit for bit on the device and on
/// the host.
#[derive(Clone, Copy, Debug)]
pub struct Kernel {
    name: &'static str,
    computation: Computation,
}

#[derive(Clone, Copy, Debug)]
enum Computation {
    Words(fn(&mut dyn FnMut(u32))),
    Blocks(BlockKernel),
}

const GENERAL: &[Kernel] = &[
    Kernel::from_blocks("empty", blocks::empty),
    Kernel::new("ramp", filters::ramp),
    Kernel::new("biquad", filters::biquad),
    Kernel::new("sine", filters::sine_sweep),
    Kernel::new("exp2", filters::exp2_sweep),
    Kernel::new("tan", filters::tan_sweep),
    Kernel::new("log2", filters::log2_sweep),
    Kernel::new("modulation", modulation::track),
    Kernel::new("saturating", integers::saturating),
    Kernel::new("wide", integers::wide),
    Kernel::new("float", floats::operations),
    Kernel::new("subnormal", floats::subnormal),
    Kernel::new("nan", floats::nan),
];

const COUNT: usize = {
    let (mut count, mut group) = (0, 0);
    while group < dsp::GROUPS.len() {
        count += dsp::GROUPS[group].len();
        group += 1;
    }
    count
};

const fn all() -> [Kernel; COUNT] {
    let mut all = [GENERAL[0]; COUNT];
    let (mut place, mut group) = (0, 0);
    while group < dsp::GROUPS.len() {
        let mut kernels = dsp::GROUPS[group];
        while let [kernel, others @ ..] = kernels {
            all[place] = *kernel;
            place += 1;
            kernels = others;
        }
        group += 1;
    }
    all
}

impl Kernel {
    /// Every kernel, in the order in which a device image runs them.
    ///
    /// The kernels of the sound engine come first, named after the modules of
    /// `vave-dsp`. These kernels follow:
    ///
    /// - `empty`: Blocks of noise and of silence that no kernel changes.
    /// - `ramp`: Parameter ramps of `vave-dsp`, including the longest one.
    /// - `biquad`: Low-pass filters of the second order at three settings.
    /// - `sine`: The sine of `vave-dsp` at its turning points and at random
    ///   phases.
    /// - `exp2`, `tan`, `log2`: These functions of `vave-dsp`, also at special
    ///   values.
    /// - `modulation`: A track of `vave-mod` with every modulator, connections,
    ///   and lanes.
    /// - `saturating`: Saturating, wrapping, and checked integer arithmetic.
    /// - `wide`: 64-bit products, quotients, and shifts among 16-bit and 32-bit
    ///   loads.
    /// - `float`: Every `f32` operation and conversion on arbitrary bit patterns.
    /// - `subnormal`: A decay through the subnormal numbers.
    /// - `nan`: Operations that make or meet a NaN, and the size of the smaller
    ///   and the larger zero, whose sign Rust does not define.
    pub const ALL: [Self; COUNT] = all();

    const fn new(name: &'static str, compute: fn(&mut dyn FnMut(u32))) -> Self {
        Self {
            name,
            computation: Computation::Words(compute),
        }
    }

    const fn from_blocks(name: &'static str, set_up: blocks::SetUp) -> Self {
        Self {
            name,
            computation: Computation::Blocks(BlockKernel::new(set_up)),
        }
    }

    /// Returns the name of the kernel.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// Runs the kernel and passes each result to `emit`.
    ///
    /// A kernel takes far longer than one audio block, so it is not for the
    /// audio path.
    pub fn run(self, emit: &mut dyn FnMut(u32)) {
        match self.computation {
            Computation::Words(compute) => compute(emit),
            Computation::Blocks(kernel) => kernel.emit(emit),
        }
    }

    /// Returns the kernel for use block by block, or `None` when it does not
    /// process audio.
    #[must_use]
    pub const fn blocks(self) -> Option<BlockKernel> {
        match self.computation {
            Computation::Words(_) => None,
            Computation::Blocks(kernel) => Some(kernel),
        }
    }
}

const ROUNDS: u16 = 1000;

const EDGE_ROUNDS: usize = 64;

fn edge_pair(edges: &[u32; 8], round: usize) -> (u32, u32) {
    (edges[round % 8], edges[round / 8 % 8])
}

fn bits(value: f32) -> u32 {
    if value.is_nan() {
        CANONICAL_NAN
    } else {
        value.to_bits()
    }
}

fn emit_wide(emit: &mut dyn FnMut(u32), value: u64) {
    let bytes = value.to_le_bytes();
    let (words, _) = bytes.as_chunks::<4>();
    for word in words {
        emit(u32::from_le_bytes(*word));
    }
}
