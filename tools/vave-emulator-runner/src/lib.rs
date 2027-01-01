//! Boots the device images of vave-breaker in the FM-1 emulator and checks what
//! they emit.
//!
//! [`record`] runs an image without a display and returns its [`Recording`],
//! which holds the audio and the log. [`check_results`] judges a recording.
//! [`check_instrument`] plays a script on the firmware and judges the display, the lights,
//! and the sound. [`check_recovery`] and [`check_block`] judge the recovery core,
//! the switch of the clock, and the status message. [`check_ram_reader`] judges
//! the program that reads RAM in download mode, without booting an image.
//! [`check_ram_timing`] does the same for the timing program, and
//! [`report_ram_timing`] sets the results of that program against the estimate.
//! [`check_prototype`] plays a script on the interface of the image for the emulator.
//! [`check_store`] lets an image save projects in a model of the flash chip.
//! [`Package`] unpacks the application from a package for M-Flasher.
//! [`emulator_package`] writes a package that only the emulator opens.
//! [`step_8`] and [`time_instructions`] let the host tool collect the times of a test build.
//! [`measure_cost`] estimates the cycles of the kernels, by stage for those that render a
//! part of the full load, and [`compare_cost_table`] sets them beside the table with which
//! the engine plans.
//! The crate runs on the host only. It is a workspace of its own, so that the
//! firmware never depends on the emulator.
//!
//! The emulator computes `f32` with the processor of the host. A check that
//! passes therefore shows that the compiler generated the right code, and says
//! nothing about the arithmetic of the chip. An estimate of cycles counts what the
//! instructions take from RAM. Only a measurement on the chip shows its speed.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![forbid(unsafe_code)]

extern crate alloc;

mod block;
mod board;
mod both_cores;
mod bridge;
mod bus;
mod cache;
mod chip_model;
mod clock;
mod clock_and_status;
mod cost;
mod cost_table;
mod cpu1;
mod cpu1_bus;
mod display_watch;
mod download_mode;
mod drawing;
mod emulator_package;
mod flash_look;
mod flash_sector;
mod hold;
mod host_reads;
#[cfg(test)]
mod image_code;
mod instrument;
mod jumps;
mod load;
mod load_watch;
mod machine;
mod package;
mod panel;
mod pool;
mod prototype;
mod ram_reader;
mod ram_timing;
mod ram_timing_report;
mod recovery;
mod results;
mod saving;
mod scene_setup;
mod scenes;
mod second_core;
mod song_times;
mod special;
mod step_times;
mod store;
mod store_board;
mod unit;

pub use block::{BlockError, check_block};
pub use cache::{CacheShape, Replacement};
pub use chip_model::{ChipModel, InterruptModel, MissCycles};
pub use cost::{Cost, Meter};
pub use cost_table::{CostFigure, CostTableError, KernelCycles, compare_cost_table};
pub use drawing::{ScreenCost, Step, measure_drawing};
pub use emulator_package::emulator_package;
pub use instrument::{InstrumentError, InstrumentReport, Output, check_instrument};
pub use load::{BlockCost, CallCost, CostError, ImageCost, largest_stages, measure_cost};
pub use machine::{RecordError, Recording, StopAt, describe_log, holds_log_register, record};
pub use package::{Package, PackageError};
pub use prototype::{PrototypeError, check_prototype};
pub use ram_reader::{RamReaderError, check_ram_reader};
pub use ram_timing::{CommandCycles, RamTimingCheck, RamTimingError, check_ram_timing};
pub use ram_timing_report::{TimingReport, report_ram_timing};
pub use recovery::{Build, RecoveryError, Selection, check_recovery, check_recovery_within};
pub use results::{ResultsError, check_results};
pub use saving::check_saving;
pub use scene_setup::SceneSetup;
pub use scenes::{ALL_SCENES, SLOWEST_SCENE, SceneExtent, SceneLoad, check_scenes, record_scenes};
pub use song_times::{SongReport, measure_songs, measure_songs_in_time, record_songs};
pub use step_times::{step_8, time_instructions};
pub use store::{StoreError, check_store, try_all_jumps};
