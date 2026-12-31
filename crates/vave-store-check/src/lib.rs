//! What the image `vave-store-check` and the program that runs it in the emulator agree on.
//!
//! The image uses the flash driver of `vave-hal` with the project store. It holds the routine
//! that erases and programs flash, and neither a recovery core nor a watchdog, so it is for the
//! emulator only and must never be flashed.
//!
//! The emulator gives the image one command at a time through five words of RAM, the first at
//! [`MAILBOX`]. The image writes the answer first and then sets the command to zero.
//!
//! # Features
//!
//! - `emulator-log`: Builds the image, which writes a line to the log of the
//!   emulator when it stops. Off by default.

#![no_std]

use vave_hal::Facts;

/// The address of the word that holds the [`Command`] with its arguments, or zero.
///
/// The five words lie above the stacks, where a reset of the cores leaves them.
pub const MAILBOX: u32 = 0x01c7_e000;
/// The address of the [`Answer`] to the last command, or of the one to the start.
pub const ANSWER: u32 = MAILBOX + 4;
/// The address of the word with more about the answer. After [`Answer::Refused`] it is the code
/// of a [`Refusal`](vave_hal::Refusal), and after a load the letter of the project, with
/// [`LARGE`] for a large one.
pub const DETAIL: u32 = MAILBOX + 8;
/// The address of the word with [`SOUNDS`] and the flags after it, which the image obeys at any
/// time.
pub const FLAGS: u32 = MAILBOX + 12;

/// The flag with which the image fills the audio output with a sound.
pub const SOUNDS: u32 = 1;
/// The flag with which the audio path stops to report.
pub const AUDIO_STOPS: u32 = 1 << 1;
/// The flag with which the poll of USB stops to report.
pub const USB_STOPS: u32 = 1 << 2;
/// The flag with which the feed of the watchdog stops to report.
pub const FEED_STOPS: u32 = 1 << 3;

/// The bit in the third byte of a command, and in the second one of [`DETAIL`], that stands for
/// a large project.
pub const LARGE: u32 = 1;

/// The device that the emulator simulates. The entry of exceptions is a matter of the image.
pub const FACTS: Facts = Facts {
    identifier: [0xb3, 0x60, 0x14],
    status: [0x00, 0x02],
    control: 0x0020_0301,
    stable_control: 0x0020_0f01,
    exception_entry: 0,
    parking: 0,
};

/// What the image does next.
#[expect(
    clippy::exhaustive_enums,
    reason = "the image and the emulator are built from the same version"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Saves a project in a slot.
    Save {
        /// The number of the project slot.
        slot: u8,
        /// What tells this project from another one, stored in its seed.
        letter: u8,
        /// Whether the project needs more than one sector.
        is_large: bool,
    },
    /// Deletes the project of a slot.
    Delete(u8),
    /// Loads the project of a slot.
    Load(u8),
}

impl Command {
    /// Returns the word that stands for the command.
    #[must_use]
    pub const fn to_word(self) -> u32 {
        let bytes = match self {
            Self::Save {
                slot,
                letter,
                is_large,
            } => [1, slot, letter, is_large as u8],
            Self::Delete(slot) => [2, slot, 0, 0],
            Self::Load(slot) => [3, slot, 0, 0],
        };
        u32::from_le_bytes(bytes)
    }

    /// Returns the command that a word stands for.
    #[must_use]
    pub const fn from_word(word: u32) -> Option<Self> {
        let [code, slot, letter, is_large] = word.to_le_bytes();
        match code {
            1 => Some(Self::Save {
                slot,
                letter,
                is_large: is_large != 0,
            }),
            2 => Some(Self::Delete(slot)),
            3 => Some(Self::Load(slot)),
            _ => None,
        }
    }
}

/// How a command ended.
#[expect(
    clippy::exhaustive_enums,
    reason = "the image and the emulator are built from the same version"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Answer {
    /// It did what it should. The image also gives this answer after a start with a store.
    Done = 1,
    /// The slot holds no project.
    Empty = 2,
    /// The driver refused a write, or it refused the store at the start.
    Refused = 3,
    /// The store reported another error.
    Failed = 4,
}

impl Answer {
    /// Returns the answer that a word stands for.
    #[must_use]
    pub const fn from_word(word: u32) -> Option<Self> {
        match word {
            1 => Some(Self::Done),
            2 => Some(Self::Empty),
            3 => Some(Self::Refused),
            4 => Some(Self::Failed),
            _ => None,
        }
    }
}
