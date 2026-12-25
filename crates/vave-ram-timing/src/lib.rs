//! What the timing program for the RAM of an FM-1 and the computer that reads its
//! results must agree on.
//!
//! In download mode the ROM of the chip loads a program into RAM and passes it
//! every command that comes over USB. The program `ram-timing` of this crate
//! answers one command for each of the [`CASES`], runs that case, and keeps a
//! [`Measurement`] in RAM until the computer reads it. It has no other input, so an
//! emulator that runs the same bytes takes the same path.
//!
//! This library is portable, and it holds no unsafe code. The program accesses
//! hardware, and on the host it only compiles and does nothing.
//!
//! ```
//! use vave_ram_timing::{CASES, RESULT_WORDS, Results};
//!
//! let results = Results::parse(&[0; 4 * RESULT_WORDS]);
//! assert!(results.is_none());
//! assert_eq!(CASES[0].name, "empty");
//! ```
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod drum;
mod results;
mod stages;

pub use drum::DrumHit;
pub use results::{CASE_WORDS, HEADER_WORDS, Header, LOADS, Measurement, Results, Spread};
pub use stages::{STAGE_WORDS, StageRecorder, StageTimes};

use vave_kernels::load::PartialLoad;

/// The address at which the program is linked, and at which the ROM calls it. It lies
/// above the usual place of a program for the RAM, so that an upload does not
/// overwrite an earlier program whose handler still answers commands.
pub const IMAGE_START: u32 = 0x01c3_1000;

/// The address of the results, of which there are [`RESULT_WORDS`].
pub const RESULTS_START: u32 = IMAGE_START + 0x100;

/// The number of words in the results.
pub const RESULT_WORDS: usize = HEADER_WORDS + CASES.len() * CASE_WORDS + LOADS * STAGE_WORDS;

/// The command that runs the first case. The other cases follow in their order.
pub const FIRST_COMMAND: u16 = 0xfc80;

/// The command of M-Flasher that reads RAM.
pub const READ_RAM: u16 = 0xfd61;

/// The number of CPU cycles after which the emulator check rejects a command, 0.25 s
/// at the 48 MHz of the ROM.
pub const CYCLE_LIMIT: u64 = 12_000_000;

/// The frequency at which the program lets TIMER4 count, in MHz.
pub const TIMER_MHZ: u32 = 6;

/// The most samples that a case takes.
pub const MAX_SAMPLES: usize = 32;

/// The name of the case that takes [`KNOWN_CYCLES`].
pub const KNOWN_CASE: &str = "known-cycles";

/// The cycles that a sample of the case [`KNOWN_CASE`] takes without an interrupt,
/// by the costs of its instructions. At 48 MHz they last 5 ms, longer than the
/// interval of 1 ms at which a USB host sends its frames.
pub const KNOWN_CYCLES: u32 = 239_987;

/// The blocks that one command renders of a [`Work::Load`]. A command has to end
/// within [`CYCLE_LIMIT`].
pub const BLOCKS_PER_COMMAND: u8 = 4;

/// The commands that render blocks of a [`Work::Load`]. They give 8 blocks, as many as
/// the kernel of the same name reports, in which all notes start twice.
const RENDERING_COMMANDS: u32 = 2;

const COPIES: u32 = 256;

/// How the program runs a case.
#[expect(
    clippy::exhaustive_enums,
    reason = "the program has to handle every kind of case"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// A function in assembly.
    Calibration,
    /// The kernel of the same name, for a block of 128 frames.
    Block,
    /// A [`DrumHit`] for a block of 128 frames.
    DrumHit,
    /// The kernel of the same name, which reports its blocks itself. A block is 4
    /// control ticks.
    Ticks,
    /// The load of the same name, over several commands and with a time for each
    /// stage.
    Load(PartialLoad),
}

