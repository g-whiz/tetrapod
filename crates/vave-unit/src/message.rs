use core::fmt::{self, Display, Formatter};

use vave_recovery::{
    CrashMark, FLASH_ANSWER, FLASH_MESSAGE, FlashAnswer, KEEP_ALIVE_ANSWER, KEEP_ALIVE_MESSAGE,
    LoadReport, MESSAGE_BYTES, MESSAGE_HEADER, Reason, Record, SECOND_CORE_ANSWERS,
    SECOND_CORE_MESSAGES, SECTOR_ANSWER, SECTOR_MESSAGE, STATUS_ANSWER, STATUS_MESSAGE,
    STATUS_VERSION, SecondCoreAnswer, SectorAnswer, SectorState, StatusReport, Step, SupplyFlags,
    TestCommand, interface,
};

use crate::records::{MarkSource, write_last_stop};

const KEEP_ALIVE_VERSION: u8 = interface::ANSWER_VERSION.to_le_bytes()[0];
/// The version whose answer ends after the uptime, which older builds send.
const STATUS_VERSION_WITHOUT_LOAD: u8 = 1;
const FAILED_START_LIMIT: u8 = Record::FAILED_START_LIMIT.to_le_bytes()[0];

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

/// Finds a test command by the name that the command line uses. The steps with the second
/// processor have a command of their own, which checks what the unit does.
pub(crate) fn test_command(name: &str) -> Option<TestCommand> {
    TestCommand::ALL
        .into_iter()
        .filter(|command| !matches!(command, TestCommand::SecondCore(_)))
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
        TestCommand::SecondCore(Step::Retention) => "second-core-1",
        TestCommand::SecondCore(Step::Hold) => "second-core-3",
        TestCommand::SecondCore(Step::Reset) => "second-core-4",
        TestCommand::SecondCore(Step::EndlessWork) => "second-core-5",
        TestCommand::SecondCore(Step::Fault) => "second-core-7",
        TestCommand::SecondCore(Step::BothCores) => "second-core-8",
        TestCommand::TimeInstructions => "time-instructions",
    }
}

/// The answer to a status request. Builds of the first version tell no load.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Status {
    report: StatusReport,
    load: Option<LoadReport>,
}

impl Status {
    fn from_body(body: &[u8]) -> Option<Self> {
        let (report, load) = match body {
            [STATUS_VERSION_WITHOUT_LOAD, report @ ..] => (report, None),
            [STATUS_VERSION, rest @ ..] => {
                let (report, load) = rest.split_last_chunk()?;
                (report, Some(LoadReport::from_bytes(*load)?))
            }
            _ => return None,
        };
        Some(Self {
            report: StatusReport::from_bytes(report.try_into().ok()?)?,
            load,
        })
    }

    /// Returns the time since the start of the firmware.
    pub(crate) const fn uptime_s(self) -> u32 {
        self.report.uptime_s
    }

    /// Returns the number of the report in an answer of a build that measures something.
    pub(crate) const fn report_number(self) -> Option<u8> {
        match self.load {
            Some(LoadReport {
                values: [numbers, ..],
                ..
            }) => Some(numbers.to_le_bytes()[0]),
            None => None,
        }
    }

    /// Returns whether the firmware says that it obeys test commands. Builds of the first
    /// version never say so.
    pub(crate) const fn is_test_build(self) -> bool {
        self.report.is_test_build
    }
}

/// Returns the mark whose [`number`](CrashMark::number) this is, or `None` for a number without a
/// cause.
const fn mark_of(number: u32) -> Option<CrashMark> {
    let cause = number / (CrashMark::LARGEST_WITHOUT_CAUSE + 1);
    let address = number & CrashMark::LARGEST_WITHOUT_CAUSE;
    CrashMark::from_words([CrashMark::MARKER, cause, address])
}

impl Answer for Status {
    const REQUEST: [u8; MESSAGE_BYTES] = STATUS_MESSAGE;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        Some(Self::from_body(body(message, STATUS_ANSWER)?).ok_or(Damaged))
    }
}

impl Display for Status {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let report = self.report;
        let clock = if report.has_switched_clock {
            "switched"
        } else {
            "found-switched"
        };
        let tenths = report.clock_tenths_of_mhz;
        writeln!(formatter, "clock = {clock}")?;
        writeln!(formatter, "clock_mhz = {}.{}", tenths / 10, tenths % 10)?;
        match report.battery {
            Some(count) => writeln!(formatter, "battery = {count}"),
            None => writeln!(formatter, "battery = unknown"),
        }?;
        let flag = |read: fn(SupplyFlags) -> bool| {
            report
                .supply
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
        let test_build = self
            .load
            .map_or("unknown", |_| yes_or_no(report.is_test_build));
        writeln!(formatter, "test_build = {test_build}")?;
        writeln!(formatter, "uptime_s = {}", report.uptime_s)?;
        let Some(load) = self.load else {
            return Ok(());
        };
        writeln!(
            formatter,
            "ram_code_refused = {}",
            yes_or_no(report.has_refused_ram_code)
        )?;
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
        writeln!(formatter, "values = {first} {second} {third} {fourth}")?;
        if report.has_refused_ram_code {
            return Ok(());
        }
        write_last_stop(mark_of(fourth), MarkSource::Status, formatter)?;
        if report.is_test_build {
            writeln!(
                formatter,
                "last_stop_measurement = during a measurement, the fourth value is a result and says nothing about a stop"
            )?;
        }
        Ok(())
    }
}

