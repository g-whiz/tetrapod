use core::iter::zip;

use crate::{
    MESSAGE_BYTES, MESSAGE_HEADER, STATUS_BYTES,
    message::own_message,
    sysex::{join, split},
};

/// Asks a build that looks at the flash chip at its start for a [`FlashAnswer`].
pub const FLASH_MESSAGE: [u8; MESSAGE_BYTES] = own_message(0x09);

/// The command in the answer to [`FLASH_MESSAGE`].
pub const FLASH_ANSWER: u8 = 0x0a;

/// Tells a build that may write one sector of the flash to do so at its next start. The build
/// lets the watchdog reset the chip first.
pub const WRITE_SECTOR_MESSAGE: [u8; MESSAGE_BYTES] = own_message(0x0b);

/// Asks such a build for a [`SectorAnswer`].
pub const SECTOR_MESSAGE: [u8; MESSAGE_BYTES] = own_message(0x0c);

/// The command in the answer to [`SECTOR_MESSAGE`].
pub const SECTOR_ANSWER: u8 = 0x0d;

const VERSION: u8 = 1;
const WORDS: usize = 7;
const WORD_BYTES: usize = 5;
const HEAD_BYTES: usize = MESSAGE_HEADER.len() + 2;

/// What a build has found when it looked at the flash chip before the second processor and the
/// sound started. It reads only.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware fills every field, and another set needs another version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlashAnswer {
    /// The code of the refusal that ended the looks, or 0 if every one has passed.
    pub refusal: u8,
    /// How many looks have passed.
    pub looks: u8,
    /// How many of them have read something else than the first one.
    pub differences: u8,
    /// One bit for each place of a project whose first page is erased.
    pub blank_places: u8,
    /// The identifier of the chip.
    pub identifier: [u8; 3],
    /// Its two status registers.
    pub status: [u8; 2],
    /// The bits of the control word of the flash controller that were 1 in every look, and
    /// those that were 1 in some look.
    pub controls: [u32; 2],
    /// The CRC-32 of the first pages of all places.
    pub pages_crc: u32,
    /// The ticks of the 24 MHz crystal that the longest look took.
    pub longest_ticks: u32,
    /// One bit for each place of the application where a read without the window gave what the
    /// window shows, in every comparison. All four bits are 1 if the address on the bus is
    /// right.
    pub address_matches: u8,
}

impl FlashAnswer {
    /// The length of the message.
    pub const BYTES: usize = STATUS_BYTES;

    /// Returns the message with the answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::FlashAnswer;
    ///
    /// let answer = FlashAnswer {
    ///     looks: 16,
    ///     identifier: [0xb3, 0x60, 0x14],
    ///     ..FlashAnswer::default()
    /// };
    /// assert_eq!(FlashAnswer::from_message(answer.to_message()), Some(answer));
    /// ```
    #[must_use]
    pub fn to_message(self) -> [u8; Self::BYTES] {
        let [first, second, third] = self.identifier;
        let [status, second_status] = self.status;
        let [always, sometimes] = self.controls;
        let words = [
            u32::from_le_bytes([
                self.refusal,
                self.looks,
                self.differences,
                self.blank_places,
            ]),
            u32::from_le_bytes([first, second, third, 0]),
            u32::from_le_bytes([status, second_status, self.address_matches, 0]),
            always,
            sometimes,
            self.pages_crc,
            self.longest_ticks,
        ];
        message_of(FLASH_ANSWER, words)
    }

    /// Returns the answer that [`to_message`](Self::to_message) gave, or nothing for other
    /// bytes.
    #[must_use]
    pub fn from_message(message: [u8; Self::BYTES]) -> Option<Self> {
        let (_, body) = message.split_at(HEAD_BYTES);
        let mut words = [0; WORDS];
        for (word, bytes) in zip(&mut words, body.as_chunks::<WORD_BYTES>().0) {
            *word = join(*bytes);
        }
        let [
            counts,
            identifier,
            status,
            always,
            sometimes,
            pages_crc,
            longest_ticks,
        ] = words;
        let [refusal, looks, differences, blank_places] = counts.to_le_bytes();
        let [first, second, third, _] = identifier.to_le_bytes();
        let [status, second_status, address_matches, _] = status.to_le_bytes();
        let answer = Self {
            refusal,
            looks,
            differences,
            blank_places,
            identifier: [first, second, third],
            status: [status, second_status],
            controls: [always, sometimes],
            pages_crc,
            longest_ticks,
            address_matches,
        };
        (answer.to_message() == message).then_some(answer)
    }
}

