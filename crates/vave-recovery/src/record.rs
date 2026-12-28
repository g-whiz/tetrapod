const MARKER: u32 = u32::from_le_bytes(*b"VBBR");
const LAYOUT_VERSION: u32 = 1;
const WATCHDOG_RESET: u8 = 1 << 2;
/// The bits of the word of the reason that tell about the second processor.
const HOLD_FAILED: u32 = 1 << 16;
const FOUND_RUNNING: u32 = 1 << 17;

/// Why the core last entered download mode, the state in which the ROM of the
/// chip accepts firmware over USB.
#[expect(
    clippy::exhaustive_enums,
    reason = "the core has no other way into download mode"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The host sent the message that asks for it.
    Message,
    /// Three starts in a row failed.
    FailedStarts,
    /// No keep-alive message arrived in time.
    KeepAlive,
    /// The key REC was held during the start.
    RecKey,
    /// The watchdog reset the chip, and no boot record was left to count it.
    LostRecord,
    /// The watchdog did not start.
    Watchdog,
}

impl Reason {
    /// Every reason.
    pub const ALL: [Self; 6] = [
        Self::Message,
        Self::FailedStarts,
        Self::KeepAlive,
        Self::RecKey,
        Self::LostRecord,
        Self::Watchdog,
    ];

    /// Returns the number that stands for the reason in the boot record and in
    /// the answer message.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::Message => 1,
            Self::FailedStarts => 2,
            Self::KeepAlive => 3,
            Self::RecKey => 4,
            Self::LostRecord => 5,
            Self::Watchdog => 6,
        }
    }

    /// Returns the reason that a number stands for, if there is one.
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|reason| reason.number() == number)
    }
}

/// What the core does at a start, by the boot record.
#[expect(
    clippy::exhaustive_enums,
    reason = "a start goes on or it does not, and the caller handles both"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartDecision {
    /// The firmware runs, and this record replaces the one before.
    Run(Record),
    /// The firmware does not run, and the core enters download mode.
    EnterDownloadMode(Reason),
}

impl StartDecision {
    /// Decides on a start after a reset with the cause bits `reset_cause`, with
    /// the record that was found in RAM.
    ///
    /// A watchdog reset leaves a valid record behind unless this RAM loses its
    /// contents. The failed starts then cannot be counted, so the first one
    /// already leads to download mode.
    #[must_use]
    pub const fn new(found: Option<Record>, reset_cause: u8) -> Self {
        match found {
            None if reset_cause & WATCHDOG_RESET != 0 => {
                Self::EnterDownloadMode(Reason::LostRecord)
            }
            None => Record::FRESH.start(),
            Some(record) => record.start(),
        }
    }
}

/// What the core has found out about the second processor.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    /// A hold did not read back at some time since the RAM lost its contents, so the
    /// processor may still run.
    pub has_failed: bool,
    /// The processor was not held when the core last entered download mode.
    pub found_running: bool,
}

/// The number of starts that have not proved themselves, the reason for the
/// last recovery action, and what became of the second processor.
///
/// It is kept in RAM that holds random contents after power-on, so
/// [`from_words`](Self::from_words) takes nothing for granted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Record {
    count: u32,
    reason: u32,
    hold: Hold,
}

impl Record {
    /// The number of words that a record occupies.
    pub const WORDS: usize = 5;

    /// The failed starts after which the next one enters download mode.
    pub const FAILED_START_LIMIT: u32 = 3;

    const FRESH: Self = Self {
        count: 0,
        reason: 0,
        hold: Hold {
            has_failed: false,
            found_running: false,
        },
    };

    /// Returns the record that the core writes before it enters download mode.
    /// Its count is 0, so the next start is not sent back.
    #[must_use]
    pub const fn entering_download_mode(reason: Reason) -> Self {
        Self {
            reason: reason.number(),
            ..Self::FRESH
        }
    }

    /// Returns the same record with what is known about the second processor.
    #[must_use]
    pub const fn with_hold(self, hold: Hold) -> Self {
        Self { hold, ..self }
    }

    /// Reads a record, and returns `None` for any words that are not one.
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, _, count, reason, _] = words;
        let record = Self {
            count,
            reason: reason & !(HOLD_FAILED | FOUND_RUNNING),
            hold: Hold {
                has_failed: reason & HOLD_FAILED != 0,
                found_running: reason & FOUND_RUNNING != 0,
            },
        };
        (count <= Self::FAILED_START_LIMIT && record.to_words() == words).then_some(record)
    }

    /// Returns the words of the record, the last of which is the checksum of the others.
    #[must_use]
    pub fn to_words(self) -> [u32; Self::WORDS] {
        let flag = |is_set: bool, bit: u32| if is_set { bit } else { 0 };
        let reason = self.reason
            | flag(self.hold.has_failed, HOLD_FAILED)
            | flag(self.hold.found_running, FOUND_RUNNING);
        let body = [MARKER, LAYOUT_VERSION, self.count, reason];
        let checksum = body.into_iter().fold(CHECKSUM_SEED, update_checksum);
        let [marker, version, count, reason] = body;
        [marker, version, count, reason, checksum]
    }

    /// Returns the number of starts since the counter was cleared.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.count
    }

    /// Returns the number of the [`Reason`] for the last recovery action, or 0
    /// when there was none.
    #[must_use]
    pub const fn reason(self) -> u32 {
        self.reason
    }

    /// Returns what the core has found out about the second processor.
    #[must_use]
    pub const fn hold(self) -> Hold {
        self.hold
    }

    /// Returns the same record with count 0.
    #[must_use]
    pub const fn cleared(self) -> Self {
        Self { count: 0, ..self }
    }

    const fn start(self) -> StartDecision {
        if self.count >= Self::FAILED_START_LIMIT {
            StartDecision::EnterDownloadMode(Reason::FailedStarts)
        } else {
            StartDecision::Run(Self {
                count: self.count + 1,
                ..self
            })
        }
    }
}

/// The checksum of a record before its first word.
pub(crate) const CHECKSUM_SEED: u32 = 0x5aa5_c33c;

/// Adds a word of a record to its checksum.
#[expect(
    clippy::inline_always,
    reason = "the firmware calls it from RAM while the clock of the flash changes"
)]
#[inline(always)]
pub(crate) const fn update_checksum(checksum: u32, word: u32) -> u32 {
    let product = (checksum ^ word).wrapping_mul(0x9e37_79b1);
    product ^ (product >> 15)
}