/// What a build has found when it looked at the flash chip.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlashChip(FlashAnswer);

impl Answer for FlashChip {
    const REQUEST: [u8; MESSAGE_BYTES] = FLASH_MESSAGE;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        body(message, FLASH_ANSWER)?;
        let answer = message.try_into().ok().and_then(FlashAnswer::from_message);
        Some(answer.map(Self).ok_or(Damaged))
    }
}

impl Display for FlashChip {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let answer = self.0;
        let [first, second, third] = answer.identifier;
        let [status, second_status] = answer.status;
        let [always, sometimes] = answer.controls;
        writeln!(formatter, "refusal = {}", answer.refusal)?;
        writeln!(formatter, "looks = {}", answer.looks)?;
        writeln!(formatter, "differences = {}", answer.differences)?;
        writeln!(
            formatter,
            "identifier = 0x{first:02X}{second:02X}{third:02X}"
        )?;
        writeln!(formatter, "status = 0x{status:02x} 0x{second_status:02x}")?;
        writeln!(formatter, "control_always = 0x{always:08x}")?;
        writeln!(formatter, "control_sometimes = 0x{sometimes:08x}")?;
        writeln!(formatter, "blank_places = 0b{:05b}", answer.blank_places)?;
        writeln!(
            formatter,
            "address_matches = 0b{:04b}",
            answer.address_matches
        )?;
        writeln!(formatter, "pages_crc = 0x{:08x}", answer.pages_crc)?;
        writeln!(formatter, "longest_ticks = {}", answer.longest_ticks)
    }
}

/// How far the write of one sector has come.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sector(SectorAnswer);

impl Sector {
    pub(crate) fn is_prepared(self) -> bool {
        self.0.state == SectorState::Prepared
    }
}

impl Answer for Sector {
    const REQUEST: [u8; MESSAGE_BYTES] = SECTOR_MESSAGE;

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        body(message, SECTOR_ANSWER)?;
        let answer = message.try_into().ok().and_then(SectorAnswer::from_message);
        Some(answer.map(Self).ok_or(Damaged))
    }
}

impl Display for Sector {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let answer = self.0;
        let state = match answer.state {
            SectorState::Untold => "untold",
            SectorState::Prepared => "prepared",
            SectorState::Waiting => "waiting",
            SectorState::LowBattery => "low-battery",
            SectorState::Writing => "writing",
            SectorState::Refused => "refused",
            SectorState::Different => "different",
            SectorState::Done => "done",
            SectorState::Interrupted => "interrupted",
        };
        writeln!(formatter, "state = {state}")?;
        writeln!(formatter, "refusal = {}", answer.refusal)?;
        writeln!(formatter, "operations = {}", answer.operations)?;
        writeln!(formatter, "erase_ticks = {}", answer.erase_ticks)?;
        writeln!(
            formatter,
            "longest_page_ticks = {}",
            answer.longest_page_ticks
        )?;
        writeln!(formatter, "crc = 0x{:08x}", answer.crc)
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
    /// Returns whether the cause of the last reset, as the chip recorded it, names the
    /// watchdog.
    pub(crate) const fn is_watchdog_reset(self) -> bool {
        self.reset_cause & 1 << 2 != 0
    }

    /// Returns whether the cause of the last reset names power-on.
    pub(crate) const fn is_power_on(self) -> bool {
        self.reset_cause & 1 != 0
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

/// One half of the answer about the test of the second processor.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Half<const NUMBER: usize>(pub(crate) [u8; SecondCoreAnswer::BYTES]);

impl<const NUMBER: usize> Answer for Half<NUMBER> {
    const REQUEST: [u8; MESSAGE_BYTES] = SECOND_CORE_MESSAGES[NUMBER];

    fn read(message: &[u8]) -> Option<Result<Self, Damaged>> {
        body(message, SECOND_CORE_ANSWERS[NUMBER])?;
        Some(message.as_array().copied().map(Self).ok_or(Damaged))
    }
}

/// Describes the number that stands for a [`Reason`].
pub(crate) fn reason_text(number: u32) -> &'static str {
    if number == 0 {
        return "none yet";
    }
    match Reason::from_number(number) {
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
