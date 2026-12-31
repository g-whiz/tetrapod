use core::fmt::{self, Display, Formatter};

use vave_recovery::{
    ClockRecord, ClockResult, CodeWindows, CrashMark, FailingStarts, Mailbox, Record,
    SecondCoreStart, StartFailure, StepMark, StepReport, interface,
};

use crate::{
    message::{reason_text, yes_or_no},
    step::outcome_text,
};

const START: usize = interface::BOOT_RECORD_ADDRESS;

/// The length of the dump, which starts at the boot record and ends after the
/// mark of a crash.
pub(crate) const DUMP_BYTES: usize =
    CrashMark::ADDRESS - START + CrashMark::WORDS * size_of::<u32>();

/// The crystal of 24 MHz counts this many ticks while the processor makes the
/// 32,768 additions of the speed check at 0.1 MHz.
const TICKS_AT_A_TENTH_OF_MHZ: u32 = 7_864_320;

/// The records in the RAM of the unit. One that is missing or damaged is `None`,
/// because this RAM holds random contents after power-on.
#[derive(Debug)]
pub(crate) struct Records {
    boot: Option<Record>,
    clock: Option<ClockRecord>,
    code: Option<CodeWindows>,
    second_core: Option<SecondCoreStart>,
    test: Option<FailingStarts>,
    mark: Option<StepMark>,
    step: Option<StepReport>,
    crash: Option<CrashMark>,
}

impl Records {
    pub(crate) fn new(dump: &[u8; DUMP_BYTES]) -> Self {
        let words: Vec<u32> = dump
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| u32::from_le_bytes(*bytes))
            .collect();
        Self {
            boot: words_at(&words, START).and_then(Record::from_words),
            clock: words_at(&words, ClockRecord::ADDRESS).and_then(ClockRecord::from_words),
            code: words_at(&words, CodeWindows::ADDRESS).and_then(CodeWindows::from_words),
            second_core: words_at(&words, SecondCoreStart::ADDRESS)
                .and_then(SecondCoreStart::from_words),
            test: words_at(&words, FailingStarts::ADDRESS).and_then(FailingStarts::from_words),
            mark: words_at(&words, StepMark::ADDRESS).and_then(StepMark::from_words),
            step: words_at(&words, StepReport::ADDRESS).and_then(StepReport::from_words),
            crash: words_at(&words, CrashMark::ADDRESS).and_then(CrashMark::from_words),
        }
    }
}

impl Display for Records {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self.boot {
            Some(boot) => {
                writeln!(formatter, "boot_record = valid")?;
                writeln!(formatter, "boot_count = {}", boot.count())?;
                writeln!(formatter, "boot_reason = {}", boot.reason())?;
                writeln!(
                    formatter,
                    "boot_reason_text = {}",
                    reason_text(boot.reason())
                )?;
                writeln!(
                    formatter,
                    "boot_hold_failed = {}",
                    yes_or_no(boot.hold().has_failed)
                )?;
                writeln!(
                    formatter,
                    "boot_found_cpu1_running = {}",
                    yes_or_no(boot.hold().found_running)
                )
            }
            None => writeln!(formatter, "boot_record = unknown"),
        }?;
        match &self.clock {
            Some(clock) => {
                writeln!(formatter, "clock_record = valid")?;
                write_clock(clock, formatter)
            }
            None => writeln!(formatter, "clock_record = unknown"),
        }?;
        match &self.code {
            Some(code) => {
                writeln!(formatter, "code_record = valid")?;
                write_code(code, formatter)
            }
            None => writeln!(formatter, "code_record = unknown"),
        }?;
        match &self.second_core {
            Some(second_core) => {
                writeln!(formatter, "second_core_record = valid")?;
                write_second_core(*second_core, formatter)
            }
            None => writeln!(formatter, "second_core_record = unknown"),
        }?;
        match &self.test {
            Some(test) => {
                writeln!(formatter, "test_record = valid")?;
                write_starts(*test, formatter)
            }
            None => writeln!(formatter, "test_record = unknown"),
        }?;
        match self.mark {
            Some(mark) => writeln!(formatter, "step_mark = {}", mark.step.number()),
            None => writeln!(formatter, "step_mark = none"),
        }?;
        match self.step {
            Some(report) => write_step(report, formatter),
            None => writeln!(formatter, "step_record = unknown"),
        }?;
        write_last_stop(self.crash, MarkSource::Dump, formatter)
    }
}

