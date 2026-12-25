use crate::sysex::{MESSAGE_BYTES, MESSAGE_HEADER};

/// Asks any FM-1 to enter download mode.
pub const DOWNLOAD_MESSAGE: [u8; MESSAGE_BYTES] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

/// Asks for the answer that starts with [`KEEP_ALIVE_ANSWER`], and restarts the
/// time limit of the keep-alive timer.
pub const KEEP_ALIVE_MESSAGE: [u8; MESSAGE_BYTES] = own_message(0x01);

/// The command in the answer to [`KEEP_ALIVE_MESSAGE`].
pub const KEEP_ALIVE_ANSWER: u8 = 0x02;

/// Asks for the answer that starts with [`STATUS_ANSWER`].
pub const STATUS_MESSAGE: [u8; MESSAGE_BYTES] = own_message(0x03);

/// The command in the answer to [`STATUS_MESSAGE`].
pub const STATUS_ANSWER: u8 = 0x04;

/// The version of the answer to [`STATUS_MESSAGE`], which follows the command.
pub const STATUS_VERSION: u8 = 2;

/// The length of the answer to [`STATUS_MESSAGE`].
pub const STATUS_BYTES: usize = 24;

/// A command that only a test build obeys, most of them by failing on purpose.
#[expect(
    clippy::exhaustive_enums,
    reason = "a test build obeys every command, and a host names each"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestCommand {
    /// Stops the main loop.
    StopMainLoop,
    /// Holds the main loop for less time than the watchdog allows.
    HoldMainLoop,
    /// Stops the progress reports of the audio path.
    StopAudio,
    /// Stops with interrupts masked.
    StopMasked,
    /// Panics.
    Panic,
    /// Makes the next starts stop.
    FailStartsStopped,
    /// Makes the next starts run without USB.
    FailStartsWithoutUsb,
    /// Plays the demo song, which breaks nothing.
    PlayDemo,
}

impl TestCommand {
    /// How long [`HoldMainLoop`](Self::HoldMainLoop) holds the main loop.
    pub const HOLD_SECONDS: u32 = 4;

    /// Every command.
    pub const ALL: [Self; 8] = [
        Self::StopMainLoop,
        Self::HoldMainLoop,
        Self::StopAudio,
        Self::StopMasked,
        Self::Panic,
        Self::FailStartsStopped,
        Self::FailStartsWithoutUsb,
        Self::PlayDemo,
    ];

    /// Returns the message that carries the command.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::TestCommand;
    ///
    /// let message = TestCommand::Panic.message();
    /// assert_eq!(message, [0xf0, 0x7d, 0x56, 0x42, 0x14, 0xf7]);
    /// assert_eq!(TestCommand::from_message(message), Some(TestCommand::Panic));
    /// ```
    #[must_use]
    pub const fn message(self) -> [u8; MESSAGE_BYTES] {
        own_message(match self {
            Self::StopMainLoop => 0x10,
            Self::HoldMainLoop => 0x11,
            Self::StopAudio => 0x12,
            Self::StopMasked => 0x13,
            Self::Panic => 0x14,
            Self::FailStartsStopped => 0x15,
            Self::FailStartsWithoutUsb => 0x16,
            Self::PlayDemo => 0x17,
        })
    }

    /// Returns the command that a message carries, if it carries one.
    #[must_use]
    pub fn from_message(message: [u8; MESSAGE_BYTES]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|command| command.message() == message)
    }
}

const fn own_message(command: u8) -> [u8; MESSAGE_BYTES] {
    let [start, manufacturer, v, b] = MESSAGE_HEADER;
    [start, manufacturer, v, b, command, 0xf7]
}
