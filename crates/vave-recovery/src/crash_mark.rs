/// Why the last run of the firmware stopped itself, for the next start to report.
///
/// It lies in RAM that keeps its contents over a reset. The start that reads it clears it. A
/// stop by the watchdog alone leaves none.
#[expect(
    clippy::exhaustive_enums,
    reason = "a new cause is a new number, which the host has to know"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashMark {
    /// The program panicked on the first processor.
    Panic,
    /// The service interrupt no longer came.
    LostInterrupt,
    /// The first processor took an exception, and would have gone on at this address.
    Exception(u32),
}

impl CrashMark {
    /// The number of words: [`MARKER`](Self::MARKER), the cause, and the address, which is 0
    /// for a cause without one.
    pub const WORDS: usize = 3;

    /// The address of the words, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f190;

    /// The word that shows that a cause follows.
    pub const MARKER: u32 = u32::from_le_bytes(*b"VBCR");

    /// The cause of an [`Exception`](Self::Exception), for code that writes the words itself.
    pub const EXCEPTION: u32 = 3;

    const PANIC: u32 = 1;
    const LOST_INTERRUPT: u32 = 2;

    /// The largest number that names no cause. The bits above it hold the cause in a
    /// [`number`](Self::number), and those below it the address.
    pub const LARGEST_WITHOUT_CAUSE: u32 = (1 << Self::CAUSE_BIT) - 1;

    const CAUSE_BIT: u32 = 26;

    /// Returns the number that a status message carries. It is larger than
    /// [`LARGEST_WITHOUT_CAUSE`](Self::LARGEST_WITHOUT_CAUSE) and fits into 28 bits. An address
    /// that is too large becomes the largest one that fits.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::CrashMark;
    ///
    /// assert_eq!(CrashMark::Panic.number(), 0x0400_0000);
    /// assert_eq!(CrashMark::Exception(0).number(), 0x0c00_0000);
    /// ```
    #[must_use]
    pub const fn number(self) -> u32 {
        let [_, cause, address] = self.to_words();
        let address = if address > Self::LARGEST_WITHOUT_CAUSE {
            Self::LARGEST_WITHOUT_CAUSE
        } else {
            address
        };
        cause << Self::CAUSE_BIT | address
    }

    /// Returns the words of the mark.
    #[must_use]
    pub const fn to_words(self) -> [u32; Self::WORDS] {
        let (cause, address) = match self {
            Self::Panic => (Self::PANIC, 0),
            Self::LostInterrupt => (Self::LOST_INTERRUPT, 0),
            Self::Exception(address) => (Self::EXCEPTION, address),
        };
        [Self::MARKER, cause, address]
    }

    /// Returns the mark that these words hold, or `None` if they hold none.
    #[must_use]
    pub const fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        match words {
            [Self::MARKER, Self::PANIC, _] => Some(Self::Panic),
            [Self::MARKER, Self::LOST_INTERRUPT, _] => Some(Self::LostInterrupt),
            [Self::MARKER, Self::EXCEPTION, address] => Some(Self::Exception(address)),
            _ => None,
        }
    }
}
