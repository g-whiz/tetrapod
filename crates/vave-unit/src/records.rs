use core::fmt::{self, Display, Formatter};

use vave_recovery::{
    ClockRecord, ClockResult, CodeWindows, FailingStarts, Record, SecondCore, StartFailure,
    interface,
};

use crate::message::{reason_text, yes_or_no};

const START: usize = interface::BOOT_RECORD_ADDRESS;

/// The length of the dump, which starts at the boot record and ends after the
/// record of the test commands.
pub(crate) const DUMP_BYTES: usize =
    FailingStarts::ADDRESS - START + FailingStarts::WORDS * size_of::<u32>();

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
    second_core: Option<SecondCore>,
    test: Option<FailingStarts>,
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
            second_core: words_at(&words, SecondCore::ADDRESS).and_then(SecondCore::from_words),
            test: words_at(&words, FailingStarts::ADDRESS).and_then(FailingStarts::from_words),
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
                writeln!(
                    formatter,
                    "second_core_control = 0x{:08x}",
                    second_core.control
                )?;
                writeln!(
                    formatter,
                    "second_core_held = {}",
                    yes_or_no(second_core.is_held())
                )
            }
            None => writeln!(formatter, "second_core_record = unknown"),
        }?;
        match &self.test {
            Some(test) => {
                writeln!(formatter, "test_record = valid")?;
                write_starts(*test, formatter)
            }
            None => writeln!(formatter, "test_record = unknown"),
        }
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

/// Returns the words from `address` in the RAM of the unit.
fn words_at<const N: usize>(words: &[u32], address: usize) -> Option<[u32; N]> {
    let start = (address - START) / size_of::<u32>();
    words.get(start..)?.first_chunk().copied()
}
