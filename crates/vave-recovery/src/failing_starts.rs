const STOPPED: u32 = u32::from_le_bytes(*b"VBFS");
const WITHOUT_USB: u32 = u32::from_le_bytes(*b"VBNU");
const CHECK: u32 = 0x3c5a_a5c3;

/// The way in which a start of a test build is told to fail.
#[expect(
    clippy::exhaustive_enums,
    reason = "a test build carries out every failure, and a host describes each"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartFailure {
    /// The start stops.
    Stopped,
    /// The firmware runs without its USB device.
    WithoutUsb,
}

/// The starts of a test build that are still to fail, which it keeps in RAM over
/// a reset.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailingStarts {
    /// How they fail.
    pub failure: StartFailure,
    /// How many are left, at most [`MAX_STARTS`](Self::MAX_STARTS).
    pub left: u32,
}

impl FailingStarts {
    /// The number of words that the record occupies.
    pub const WORDS: usize = 3;

    /// The address of the record, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f100;

    /// The starts that one test command makes fail.
    pub const MAX_STARTS: u32 = 3;

    /// Reads the record, and returns `None` for any words that are not one.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::{FailingStarts, StartFailure};
    ///
    /// let record = FailingStarts {
    ///     failure: StartFailure::Stopped,
    ///     left: 2,
    /// };
    /// assert_eq!(FailingStarts::from_words(record.to_words()), Some(record));
    /// assert_eq!(FailingStarts::from_words([0; FailingStarts::WORDS]), None);
    /// ```
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [marker, left, _] = words;
        let failure = match marker {
            STOPPED => StartFailure::Stopped,
            WITHOUT_USB => StartFailure::WithoutUsb,
            _ => return None,
        };
        let record = Self { failure, left };
        (left <= Self::MAX_STARTS && record.to_words() == words).then_some(record)
    }

    /// Returns the words of the record, the last of which covers the number.
    #[must_use]
    pub const fn to_words(self) -> [u32; Self::WORDS] {
        let marker = match self.failure {
            StartFailure::Stopped => STOPPED,
            StartFailure::WithoutUsb => WITHOUT_USB,
        };
        [marker, self.left, self.left.rotate_left(16) ^ CHECK]
    }
}