/// One thing that the program times.
#[expect(
    clippy::exhaustive_structs,
    reason = "the constant table below is the only source of cases"
)]
#[derive(Clone, Copy, Debug)]
pub struct Case {
    /// The name in reports, and that of the kernel where there is one.
    pub name: &'static str,
    /// How the program runs the case.
    pub work: Work,
    /// The number of units of work in one sample.
    pub units: u32,
    /// What a unit is.
    pub unit: &'static str,
    /// The lowest and the highest published cost of a unit in tenths of a cycle.
    pub published: Option<[u32; 2]>,
}

impl Case {
    /// Returns how often the computer sends the command of the case. The first command
    /// of a load only sets it up.
    #[must_use]
    pub const fn commands(&self) -> u32 {
        match self.work {
            Work::Load(_) => 1 + RENDERING_COMMANDS,
            Work::Calibration | Work::Block | Work::DrumHit | Work::Ticks => 1,
        }
    }

    /// Returns how many of the [`CASES`] before the one at `index` are loads, which is
    /// the place of its stages in the results.
    #[must_use]
    pub const fn number_among_loads(index: usize) -> usize {
        let (mut count, mut place) = (0, 0);
        while place < index && place < CASES.len() {
            if matches!(CASES[place].work, Work::Load(_)) {
                count += 1;
            }
            place += 1;
        }
        count
    }
}

/// Every case in the order of its command. The calibrations come first, and the
/// first of them holds only what each sample costs without its work.
pub const CASES: [Case; 32] = [
    Case {
        name: "empty",
        work: Work::Calibration,
        units: 1,
        unit: "sample",
        published: None,
    },
    calibration("add", "instruction", Some([9, 10])),
    calibration("constant", "instruction", Some([15, 17])),
    calibration("empty-loop", "pass", None),
    calibration("counted-loop", "pass", Some([63, 100])),
    calibration("branch-not-taken", "instruction", Some([10, 13])),
    calibration("branch-taken", "instruction", Some([75, 100])),
    calibration("load-word", "instruction", Some([19, 20])),
    calibration("load-and-use", "pair", Some([30, 30])),
    calibration("load-and-other", "pair", None),
    calibration("store", "instruction", Some([15, 21])),
    calibration("float-add", "instruction", Some([20, 21])),
    calibration("float-multiply", "instruction", Some([20, 21])),
    calibration("float-multiply-add", "instruction", Some([40, 40])),
    calibration("float-divide", "instruction", Some([39, 40])),
    calibration("call", "call and return", Some([150, 150])),
    calibration("branch-always", "pass", None),
    calibration("branch-never", "pass", None),
    calibration("branch-alternating", "pass", None),
    calibration("branch-random", "pass", None),
    Case {
        name: KNOWN_CASE,
        work: Work::Calibration,
        units: KNOWN_CYCLES,
        unit: "cycle",
        published: None,
    },
    block("oscillator", Work::Block),
    block("filter", Work::Block),
    block("eq", Work::Block),
    block("drum-hit", Work::DrumHit),
    Case {
        name: "mod-two-tracks",
        work: Work::Ticks,
        units: 4,
        unit: "control tick",
        published: None,
    },
    load(PartialLoad::Slowest),
    load(PartialLoad::WithoutFade),
    load(PartialLoad::Busy),
    load(PartialLoad::Breaks),
    load(PartialLoad::Drums),
    load(PartialLoad::Synthesizer),
];

const fn load(load: PartialLoad) -> Case {
    Case {
        name: load.name(),
        work: Work::Load(load),
        units: 1,
        unit: "block",
        published: None,
    }
}

const fn calibration(name: &'static str, unit: &'static str, published: Option<[u32; 2]>) -> Case {
    Case {
        name,
        work: Work::Calibration,
        units: COPIES,
        unit,
        published,
    }
}

const fn block(name: &'static str, work: Work) -> Case {
    Case {
        name,
        work,
        units: 128,
        unit: "frame",
        published: None,
    }
}
