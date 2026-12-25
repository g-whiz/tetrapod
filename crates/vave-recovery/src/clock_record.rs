use crate::record::{CHECKSUM_SEED, update_checksum};

const MARKER: u32 = u32::from_le_bytes(*b"VBCK");
const LAYOUT_VERSION: u32 = 1;

/// How the switch of the clock to 320 MHz ended.
#[expect(
    clippy::exhaustive_enums,
    reason = "a host describes every result, and a new one must not go unnoticed"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockResult {
    /// The firmware switched the clock.
    Switched,
    /// The clock had been switched before.
    FoundSwitched,
    /// The switch began and did not end.
    Unfinished,
    /// The registers match no known state.
    UnknownState,
    /// The first write of the switch did not read back.
    FirstWriteLost,
    /// The second write of the switch did not read back.
    SecondWriteLost,
    /// The third write of the switch did not read back.
    ThirdWriteLost,
    /// The fourth write of the switch did not read back.
    FourthWriteLost,
    /// The fifth write of the switch did not read back.
    FifthWriteLost,
    /// The crystal counter stood still in the first wait.
    FirstWaitStopped,
    /// The crystal counter stood still in the second wait.
    SecondWaitStopped,
    /// The registers are wrong after the switch.
    WrongState,
    /// The measured speed is not 320 MHz.
    WrongSpeed,
}

impl ClockResult {
    /// Every result.
    pub const ALL: [Self; 13] = [
        Self::Switched,
        Self::FoundSwitched,
        Self::Unfinished,
        Self::UnknownState,
        Self::FirstWriteLost,
        Self::SecondWriteLost,
        Self::ThirdWriteLost,
        Self::FourthWriteLost,
        Self::FifthWriteLost,
        Self::FirstWaitStopped,
        Self::SecondWaitStopped,
        Self::WrongState,
        Self::WrongSpeed,
    ];

    /// Returns the number that stands for the result in the record.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::Switched => 0x01,
            Self::FoundSwitched => 0x02,
            Self::Unfinished => 0x03,
            Self::UnknownState => 0x10,
            Self::FirstWriteLost => 0x20,
            Self::SecondWriteLost => 0x21,
            Self::ThirdWriteLost => 0x22,
            Self::FourthWriteLost => 0x23,
            Self::FifthWriteLost => 0x24,
            Self::FirstWaitStopped => 0x30,
            Self::SecondWaitStopped => 0x31,
            Self::WrongState => 0x40,
            Self::WrongSpeed => 0x50,
        }
    }

    /// Returns the result that a number stands for, if there is one.
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|result| result.number() == number)
    }
}

/// What the switch of the clock leaves in RAM that keeps its contents over a
/// reset.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockRecord {
    /// The number of the [`ClockResult`]. A record of another build may hold an
    /// unknown one.
    pub result: u32,
    /// The ticks of the 24 MHz crystal in which the processor made the additions
    /// of the speed check, or 0 when it did not get there.
    pub ticks: u32,
    /// The registers that set the clock, as the firmware found them. They are
    /// those at `0x10008`, `0x1000c`, `0x10014`, `0x119a0`, `0x119a4`, `0x119a8`,
    /// and `0x119ac`.
    pub registers: [u32; 7],
}

impl ClockRecord {
    /// The number of words that a record occupies.
    pub const WORDS: usize = 12;

    /// The address of the record, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f080;

    /// Reads a record, and returns `None` for any words that are not one.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::{ClockRecord, ClockResult};
    ///
    /// let record = ClockRecord {
    ///     result: ClockResult::Switched.number(),
    ///     ticks: 2458,
    ///     registers: [0; 7],
    /// };
    /// assert_eq!(ClockRecord::from_words(record.to_words()), Some(record));
    /// assert_eq!(ClockRecord::from_words([0; ClockRecord::WORDS]), None);
    /// ```
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, _, result, ticks, registers @ .., _] = words;
        let record = Self {
            result,
            ticks,
            registers,
        };
        (record.to_words() == words).then_some(record)
    }

    /// Returns the words of the record, the last of which is the checksum of the others.
    #[must_use]
    pub fn to_words(self) -> [u32; Self::WORDS] {
        let mut words = [0; Self::WORDS];
        let mut places = words.iter_mut();
        self.for_each_word(|word| {
            if let Some(place) = places.next() {
                *place = word;
            }
        });
        words
    }

    /// Calls `write` with each word of the record in turn. Unlike
    /// [`to_words`](Self::to_words), it needs no copy of the whole record, which
    /// would be a call of a function in flash.
    #[expect(
        clippy::inline_always,
        reason = "the firmware calls it from RAM while the clock of the flash changes"
    )]
    #[inline(always)]
    pub fn for_each_word(&self, mut write: impl FnMut(u32)) {
        let head = [MARKER, LAYOUT_VERSION, self.result, self.ticks];
        let mut checksum = CHECKSUM_SEED;
        for &word in head.iter().chain(&self.registers) {
            checksum = update_checksum(checksum, word);
            write(word);
        }
        write(checksum);
    }
}
