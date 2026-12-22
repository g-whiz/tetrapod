use core::fmt::{self, Display, Formatter};

use vave_recovery::Record;

use crate::message::reason_text;

/// The length of the dump, which starts at the boot record and ends after the
/// record of the test commands.
pub(crate) const DUMP_BYTES: usize = 268;

const CLOCK_RECORD_WORD: usize = 0x80 / 4;
const TEST_RECORD_WORD: usize = 0x100 / 4;

const CLOCK_MARKER: u32 = u32::from_le_bytes(*b"VBCK");
const CLOCK_VERSION: u32 = 1;
const CHECK_SEED: u32 = 0x5aa5_c33c;
const CHECK_FACTOR: u32 = 0x9e37_79b1;

const STOP_MARKER: u32 = u32::from_le_bytes(*b"VBFS");
const NO_USB_MARKER: u32 = u32::from_le_bytes(*b"VBNU");
const TEST_CHECK: u32 = 0x3c5a_a5c3;
const FAILING_STARTS: u32 = 3;

/// The crystal of 24 MHz counts this many ticks while the processor makes the
/// 32,768 additions of the speed check at 0.1 MHz.
const TICKS_AT_A_TENTH_OF_MHZ: u32 = 7_864_320;

/// The records in the RAM of the unit. One that is missing or damaged is `None`,
/// because this RAM holds random contents after power-on.
#[derive(Debug)]
pub(crate) struct Records {
    boot: Option<Record>,
    clock: Option<ClockRecord>,
    test: Option<TestRecord>,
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
            boot: words_at(&words, 0).and_then(Record::from_words),
            clock: words_at(&words, CLOCK_RECORD_WORD).and_then(ClockRecord::from_words),
            test: words_at(&words, TEST_RECORD_WORD).and_then(TestRecord::from_words),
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
            Some(clock) => write!(formatter, "clock_record = valid\n{clock}"),
            None => writeln!(formatter, "clock_record = unknown"),
        }?;
        match &self.test {
            Some(test) => write!(formatter, "test_record = valid\n{test}"),
            None => writeln!(formatter, "test_record = unknown"),
        }
    }
}

/// How the clock switch ended at the last start that reached it.
#[derive(Debug)]
struct ClockRecord {
    result: u32,
    ticks: u32,
    registers: [u32; 7],
}

impl ClockRecord {
    fn from_words(words: [u32; 12]) -> Option<Self> {
        let [body @ .., check] = words;
        let expected = body.into_iter().fold(CHECK_SEED, |check, word| {
            let product = (check ^ word).wrapping_mul(CHECK_FACTOR);
            product ^ (product >> 15)
        });
        match body {
            [CLOCK_MARKER, CLOCK_VERSION, result, ticks, registers @ ..] if check == expected => {
                Some(Self {
                    result,
                    ticks,
                    registers,
                })
            }
            _ => None,
        }
    }

    const fn result_text(&self) -> &'static str {
        match self.result {
            0x01 => "the firmware switched the clock to 320 MHz",
            0x02 => "the firmware found the clock at 320 MHz",
            0x03 => "the switch began and did not end",
            0x10 => "the clock registers match no known state",
            0x20 => "the first write of the switch, to 0x1000c, did not read back",
            0x21 => "the second write of the switch, to 0x10014, did not read back",
            0x22 => "the third write of the switch, to 0x1000c, did not read back",
            0x23 => "the fourth write of the switch, to 0x119a8, did not read back",
            0x24 => "the fifth write of the switch, to 0x119ac, did not read back",
            0x30 => "the crystal counter stood still in the first wait",
            0x31 => "the crystal counter stood still in the second wait",
            0x40 => "the registers are wrong after the switch",
            0x50 => "the measured speed is not 320 MHz",
            _ => "not a known result",
        }
    }
}

impl Display for ClockRecord {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        const ADDRESSES: [&str; 7] = [
            "10008", "1000c", "10014", "119a0", "119a4", "119a8", "119ac",
        ];
        writeln!(formatter, "clock_result = 0x{:02x}", self.result)?;
        writeln!(formatter, "clock_result_text = {}", self.result_text())?;
        writeln!(formatter, "clock_ticks = {}", self.ticks)?;
        match TICKS_AT_A_TENTH_OF_MHZ
            .saturating_add(self.ticks / 2)
            .checked_div(self.ticks)
        {
            Some(tenths) => writeln!(formatter, "clock_mhz = {}.{}", tenths / 10, tenths % 10),
            None => writeln!(formatter, "clock_mhz = unknown"),
        }?;
        for (address, value) in ADDRESSES.iter().zip(self.registers) {
            writeln!(formatter, "clock_register_{address} = 0x{value:08x}")?;
        }
        Ok(())
    }
}

/// The starts that a test command has told the test build to fail.
#[derive(Debug)]
struct TestRecord {
    failure: Failure,
    starts: u32,
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Stopped,
    WithoutUsb,
}

impl TestRecord {
    fn from_words([marker, starts, check]: [u32; 3]) -> Option<Self> {
        let failure = match marker {
            STOP_MARKER => Failure::Stopped,
            NO_USB_MARKER => Failure::WithoutUsb,
            _ => return None,
        };
        (starts <= FAILING_STARTS && check == starts.rotate_left(16) ^ TEST_CHECK)
            .then_some(Self { failure, starts })
    }
}

impl Display for TestRecord {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let (failure, text) = match self.failure {
            Failure::Stopped => ("stopped", "the starts fail by stopping"),
            Failure::WithoutUsb => ("without-usb", "the starts fail by running without USB"),
        };
        writeln!(formatter, "test_failure = {failure}")?;
        writeln!(formatter, "test_failure_text = {text}")?;
        writeln!(formatter, "test_starts_left = {}", self.starts)
    }
}

fn words_at<const N: usize>(words: &[u32], start: usize) -> Option<[u32; N]> {
    words.get(start..)?.first_chunk().copied()
}
