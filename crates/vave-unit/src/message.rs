use core::fmt::{self, Display, Formatter};

use vave_recovery::{
    APP_ANSWER, APP_ANSWER_CONTENT, KEEP_ALIVE_ANSWER, KEEP_ALIVE_MESSAGE, LoadReport,
    MESSAGE_BYTES, MESSAGE_HEADER, Reason, Record, STATUS_ANSWER, STATUS_MESSAGE, STATUS_VERSION,
    TestCommand, interface,
};

const KEEP_ALIVE_VERSION: u8 = interface::VERSION.to_le_bytes()[0];
/// The version whose answer ends after the uptime, which older builds send.
const STATUS_VERSION_WITHOUT_LOAD: u8 = 1;
const FAILED_START_LIMIT: u8 = Record::FAILED_START_LIMIT.to_le_bytes()[0];
const HIGHEST_BATTERY_COUNT: u16 = 1023;

/// An answer whose length, version, or values the firmware never sends.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Damaged;

/// An answer of the firmware to a fixed request.
pub(crate) trait Answer: Sized {
    /// The message that asks for the answer.
    const REQUEST: [u8; MESSAGE_BYTES];

    /// Reads a whole `SysEx` message, and returns `None` when it is no answer to
    /// this request.
    fn read(message: &[u8]) -> Option<Result<Self, Damaged>>;
}

/// Finds a test command by the name that the command line uses.
pub(crate) fn test_command(name: &str) -> Option<TestCommand> {
    TestCommand::ALL
        .into_iter()
        .find(|command| test_command_name(*command) == name)
}

pub(crate) const fn test_command_name(command: TestCommand) -> &'static str {
    match command {
        TestCommand::StopMainLoop => "stop-main-loop",
        TestCommand::HoldMainLoop => "hold-main-loop",
        TestCommand::StopAudio => "stop-audio",
        TestCommand::StopMasked => "stop-masked",
        TestCommand::Panic => "panic",
        TestCommand::FailStartsStopped => "fail-starts-stopped",
        TestCommand::FailStartsWithoutUsb => "fail-starts-without-usb",
        TestCommand::PlayDemo => "play-demo",
    }
}

/// How the firmware came to run at 320 MHz.
#[derive(Clone, Copy, Debug)]
enum ClockStart {
    Switched,
    FoundSwitched,
}

/// The supply flags of the chip.
#[derive(Clone, Copy, Debug)]
struct Supply {
    external_power: bool,
    charger_enabled: bool,
    charge_full: bool,
}

/// The answer to a status request.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Status {
    clock: ClockStart,
    clock_tenths_of_mhz: u16,
    battery: Option<u16>,
    supply: Option<Supply>,
    uptime_s: u32,
    load: Option<LoadReport>,
}

impl Status {
    fn from_body(body: &[u8]) -> Option<Self> {
        let (values, load) = match body {
            [STATUS_VERSION_WITHOUT_LOAD, values @ ..] => (values, None),
            [STATUS_VERSION, rest @ ..] => {
                let (values, load) = rest.split_last_chunk()?;
                (values, Some(LoadReport::from_bytes(*load)?))
            }
            _ => return None,
        };
        let &[
            clock,
            clock_high,
            clock_low,
            battery_high,
            battery_low,
            supply,
            seconds_high,
            seconds_middle,
            seconds_low,
        ] = values
        else {
            return None;
        };
        Some(Self {
            clock: match clock {
                1 => ClockStart::Switched,
                2 => ClockStart::FoundSwitched,
                _ => return None,
            },
            clock_tenths_of_mhz: fourteen_bits(clock_high, clock_low),
            battery: match (battery_high, battery_low) {
                (0x7f, 0x7f) => None,
                (high, low) => {
                    let count = fourteen_bits(high, low);
                    if count > HIGHEST_BATTERY_COUNT {
                        return None;
                    }
                    Some(count)
                }
            },
            supply: match supply {
                0 => None,
                0x40..=0x47 => Some(Supply {
                    external_power: supply & 1 != 0,
                    charger_enabled: supply & 1 << 1 != 0,
                    charge_full: supply & 1 << 2 != 0,
                }),
                _ => return None,
            },
            uptime_s: u32::from(seconds_high) << 14
                | u32::from(fourteen_bits(seconds_middle, seconds_low)),
            load,
        })
    }
}

impl Status {
    /// Returns the time since the start of the firmware.
    pub(crate) const fn uptime_s(self) -> u32 {
        self.uptime_s
    }
}

impl Answer for Status {
    const REQUEST: [u8; MESSAGE_BYTES] = STATUS_MESSAGE;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        Some(Self::from_body(body(message, STATUS_ANSWER)?).ok_or(Damaged))
    }
}

impl Display for Status {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let clock = match self.clock {
            ClockStart::Switched => "switched",
            ClockStart::FoundSwitched => "found-switched",
        };
        let tenths = self.clock_tenths_of_mhz;
        writeln!(formatter, "clock = {clock}")?;
        writeln!(formatter, "clock_mhz = {}.{}", tenths / 10, tenths % 10)?;
        match self.battery {
            Some(count) => writeln!(formatter, "battery = {count}"),
            None => writeln!(formatter, "battery = unknown"),
        }?;
        let flag = |read: fn(Supply) -> bool| {
            self.supply
                .map_or("unknown", |supply| yes_or_no(read(supply)))
        };
        writeln!(
            formatter,
            "external_power = {}",
            flag(|supply| supply.external_power)
        )?;
        writeln!(
            formatter,
            "charger_enabled = {}",
            flag(|supply| supply.charger_enabled)
        )?;
        writeln!(
            formatter,
            "charge_full = {}",
            flag(|supply| supply.charge_full)
        )?;
        writeln!(formatter, "uptime_s = {}", self.uptime_s)?;
        let Some(load) = self.load else {
            return Ok(());
        };
        writeln!(formatter, "block_mean_permille = {}", load.mean_permille)?;
        writeln!(
            formatter,
            "block_slowest_permille = {}",
            load.slowest_permille
        )?;
        writeln!(formatter, "late_blocks = {}", load.late_blocks)?;
        writeln!(formatter, "pictures_per_s = {}", load.pictures)?;
        writeln!(formatter, "display = {}", yes_or_no(load.has_display))?;
        writeln!(formatter, "blocks = {}", load.blocks)?;
        let [first, second, third, fourth] = load.values;
        writeln!(formatter, "values = {first} {second} {third} {fourth}")
    }
}

