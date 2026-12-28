use crate::{
    LoadReport, Step,
    sysex::{MESSAGE_BYTES, MESSAGE_HEADER, join, join_pair, split},
};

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
pub const STATUS_BYTES: usize = 44;

const NO_BATTERY: [u8; 2] = [0x7f; 2];
const LAST_BATTERY_COUNT: u16 = 1023;
const EXTERNAL_POWER: u8 = 1;
const CHARGER_ENABLED: u8 = 1 << 1;
const CHARGE_FULL: u8 = 1 << 2;
const RAM_CODE_REFUSED: u8 = 1 << 3;
const HOLD_FAILED: u8 = 1 << 4;
const TEST_BUILD: u8 = 1 << 5;
const SUPPLY_READ: u8 = 1 << 6;

/// The supply flags of the chip.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware fills every field, and the message has no others"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupplyFlags {
    /// The external supply of 5 V is present.
    pub external_power: bool,
    /// The charger is enabled.
    pub charger_enabled: bool,
    /// The charger reports a full battery.
    pub charge_full: bool,
}

/// What the firmware tells about its clock, its supply, and itself in the answer to a
/// status request.
#[expect(
    clippy::exhaustive_structs,
    reason = "the firmware fills every field, and another set needs another version"
)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a flag of the message, and none depends on another one"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusReport {
    /// Whether the firmware switched the clock. It found the clock switched otherwise.
    pub has_switched_clock: bool,
    /// The measured clock in units of 0.1 MHz.
    pub clock_tenths_of_mhz: u16,
    /// The last battery count, if there is a reading.
    pub battery: Option<u16>,
    /// The supply flags, if they could be read.
    pub supply: Option<SupplyFlags>,
    /// Whether the firmware obeys the [`TestCommand`]s.
    pub is_test_build: bool,
    /// Whether the firmware runs without its sounds, because the processor may not run code
    /// from their place in RAM.
    pub has_refused_ram_code: bool,
    /// Whether the boot record says that a hold of the second processor has failed, so it may
    /// still run.
    pub has_failed_hold: bool,
    /// The seconds since the main loop started.
    pub uptime_s: u32,
}

impl StatusReport {
    /// The length of the report in a message.
    pub const BYTES: usize = 9;

    /// The largest uptime that a message holds. It stays there after about 24 days.
    pub const MAX_UPTIME_S: u32 = (1 << 21) - 1;

    /// Returns the report in bytes of 7 bits, with the higher ones first. A number that
    /// is too large becomes the largest one that fits.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::StatusReport;
    ///
    /// let report = StatusReport {
    ///     has_switched_clock: true,
    ///     clock_tenths_of_mhz: 3201,
    ///     battery: Some(612),
    ///     supply: None,
    ///     is_test_build: false,
    ///     has_refused_ram_code: false,
    ///     has_failed_hold: false,
    ///     uptime_s: 200,
    /// };
    /// assert_eq!(report.to_bytes(), [1, 25, 1, 4, 100, 0, 0, 1, 72]);
    /// assert_eq!(StatusReport::from_bytes(report.to_bytes()), Some(report));
    /// ```
    #[must_use]
    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let [clock_high, clock_low] = split(self.clock_tenths_of_mhz.into());
        let [battery_high, battery_low] = self.battery.map_or(NO_BATTERY, |count| {
            split(count.min(LAST_BATTERY_COUNT).into())
        });
        let flag = |is_set: bool, bit: u8| if is_set { bit } else { 0 };
        let supply = self.supply.map_or(0, |supply| {
            SUPPLY_READ
                | flag(supply.external_power, EXTERNAL_POWER)
                | flag(supply.charger_enabled, CHARGER_ENABLED)
                | flag(supply.charge_full, CHARGE_FULL)
        });
        let [uptime_high, uptime_middle, uptime_low] = split(self.uptime_s);
        [
            if self.has_switched_clock { 1 } else { 2 },
            clock_high,
            clock_low,
            battery_high,
            battery_low,
            supply
                | flag(self.is_test_build, TEST_BUILD)
                | flag(self.has_refused_ram_code, RAM_CODE_REFUSED)
                | flag(self.has_failed_hold, HOLD_FAILED),
            uptime_high,
            uptime_middle,
            uptime_low,
        ]
    }

    /// Returns the report that [`to_bytes`](Self::to_bytes) gave, or nothing for bytes
    /// that it never gives.
    #[must_use]
    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Option<Self> {
        let [
            clock,
            clock_high,
            clock_low,
            battery_high,
            battery_low,
            flags,
            uptime_high,
            uptime_middle,
            uptime_low,
        ] = bytes;
        let battery = [battery_high, battery_low];
        let is_set = |bit: u8| flags & bit != 0;
        let report = Self {
            has_switched_clock: clock == 1,
            clock_tenths_of_mhz: join_pair([clock_high, clock_low]),
            battery: (battery != NO_BATTERY).then(|| join_pair(battery)),
            supply: is_set(SUPPLY_READ).then(|| SupplyFlags {
                external_power: is_set(EXTERNAL_POWER),
                charger_enabled: is_set(CHARGER_ENABLED),
                charge_full: is_set(CHARGE_FULL),
            }),
            is_test_build: is_set(TEST_BUILD),
            has_refused_ram_code: is_set(RAM_CODE_REFUSED),
            has_failed_hold: is_set(HOLD_FAILED),
            uptime_s: join([0, uptime_high, uptime_middle, uptime_low]),
        };
        (report.to_bytes() == bytes).then_some(report)
    }
}

