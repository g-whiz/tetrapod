//! The RAM reader, called as the mask ROM calls a program in download mode.

use core::{error::Error, fmt, ops::Range};

use fm1_core::Cpu;

use crate::download_mode::{Command, Rom, Rules, place};

const IMAGE: u32 = 0x01c3_0000;
const WINDOW: Range<u32> = 0x01c7_f000..0x01c7_f800;
const READ_RAM: u16 = 0xfd61;
const SEND: [u32; 2] = [0x0010_0000, 0x0010_0040];
const STEP_LIMIT: usize = 10_000;

/// What the RAM reader did that it must not do.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RamReaderError {
    case: String,
    reason: String,
}

impl fmt::Display for RamReaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.case, self.reason)
    }
}

impl Error for RamReaderError {}

/// The program, which may use only its own memory, and the window, which only the ROM may read.
struct Reader {
    image: Vec<u8>,
    window: Vec<u8>,
}

impl Reader {
    fn new(image: &[u8]) -> Self {
        Self {
            image: image.to_vec(),
            window: WINDOW
                .map(u32::to_le_bytes)
                .map(|[low, high, ..]| low ^ high.rotate_left(3) ^ 0x5a)
                .collect(),
        }
    }
}

impl Rules for Reader {
    fn read(&mut self, address: u32, value: &mut [u8]) -> bool {
        let place = place(IMAGE, self.image.len(), address, value.len());
        place.is_some_and(|place| {
            value.copy_from_slice(&self.image[place]);
            true
        })
    }

    fn write(&mut self, address: u32, value: &[u8]) -> bool {
        let place = place(IMAGE, self.image.len(), address, value.len());
        place.is_some_and(|place| {
            self.image[place].copy_from_slice(value);
            true
        })
    }

    fn image(&self) -> (u32, &[u8]) {
        (IMAGE, &self.image)
    }

    fn code(&self) -> Range<u32> {
        let length = u32::try_from(self.image.len()).unwrap_or(u32::MAX);
        IMAGE..IMAGE.saturating_add(length)
    }

    fn part(&self, address: u32, length: usize) -> Option<Vec<u8>> {
        let place = place(WINDOW.start, self.window.len(), address, length)?;
        Some(self.window[place].to_vec())
    }

    fn follow(&mut self, _: u32, _: &Cpu) -> Result<(), String> {
        Ok(())
    }
}

const fn read_ram(address: u32, length: u16) -> Command {
    Command {
        opcode: READ_RAM,
        address,
        length,
        wanted: length,
    }
}

fn expect_read(rom: &mut Rom<Reader>, address: u32, length: u16) -> Result<(), String> {
    let result = rom.command(read_ram(address, length))?;
    if result != 1 {
        return Err(format!("it returned {result:#x}, expected 1"));
    }
    let expected = rom.memory.rules.part(address, length.into());
    if expected.as_ref() != Some(&rom.parts.concat()) {
        let lengths: Vec<usize> = rom.parts.iter().map(Vec::len).collect();
        return Err(format!("it sent the wrong bytes, in parts of {lengths:?}"));
    }
    Ok(())
}

const REFUSED_READS: [(&str, u32, u16); 11] = [
    ("an address below the window", 0x01c7_efff, 1),
    ("a read that starts below the window", 0x01c7_efff, 2),
    ("an address above the window", 0x01c7_f800, 1),
    ("a read across the end", 0x01c7_f7ff, 2),
    ("a read one byte longer than the window", 0x01c7_f000, 0x801),
    ("the largest length", 0x01c7_f000, 0xffff),
    ("a length that overflows the address", 0xffff_ffff, 0xffff),
    ("a length of zero", 0x01c7_f000, 0),
    ("the address 0", 0, 4),
    ("the reader itself", IMAGE, 4),
    ("a peripheral", 0x0001_0000, 4),
];

const SWEPT_LENGTHS: [u16; 14] = [
    0, 1, 2, 3, 268, 511, 512, 513, 1024, 1025, 2047, 2048, 2049, 0xffff,
];

/// Calls the RAM reader `image` as the mask ROM does in download mode, sends it
/// the command blocks of M-Flasher, and returns how many commands it handled as
/// expected.
///
/// The program may read the parameters, the command block, and its own image,
/// may write to its image, the place of the handler, and the stack, and may
/// touch nothing else. The checks show what the program does with a ROM that
/// behaves as its description says, not that the ROM of a unit does.
///
/// # Errors
///
/// Returns a [`RamReaderError`] that names the first case that went wrong.
pub fn check_ram_reader(image: &[u8]) -> Result<u32, RamReaderError> {
    let named = |case: String| {
        move |reason| RamReaderError {
            case: case.clone(),
            reason,
        }
    };
    let mut rom = Rom::new(Reader::new(image), STEP_LIMIT);

    for (start, send) in ["the start", "a second start"].into_iter().zip(SEND) {
        rom.install(send).map_err(named(start.to_owned()))?;
        for length in [268, 0x800, 268] {
            expect_read(&mut rom, WINDOW.start, length)
                .map_err(named(format!("a read of {length} bytes")))?;
        }
        for (case, address, length) in REFUSED_READS {
            rom.expect_refusal(read_ram(address, length))
                .map_err(named(case.to_owned()))?;
        }
        expect_read(&mut rom, WINDOW.end - 1, 1)
            .map_err(named("the last byte after refusals".to_owned()))?;
    }

    for opcode in (0..=u16::MAX).filter(|opcode| *opcode != READ_RAM) {
        let command = Command {
            opcode,
            ..read_ram(WINDOW.start, 16)
        };
        rom.expect_refusal(command)
            .map_err(named(format!("the command {opcode:#06x}")))?;
    }

    for address in WINDOW.start - 4..WINDOW.end + 4 {
        for length in SWEPT_LENGTHS {
            let end = u64::from(address) + u64::from(length);
            let inside = length > 0 && address >= WINDOW.start && end <= u64::from(WINDOW.end);
            if inside {
                expect_read(&mut rom, address, length)
            } else {
                rom.expect_refusal(read_ram(address, length))
            }
            .map_err(named(format!("{length} bytes at {address:#010x}")))?;
        }
    }
    Ok(rom.commands())
}
