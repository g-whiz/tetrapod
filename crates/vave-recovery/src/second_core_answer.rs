use core::iter::zip;

use crate::{
    MESSAGE_BYTES, MESSAGE_HEADER, STATUS_BYTES, SecondCoreStart, Step, StepOutcome, StepReport,
    message::own_message,
    sysex::{join, split},
};

/// Ask a test build for the two halves of a [`SecondCoreAnswer`].
pub const SECOND_CORE_MESSAGES: [[u8; MESSAGE_BYTES]; 2] = [own_message(0x05), own_message(0x07)];

/// The commands in the answers to [`SECOND_CORE_MESSAGES`].
pub const SECOND_CORE_ANSWERS: [u8; 2] = [0x06, 0x08];

const VERSION: u8 = 1;
const HAS_START: u8 = 1;
const HAS_REPORT: u8 = 1 << 1;
const HAS_MAILBOX: u8 = 1 << 2;
const HOLD_FAILED: u8 = 1 << 3;
const STEP_SHIFT: u8 = 4;

/// The words in each half, and the bytes of each word.
const HALF: usize = 7;
const WORD_BYTES: usize = 5;
const HEAD_BYTES: usize = MESSAGE_HEADER.len() + 4;

/// What a test build tells about the test of the second processor. One message is too short
/// for it, so it comes in two halves, each as long as the answer to a status request.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware fills every field, and another set needs another version"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SecondCoreAnswer {
    /// What the last start found, if its record is valid.
    pub start: Option<SecondCoreStart>,
    /// The result of the last step, if there is one.
    pub report: Option<StepReport>,
    /// Whether the marker of the [`Mailbox`](crate::Mailbox) is there.
    pub has_mailbox: bool,
    /// Whether the boot record says that a hold has failed.
    pub has_failed_hold: bool,
}

impl SecondCoreAnswer {
    /// The length of the message with each half.
    pub const BYTES: usize = STATUS_BYTES;

    /// Returns the message with one half: the first one, or the second one if `is_second`.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::{SecondCoreAnswer, Step, StepReport};
    ///
    /// let answer = SecondCoreAnswer {
    ///     report: Some(StepReport::begun(Step::Hold)),
    ///     has_mailbox: true,
    ///     ..SecondCoreAnswer::default()
    /// };
    /// let halves = [false, true].map(|is_second| answer.to_message(is_second));
    /// assert_eq!(SecondCoreAnswer::from_messages(halves), Some(answer));
    /// ```
    #[must_use]
    pub fn to_message(self, is_second: bool) -> [u8; Self::BYTES] {
        const {
            assert!(Self::BYTES == HEAD_BYTES + HALF * WORD_BYTES + 1);
        }
        let flag = |is_set: bool, bit: u8| if is_set { bit } else { 0 };
        let report = self.report.unwrap_or(StepReport::begun(Step::Retention));
        let state = flag(self.start.is_some(), HAS_START)
            | flag(self.report.is_some(), HAS_REPORT)
            | flag(self.has_mailbox, HAS_MAILBOX)
            | flag(self.has_failed_hold, HOLD_FAILED)
            | place_of(&Step::ALL, &report.step) << STEP_SHIFT;
        let outcome = place_of(&StepOutcome::ALL, &report.outcome);
        let start = self.start.unwrap_or_default();
        let words = [start.controls, start.counters, start.timer];
        let words = words.into_iter().flatten().chain(report.values);
        let [first, second] = SECOND_CORE_ANSWERS;
        let command = if is_second { second } else { first };
        let mut message = [0xf7; Self::BYTES];
        let bytes = MESSAGE_HEADER
            .into_iter()
            .chain([command, VERSION, state, outcome])
            .chain(
                words
                    .skip(if is_second { HALF } else { 0 })
                    .take(HALF)
                    .flat_map(split::<WORD_BYTES>),
            );
        for (place, byte) in zip(&mut message, bytes) {
            *place = byte;
        }
        message
    }

    /// Returns the answer whose halves [`to_message`](Self::to_message) gave, or nothing for
    /// other bytes and for halves of two different answers.
    #[must_use]
    pub fn from_messages(messages: [[u8; Self::BYTES]; 2]) -> Option<Self> {
        let [first, _] = messages;
        let [_, _, _, _, _, _, state, outcome, ..] = first;
        let mut words = [0; 2 * HALF];
        let (halves, _) = words.as_chunks_mut::<HALF>();
        for (half, message) in zip(halves, &messages) {
            let (_, body) = message.split_at(HEAD_BYTES);
            for (word, bytes) in zip(half, body.as_chunks::<WORD_BYTES>().0) {
                *word = join(*bytes);
            }
        }
        let (start, values) = words.split_first_chunk::<6>()?;
        let values = *values.first_chunk()?;
        let [first, second, count, next_count, timer, ticks] = *start;
        let is_set = |bit: u8| state & bit != 0;
        let report = StepReport {
            step: *Step::ALL.get(usize::from(state >> STEP_SHIFT))?,
            outcome: *StepOutcome::ALL.get(usize::from(outcome))?,
            values,
        };
        let answer = Self {
            start: is_set(HAS_START).then_some(SecondCoreStart {
                controls: [first, second],
                counters: [count, next_count],
                timer: [timer, ticks],
            }),
            report: is_set(HAS_REPORT).then_some(report),
            has_mailbox: is_set(HAS_MAILBOX),
            has_failed_hold: is_set(HOLD_FAILED),
        };
        let expected = [false, true].map(|is_second| answer.to_message(is_second));
        (expected == messages).then_some(answer)
    }
}

/// Returns the place of `item` in a list of all items of its type.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the lists have far fewer than 128 entries"
)]
fn place_of<T: PartialEq>(all: &[T], item: &T) -> u8 {
    all.iter().position(|other| other == item).unwrap_or(0) as u8
}
