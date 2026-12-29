use core::ops::Range;

use crate::record::{CHECKSUM_SEED, update_checksum};

const MARKER: u32 = u32::from_le_bytes(*b"VBPC");

/// The two windows of addresses from which the processor may run code, as a start of a test
/// build found them, and the place of its code in RAM.
///
/// The firmware leaves them in RAM that keeps its contents over a reset.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeWindows {
    /// The first and the last address of each window. They are the registers `0x01eee384` and
    /// `0x01eee380`, and then `0x01eee38c` and `0x01eee388`.
    pub windows: [[u32; 2]; 2],
    /// The first address of the code in RAM, and the one behind its end.
    pub code: [u32; 2],
}

impl CodeWindows {
    /// The number of words that the record occupies.
    pub const WORDS: usize = 8;

    /// The address of the record, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f0c0;

    /// Returns whether one window holds all of the code in RAM.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::CodeWindows;
    ///
    /// let mut found = CodeWindows {
    ///     windows: [[0, 0x07ff_ffff]; 2],
    ///     code: [0x01c6_0000, 0x01c7_0000],
    /// };
    /// assert!(found.allow_code());
    /// found.windows = [[0x0200_0120, 0x0209_0000]; 2];
    /// assert!(!found.allow_code());
    /// ```
    #[must_use]
    pub fn allow_code(&self) -> bool {
        let [start, end] = self.code;
        self.allow(start..end)
    }

    /// Returns whether one window holds all of `code`.
    #[must_use]
    pub fn allow(&self, code: Range<u32>) -> bool {
        self.windows
            .iter()
            .any(|[first, last]| *first <= code.start && code.end.saturating_sub(1) <= *last)
    }

    /// Reads the record, and returns `None` for any words that are not one.
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, start, end, first, last, second_first, second_last, _] = words;
        let record = Self {
            windows: [[first, last], [second_first, second_last]],
            code: [start, end],
        };
        (record.to_words() == words).then_some(record)
    }

    /// Returns the words of the record, the last of which is the checksum of the others.
    #[must_use]
    pub fn to_words(self) -> [u32; Self::WORDS] {
        let [[first, last], [second_first, second_last]] = self.windows;
        let [start, end] = self.code;
        let content = [MARKER, start, end, first, last, second_first, second_last];
        let checksum = content.into_iter().fold(CHECKSUM_SEED, update_checksum);
        let [marker, start, end, first, last, second_first, second_last] = content;
        [
            marker,
            start,
            end,
            first,
            last,
            second_first,
            second_last,
            checksum,
        ]
    }
}