const fn result_text(result: Option<ClockResult>) -> &'static str {
    match result {
        Some(ClockResult::Switched) => "the firmware switched the clock to 320 MHz",
        Some(ClockResult::FoundSwitched) => "the firmware found the clock at 320 MHz",
        Some(ClockResult::Unfinished) => "the switch began and did not end",
        Some(ClockResult::UnknownState) => "the clock registers match no known state",
        Some(ClockResult::FirstWriteLost) => {
            "the first write of the switch, to 0x1000c, did not read back"
        }
        Some(ClockResult::SecondWriteLost) => {
            "the second write of the switch, to 0x10014, did not read back"
        }
        Some(ClockResult::ThirdWriteLost) => {
            "the third write of the switch, to 0x1000c, did not read back"
        }
        Some(ClockResult::FourthWriteLost) => {
            "the fourth write of the switch, to 0x119a8, did not read back"
        }
        Some(ClockResult::FifthWriteLost) => {
            "the fifth write of the switch, to 0x119ac, did not read back"
        }
        Some(ClockResult::FirstWaitStopped) => "the crystal counter stood still in the first wait",
        Some(ClockResult::SecondWaitStopped) => {
            "the crystal counter stood still in the second wait"
        }
        Some(ClockResult::WrongState) => "the registers are wrong after the switch",
        Some(ClockResult::WrongSpeed) => "the measured speed is not 320 MHz",
        None => "not a known result",
    }
}

fn write_clock(clock: &ClockRecord, formatter: &mut Formatter<'_>) -> fmt::Result {
    const ADDRESSES: [&str; 7] = [
        "10008", "1000c", "10014", "119a0", "119a4", "119a8", "119ac",
    ];
    let text = result_text(ClockResult::from_number(clock.result));
    writeln!(formatter, "clock_result = 0x{:02x}", clock.result)?;
    writeln!(formatter, "clock_result_text = {text}")?;
    writeln!(formatter, "clock_ticks = {}", clock.ticks)?;
    match TICKS_AT_A_TENTH_OF_MHZ
        .saturating_add(clock.ticks / 2)
        .checked_div(clock.ticks)
    {
        Some(tenths) => writeln!(formatter, "clock_mhz = {}.{}", tenths / 10, tenths % 10),
        None => writeln!(formatter, "clock_mhz = unknown"),
    }?;
    for (address, value) in ADDRESSES.iter().zip(clock.registers) {
        writeln!(formatter, "clock_register_{address} = 0x{value:08x}")?;
    }
    Ok(())
}

fn write_code(code: &CodeWindows, formatter: &mut Formatter<'_>) -> fmt::Result {
    let [start, end] = code.code;
    writeln!(formatter, "code_in_ram = 0x{start:08x}..0x{end:08x}")?;
    for (number, [first, last]) in code.windows.iter().enumerate() {
        writeln!(
            formatter,
            "code_window_{number} = 0x{first:08x}..=0x{last:08x}"
        )?;
    }
    writeln!(formatter, "code_allowed = {}", yes_or_no(code.allow_code()))
}

fn write_starts(starts: FailingStarts, formatter: &mut Formatter<'_>) -> fmt::Result {
    let (failure, text) = match starts.failure {
        StartFailure::Stopped => ("stopped", "the starts fail by stopping"),
        StartFailure::WithoutUsb => ("without-usb", "the starts fail by running without USB"),
    };
    writeln!(formatter, "test_failure = {failure}")?;
    writeln!(formatter, "test_failure_text = {text}")?;
    writeln!(formatter, "test_starts_left = {}", starts.left)
}