/// How far a build has come that may write one sector.
#[expect(
    clippy::exhaustive_enums,
    reason = "the firmware goes through every state, and a host names each"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SectorState {
    /// This start was not told to write.
    #[default]
    Untold,
    /// It waits until the count of starts is 0.
    Waiting,
    /// The battery count is too low or missing, so nothing was written.
    LowBattery,
    /// It writes.
    Writing,
    /// The driver has refused an operation.
    Refused,
    /// The sector does not read as it was written.
    Different,
    /// The sector reads as it was written.
    Done,
}

impl SectorState {
    /// Every state, by its number.
    pub const ALL: [Self; 7] = [
        Self::Untold,
        Self::Waiting,
        Self::LowBattery,
        Self::Writing,
        Self::Refused,
        Self::Different,
        Self::Done,
    ];
}

/// What a build that may write one sector has done since its start.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware fills every field, and another set needs another version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SectorAnswer {
    /// How far it has come.
    pub state: SectorState,
    /// The code of the refusal, or 0.
    pub refusal: u8,
    /// The erase and the pages that have ended.
    pub operations: u8,
    /// The ticks of the 24 MHz crystal that the erase took, with the checks before it.
    pub erase_ticks: u32,
    /// The same for the page that took longest.
    pub longest_page_ticks: u32,
    /// The CRC-32 of the sector, as the flash window shows it at the end.
    pub crc: u32,
}

impl SectorAnswer {
    /// The length of the message.
    pub const BYTES: usize = STATUS_BYTES;

    /// Returns the message with the answer.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::{SectorAnswer, SectorState};
    ///
    /// let answer = SectorAnswer {
    ///     state: SectorState::Done,
    ///     operations: 17,
    ///     ..SectorAnswer::default()
    /// };
    /// assert_eq!(SectorAnswer::from_message(answer.to_message()), Some(answer));
    /// ```
    #[must_use]
    pub fn to_message(self) -> [u8; Self::BYTES] {
        let head = [self.state as u8, self.refusal, self.operations, 0];
        let words = [
            u32::from_le_bytes(head),
            self.erase_ticks,
            self.longest_page_ticks,
            self.crc,
            0,
            0,
            0,
        ];
        message_of(SECTOR_ANSWER, words)
    }

    /// Returns the answer that [`to_message`](Self::to_message) gave, or nothing for other
    /// bytes.
    #[must_use]
    pub fn from_message(message: [u8; Self::BYTES]) -> Option<Self> {
        let [head, erase_ticks, longest_page_ticks, crc, ..] = words_of(message);
        let [state, refusal, operations, _] = head.to_le_bytes();
        let answer = Self {
            state: *SectorState::ALL.get(usize::from(state))?,
            refusal,
            operations,
            erase_ticks,
            longest_page_ticks,
            crc,
        };
        (answer.to_message() == message).then_some(answer)
    }
}

/// The words in RAM that tell the next start to write the sector. They keep their contents
/// over a reset, and any other words tell it nothing.
#[expect(
    clippy::exhaustive_structs,
    reason = "it only names the constants, and nobody creates one"
)]
#[derive(Clone, Copy, Debug)]
pub struct SectorMark;

impl SectorMark {
    /// The number of words.
    pub const WORDS: usize = 2;

    /// The address of the words, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f180;

    /// The words that tell the next start to write.
    pub const TOLD: [u32; Self::WORDS] =
        [u32::from_le_bytes(*b"VBSW"), !u32::from_le_bytes(*b"VBSW")];
}

fn message_of(command: u8, words: [u32; WORDS]) -> [u8; STATUS_BYTES] {
    const {
        assert!(STATUS_BYTES == HEAD_BYTES + WORDS * WORD_BYTES + 3);
    }
    let bytes = MESSAGE_HEADER
        .into_iter()
        .chain([command, VERSION])
        .chain(words.into_iter().flat_map(split::<WORD_BYTES>))
        .chain([0, 0]);
    let mut message = [0xf7; STATUS_BYTES];
    for (place, byte) in zip(&mut message, bytes) {
        *place = byte;
    }
    message
}

fn words_of(message: [u8; STATUS_BYTES]) -> [u32; WORDS] {
    let (_, body) = message.split_at(HEAD_BYTES);
    let mut words = [0; WORDS];
    for (word, bytes) in zip(&mut words, body.as_chunks::<WORD_BYTES>().0) {
        *word = join(*bytes);
    }
    words
}