/// Returns the answer to [`STATUS_MESSAGE`], which holds both reports after its version.
#[must_use]
pub fn status_answer(report: StatusReport, load: LoadReport) -> [u8; STATUS_BYTES] {
    const {
        assert!(
            STATUS_BYTES == MESSAGE_HEADER.len() + 2 + StatusReport::BYTES + LoadReport::BYTES + 1
        );
    };
    let mut answer = [0xf7; STATUS_BYTES];
    let bytes = MESSAGE_HEADER
        .into_iter()
        .chain([STATUS_ANSWER, STATUS_VERSION])
        .chain(report.to_bytes())
        .chain(load.to_bytes());
    for (place, byte) in answer.iter_mut().zip(bytes) {
        *place = byte;
    }
    answer
}

/// A command that only a test build obeys, most of them by failing on purpose.
///
/// The commands of the steps for the second processor work only while the count of starts is
/// 0, and every one of them first lets the watchdog reset the chip.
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
    /// Carries out a step of the test of the second processor.
    SecondCore(Step),
    /// Times single instructions, the interrupt, and the counters of the processor.
    TimeInstructions,
}

impl TestCommand {
    /// How long [`HoldMainLoop`](Self::HoldMainLoop) holds the main loop.
    pub const HOLD_SECONDS: u32 = 4;

    /// Every command.
    pub const ALL: [Self; 15] = [
        Self::StopMainLoop,
        Self::HoldMainLoop,
        Self::StopAudio,
        Self::StopMasked,
        Self::Panic,
        Self::FailStartsStopped,
        Self::FailStartsWithoutUsb,
        Self::PlayDemo,
        Self::SecondCore(Step::Retention),
        Self::SecondCore(Step::Hold),
        Self::SecondCore(Step::Reset),
        Self::SecondCore(Step::EndlessWork),
        Self::SecondCore(Step::Fault),
        Self::SecondCore(Step::BothCores),
        Self::TimeInstructions,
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
            Self::SecondCore(Step::Retention) => 0x18,
            Self::SecondCore(Step::Hold) => 0x19,
            Self::SecondCore(Step::Reset) => 0x1a,
            Self::SecondCore(Step::EndlessWork) => 0x1b,
            Self::SecondCore(Step::Fault) => 0x1c,
            Self::SecondCore(Step::BothCores) => 0x1d,
            Self::TimeInstructions => 0x1e,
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

pub(crate) const fn own_message(command: u8) -> [u8; MESSAGE_BYTES] {
    let [start, manufacturer, v, b] = MESSAGE_HEADER;
    [start, manufacturer, v, b, command, 0xf7]
}