pub(crate) fn write_second_core(
    found: SecondCoreStart,
    formatter: &mut Formatter<'_>,
) -> fmt::Result {
    let [first, second] = found.controls;
    writeln!(
        formatter,
        "second_core_control = 0x{first:08x} 0x{second:08x}"
    )?;
    writeln!(
        formatter,
        "second_core_held = {}",
        yes_or_no(found.is_held())
    )?;
    let [first, second] = found.counters;
    writeln!(formatter, "second_core_counter = {first} {second}")?;
    let [control, count] = found.timer;
    writeln!(formatter, "timer4_before = 0x{control:08x} {count}")
}

pub(crate) fn write_step(report: StepReport, formatter: &mut Formatter<'_>) -> fmt::Result {
    writeln!(formatter, "step_record = valid")?;
    writeln!(formatter, "step = {}", report.step.number())?;
    writeln!(formatter, "step_outcome = {:?}", report.outcome)?;
    writeln!(
        formatter,
        "step_outcome_text = {}",
        outcome_text(report.outcome)
    )?;
    let values = report.values.map(|value| value.to_string()).join(" ");
    writeln!(formatter, "step_values = {values}")
}

/// Where a mark of a crash comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkSource {
    /// The RAM of a unit in download mode.
    Dump,
    /// The status of a firmware that runs again. It gives the largest address in place of any
    /// larger one.
    Status,
}

/// Writes why the last run of the firmware stopped itself, and what to know before an address
/// is trusted.
pub(crate) fn write_last_stop(
    mark: Option<CrashMark>,
    source: MarkSource,
    formatter: &mut Formatter<'_>,
) -> fmt::Result {
    match mark {
        None => writeln!(formatter, "last_stop = none"),
        Some(CrashMark::Panic) => {
            writeln!(formatter, "last_stop = panic")?;
            writeln!(
                formatter,
                "last_stop_text = CPU0 panicked, maybe in the image before a flash"
            )
        }
        Some(CrashMark::LostInterrupt) => {
            writeln!(formatter, "last_stop = lost interrupt")?;
            writeln!(
                formatter,
                "last_stop_text = the service interrupt no longer came, maybe in the image before a flash"
            )
        }
        Some(CrashMark::Exception(address)) => {
            let is_limit =
                source == MarkSource::Status && address == CrashMark::LARGEST_WITHOUT_CAUSE;
            if is_limit {
                writeln!(
                    formatter,
                    "last_stop = exception at 0x{address:08x} or above"
                )?;
                writeln!(
                    formatter,
                    "last_stop_text = the address does not fit into the status, maybe from the image before a flash"
                )?;
            } else {
                writeln!(formatter, "last_stop = exception at 0x{address:08x}")?;
                writeln!(
                    formatter,
                    "last_stop_text = the cause lies a little before this address, maybe in the image before a flash"
                )?;
            }
            match source {
                MarkSource::Dump => writeln!(
                    formatter,
                    "last_stop_check_first = before the next start, read the 16 bytes from 0x{:08x} in download mode, because a fault of CPU1 there makes this address meaningless",
                    Mailbox::FAULT
                )?,
                MarkSource::Status => writeln!(
                    formatter,
                    "last_stop_unknown = a fault of CPU1 may have caused this and makes the address meaningless, but this start has cleared the words that would show it"
                )?,
            }
            if is_limit {
                return Ok(());
            }
            writeln!(
                formatter,
                "last_stop_check_next = an address inside vave_exception_entry means a second exception during the first one"
            )
        }
    }
}

/// Returns the words from `address` in the RAM of the unit.
fn words_at<const N: usize>(words: &[u32], address: usize) -> Option<[u32; N]> {
    let start = (address - START) / size_of::<u32>();
    words.get(start..)?.first_chunk().copied()
}
