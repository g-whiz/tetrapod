//! The firmware image of vave-breaker for the M-VAVE FM-1.
//!
//! The image starts silent, then plays a sine of 1,000 Hz at -40 dB relative to
//! full scale on both channels for as long as it runs. It is a hardware crate that builds on the
//! board support crate `fm1`. On the host it only compiles, and starting it
//! there panics.
//!
//! The image leaves the clock as the bootloader set it and has no watchdog and
//! no way back to the bootloader, so it is for the emulator only.
//!
//! The package holds a second binary, `vave-dsp-check`, which emits the results
//! of `vave-kernels`.
//!
//! # Features
//!
//! - `emulator-log`: Writes a line at start-up, and one when the audio output
//!   does not start or the image panics, to the log of the emulator. Off by default, because the register that the emulator reads
//!   its log from records faults on the chip. The binary `vave-dsp-check` needs
//!   this feature.

#![cfg_attr(target_os = "none", no_std, no_main)]

#[cfg(feature = "emulator-log")]
mod emulator_log;
mod stop;

use fm1::{
    Board,
    audio::{BLOCK_FRAMES, Block, FRAME_RATE, Refill, StartError, Stream},
    entry,
};
use vave_dsp::sine;

const PEAK: f32 = 83_886.08;

const PHASE_STEP: u32 = phase_step(1000);

entry!(play_tone);

fn play_tone(board: Board) -> ! {
    #[cfg(feature = "emulator-log")]
    emulator_log::write_line(vave_kernels::TONE_LINE);

    match board.audio.into_stream() {
        Ok(stream) => feed(stream),
        Err(error) => report(error),
    }
    stop::halt()
}

/// Plays the tone after a muted start.
///
/// `fm1` holds the data line of the converter low and fills its two buffers with
/// silence before it starts the output. The first block handed over is silent
/// too, so no sample sounds before this loop runs on time.
fn feed(mut stream: Stream) -> ! {
    let mut block: Block = [[0; 2]; BLOCK_FRAMES];
    let mut phase = 0;
    loop {
        if stream.try_write(&block) != Refill::WouldBlock {
            phase = render(&mut block, phase);
        }
    }
}

fn report(error: StartError) {
    let line = match error {
        StartError::Clock => "vave-firmware: no audio output, unknown clock settings",
        StartError::Busy => "vave-firmware: no audio output, already running",
    };
    #[cfg(feature = "emulator-log")]
    emulator_log::write_line(line);
    #[cfg(not(feature = "emulator-log"))]
    let _ = line;
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the sine exceeds 1 by less than 0.000005, so a sample stays far inside 24 bits"
)]
fn render(block: &mut Block, mut phase: u32) -> u32 {
    for frame in block {
        *frame = [(sine(phase) * PEAK) as i32; 2];
        phase = phase.wrapping_add(PHASE_STEP);
    }
    phase
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the step of a frequency below the sample rate fits 32 bits"
)]
const fn phase_step(hertz: u32) -> u32 {
    let (numerator, denominator) = (FRAME_RATE.0 as u64, FRAME_RATE.1 as u64);
    (((((hertz as u64) * denominator) << 32) + numerator / 2) / numerator) as u32
}
