//! Emits the results of `vave-kernels` through the log of the emulator, so that
//! the host can compare them with its own.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod emulator_log;
mod stop;

use fm1::{Board, entry};
use vave_kernels::{Kernel, RESULTS_END, RESULTS_START};

entry!(emit_results);

fn emit_results(_: Board) -> ! {
    emulator_log::write_line("vave-dsp-check: results follow");
    RESULTS_START.into_iter().for_each(emulator_log::write_word);
    for kernel in Kernel::ALL {
        kernel.run(&mut emulator_log::write_word);
    }
    RESULTS_END.into_iter().for_each(emulator_log::write_word);
    stop::halt_masked()
}
