use core::fmt::{self, Display, Formatter};

use vave_recovery::{MESSAGE_BYTES, MESSAGE_HEADER, Reason, interface};

/// Asks any FM-1 to enter download mode.
pub(crate) const DOWNLOAD_MODE: [u8; MESSAGE_BYTES] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

const KEEP_ALIVE: [u8; MESSAGE_BYTES] = own_message(0x01);
const STATUS_REQUEST: [u8; MESSAGE_BYTES] = own_message(0x03);

const STATUS_VERSION: u8 = 1;
const KEEP_ALIVE_VERSION: u8 = interface::VERSION.to_le_bytes()[0];
const FAILED_START_LIMIT: u8 = 3;
const HIGHEST_BATTERY_COUNT: u16 = 1023;

const fn own_message(command: u8) -> [u8; MESSAGE_BYTES] {
    let [start, manufacturer, v, b] = MESSAGE_HEADER;
    [start, manufacturer, v, b, command, 0xf7]
}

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

/// A command that makes a test build fail on purpose.
#[derive(Clone, Copy, Debug)]
pub(crate) enum TestCommand {
    StopMainLoop,
    HoldMainLoop,
    StopAudio,
    StopMasked,
    Panic,
    FailStartsStopped,
    FailStartsWithoutUsb,
}

impl TestCommand {
    const ALL: [Self; 7] = [
        Self::StopMainLoop,
        Self::HoldMainLoop,
        Self::StopAudio,
        Self::StopMasked,
        Self::Panic,
        Self::FailStartsStopped,
        Self::FailStartsWithoutUsb,
    ];

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.name() == name)
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::StopMainLoop => "stop-main-loop",
            Self::HoldMainLoop => "hold-main-loop",
            Self::StopAudio => "stop-audio",
            Self::StopMasked => "stop-masked",
            Self::Panic => "panic",
            Self::FailStartsStopped => "fail-starts-stopped",
            Self::FailStartsWithoutUsb => "fail-starts-without-usb",
        }
    }

    pub(crate) const fn message(self) -> [u8; MESSAGE_BYTES] {
        own_message(match self {
            Self::StopMainLoop => 0x10,
            Self::HoldMainLoop => 0x11,
            Self::StopAudio => 0x12,
            Self::StopMasked => 0x13,
            Self::Panic => 0x14,
            Self::FailStartsStopped => 0x15,
            Self::FailStartsWithoutUsb => 0x16,
        })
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
}

impl Status {
    fn from_body(body: &[u8]) -> Option<Self> {
        let &[
            STATUS_VERSION,
            clock,
            clock_high,
            clock_low,
            battery_high,
            battery_low,
            supply,
            seconds_high,
            seconds_middle,
            seconds_low,
        ] = body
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
        })
    }
}

impl Answer for Status {
    const REQUEST: [u8; MESSAGE_BYTES] = STATUS_REQUEST;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        Some(Self::from_body(body(message, 0x04)?).ok_or(Damaged))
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
        writeln!(formatter, "uptime_s = {}", self.uptime_s)
    }
}

/// The answer to a keep-alive message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeepAlive {
    reset_cause: u8,
    system_reset_cause: u8,
    boot_count: u8,
    reason: u8,
    record_written: bool,
}

impl KeepAlive {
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
    const REQUEST: [u8; MESSAGE_BYTES] = KEEP_ALIVE;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        Some(Self::from_body(body(message, 0x02)?).ok_or(Damaged))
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
