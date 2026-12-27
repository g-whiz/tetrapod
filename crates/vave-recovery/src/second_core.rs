const MARKER: u32 = u32::from_le_bytes(*b"VBSC");
const CHECK: u32 = 0x69c3_5a96;
const HOLD: u32 = 1 << 1;

/// The control register of the second processor, `0x01eee004`, as a start of a test build
/// found it. It shows whether the reset before that start left the processor held.
///
/// The firmware leaves it in RAM that keeps its contents over a reset.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecondCore {
    /// The word of the register.
    pub control: u32,
}

impl SecondCore {
    /// The number of words that the record occupies.
    pub const WORDS: usize = 3;

    /// The address of the record, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f0e0;

    /// Returns whether the processor was held.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::SecondCore;
    ///
    /// assert!(SecondCore { control: 0x0100_0002 }.is_held());
    /// assert!(!SecondCore { control: 0x0100_0000 }.is_held());
    /// ```
    #[must_use]
    pub const fn is_held(self) -> bool {
        self.control & HOLD != 0
    }

    /// Reads the record, and returns `None` for any words that are not one.
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, control, _] = words;
        let record = Self { control };
        (record.to_words() == words).then_some(record)
    }

    /// Returns the words of the record, the last of which covers the register.
    #[must_use]
    pub const fn to_words(self) -> [u32; Self::WORDS] {
        [MARKER, self.control, self.control.rotate_left(16) ^ CHECK]
    }
}