/// The answer to the command that asks for the number of blocks, which only a test build
/// obeys.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blocks(u32);

impl Blocks {
    const COMMAND: u8 = 0x40;

    fn from_body(body: &[u8]) -> Option<Self> {
        let content: &[u8; APP_ANSWER_CONTENT] = body.try_into().ok()?;
        let [
            Self::COMMAND,
            count @ ..,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ] = content
        else {
            return None;
        };
        let _: &[u8; 4] = count;
        let count = count.iter();
        Some(Self(count.fold(0, |sum, &byte| sum << 7 | u32::from(byte))))
    }
}

impl Answer for Blocks {
    const REQUEST: [u8; MESSAGE_BYTES] = [0xf0, 0x7d, 0x56, 0x42, Self::COMMAND, 0xf7];

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        Some(Self::from_body(body(message, APP_ANSWER)?).ok_or(Damaged))
    }
}

impl Display for Blocks {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "blocks = {}", self.0)
    }
}

/// The answer to a keep-alive message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeepAlive {
    reset_cause: u8,
    system_reset_cause: u8,
    pub(crate) boot_count: u8,
    pub(crate) reason: u8,
    record_written: bool,
}

impl KeepAlive {
    /// Returns whether P33 register `0x12` names the watchdog.
    pub(crate) const fn is_watchdog_reset(self) -> bool {
        self.reset_cause & 1 << 2 != 0
    }

    fn from_body(body: &[u8]) -> Option<Self> {
        match *body {
            [
                KEEP_ALIVE_VERSION,
                reset_cause,
                system_reset_cause,
                boot_count @ ..=FAILED_START_LIMIT,
                reason,
                lost @ ..=1,
            ] => Some(Self {
                reset_cause,
                system_reset_cause,
                boot_count,
                reason,
                record_written: lost == 0,
            }),
            _ => None,
        }
    }
}

impl Answer for KeepAlive {
    const REQUEST: [u8; MESSAGE_BYTES] = KEEP_ALIVE_MESSAGE;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        Some(Self::from_body(body(message, KEEP_ALIVE_ANSWER)?).ok_or(Damaged))
    }
}

impl Display for KeepAlive {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let reset = causes(
            self.reset_cause,
            &[
                (0, "power-on"),
                (2, "watchdog"),
                (6, "reset through PR_PWR"),
            ],
        );
        let system = causes(
            self.system_reset_cause,
            &[(0, "power-on"), (5, "core reset")],
        );
        writeln!(formatter, "reset_cause = 0x{:02x}", self.reset_cause)?;
        writeln!(formatter, "reset_cause_text = {reset}")?;
        writeln!(
            formatter,
            "system_reset_cause = 0x{:02x}",
            self.system_reset_cause
        )?;
        writeln!(formatter, "system_reset_cause_text = {system}")?;
        writeln!(formatter, "boot_count = {}", self.boot_count)?;
        writeln!(formatter, "boot_reason = {}", self.reason)?;
        writeln!(
            formatter,
            "boot_reason_text = {}",
            reason_text(self.reason.into())
        )?;
        writeln!(
            formatter,
            "boot_record_written = {}",
            yes_or_no(self.record_written)
        )
    }
}

/// Describes the number that stands for a [`Reason`].
pub(crate) fn reason_text(number: u32) -> &'static str {
    const REASONS: [Reason; 6] = [
        Reason::Message,
        Reason::FailedStarts,
        Reason::KeepAlive,
        Reason::RecKey,
        Reason::LostRecord,
        Reason::Watchdog,
    ];
    if number == 0 {
        return "none yet";
    }
    match REASONS.into_iter().find(|reason| reason.number() == number) {
        Some(Reason::Message) => "a host sent the message for download mode",
        Some(Reason::FailedStarts) => "three starts in a row failed",
        Some(Reason::KeepAlive) => "no keep-alive message came in time",
        Some(Reason::RecKey) => "REC was held at the start",
        Some(Reason::LostRecord) => "a watchdog reset left no valid boot record",
        Some(Reason::Watchdog) => "the watchdog did not start",
        None => "not a known reason",
    }
}

pub(crate) const fn yes_or_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// Returns what stands between the command and the end of a message of this
/// project.
fn body(message: &[u8], command: u8) -> Option<&[u8]> {
    match message.strip_prefix(&MESSAGE_HEADER)? {
        [found, body @ .., 0xf7] if *found == command => Some(body),
        _ => None,
    }
}

fn fourteen_bits(high: u8, low: u8) -> u16 {
    u16::from(high) << 7 | u16::from(low)
}

fn causes(bits: u8, names: &[(u8, &str)]) -> String {
    let found: Vec<_> = (0..8)
        .filter(|bit| bits & 1 << bit != 0)
        .map(|bit| {
            names
                .iter()
                .find(|(named, _)| *named == bit)
                .map_or_else(|| format!("bit {bit}"), |(_, name)| (*name).to_owned())
        })
        .collect();
    if found.is_empty() {
        "none".to_owned()
    } else {
        found.join(", ")
    }
}
