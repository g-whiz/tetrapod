//! The RAM reader, called as the mask ROM calls a program in download mode.

use core::{error::Error, fmt, ops::Range};

use fm1_core::{Bus, Cpu};

const IMAGE: u32 = 0x01c3_0000;
const WINDOW: Range<u32> = 0x01c7_f000..0x01c7_f800;
const READ_RAM: u16 = 0xfd61;
const PART_BYTES: usize = 512;
const FLASHER_BYTES: u32 = 4096;

const PARAMETERS: u32 = 0x01c0_6000;
const HANDLER_PLACE: u32 = 0x01c0_6100;
const BLOCK: u32 = 0x01c0_6201;
const BLOCK_BYTES: usize = 31;
const ANSWER: u32 = 0x01c0_6300;
const STACK: Range<u32> = 0x01c0_7000..0x01c0_7100;
const SEND: [u32; 2] = [0x0010_0000, 0x0010_0040];
const RECEIVE: u32 = 0x0010_0080;
const RETURN: u32 = 0x0010_00c0;

const JUNK: u32 = 0xa5a5_5a00;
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

struct Region {
    start: u32,
    bytes: Vec<u8>,
    readable: bool,
    writable: bool,
}

/// The memory that the program may use. Any other access is recorded.
struct Memory {
    regions: Vec<Region>,
    misuse: Option<String>,
}

impl Memory {
    fn region(&mut self, address: u32, length: usize) -> Option<(&mut Region, Range<usize>)> {
        self.regions.iter_mut().find_map(|region| {
            let start = usize::try_from(address.checked_sub(region.start)?).ok()?;
            let end = start.checked_add(length)?;
            (end <= region.bytes.len()).then_some((region, start..end))
        })
    }

    fn load<const N: usize>(&mut self, address: u32) -> [u8; N] {
        let mut value = [0; N];
        match self.region(address, N) {
            Some((region, place)) if region.readable && is_aligned(address, N) => {
                value.copy_from_slice(&region.bytes[place]);
            }
            _ => self.record("read", address, N),
        }
        value
    }

    fn store<const N: usize>(&mut self, address: u32, value: [u8; N]) {
        match self.region(address, N) {
            Some((region, place)) if region.writable && is_aligned(address, N) => {
                region.bytes[place].copy_from_slice(&value);
            }
            _ => self.record("wrote", address, N),
        }
    }

    fn record(&mut self, verb: &str, address: u32, length: usize) {
        self.misuse
            .get_or_insert_with(|| format!("it {verb} {length} bytes at {address:#010x}"));
    }

    fn fill(&mut self, address: u32, bytes: &[u8]) {
        if let Some((region, place)) = self.region(address, bytes.len()) {
            region.bytes[place].copy_from_slice(bytes);
        }
    }

    fn contents(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
        self.region(address, length)
            .map(|(region, place)| region.bytes[place].to_vec())
    }
}

fn is_aligned(address: u32, length: usize) -> bool {
    usize::try_from(address).is_ok_and(|address| address.is_multiple_of(length))
}

impl Bus for Memory {
    fn read8(&mut self, addr: u32) -> u8 {
        u8::from_le_bytes(self.load(addr))
    }

    fn read16(&mut self, addr: u32) -> u16 {
        u16::from_le_bytes(self.load(addr))
    }

    fn read32(&mut self, addr: u32) -> u32 {
        u32::from_le_bytes(self.load(addr))
    }

    fn fetch32(&mut self, addr: u32) -> u32 {
        let mut word = [0; 4];
        for (byte, address) in word.iter_mut().zip(addr..) {
            if let Some((region, place)) = self.region(address, 1) {
                *byte = region.bytes[place.start];
            }
        }
        u32::from_le_bytes(word)
    }

    fn write8(&mut self, addr: u32, value: u8) {
        self.store(addr, value.to_le_bytes());
    }

    fn write16(&mut self, addr: u32, value: u16) {
        self.store(addr, value.to_le_bytes());
    }

    fn write32(&mut self, addr: u32, value: u32) {
        self.store(addr, value.to_le_bytes());
    }
}

/// The mask ROM in download mode, as far as a program sees it.
struct Rom {
    cpu: Cpu,
    memory: Memory,
    code: Range<u32>,
    send: u32,
    parts: Vec<Vec<u8>>,
    tag: u32,
}

impl Rom {
    fn new(image: &[u8]) -> Self {
        let region = |start, bytes, readable, writable| Region {
            start,
            bytes,
            readable,
            writable,
        };
        let window = WINDOW
            .map(u32::to_le_bytes)
            .map(|[low, high, ..]| low ^ high.rotate_left(3) ^ 0x5a)
            .collect();
        let stack = STACK.map(|_| 0xee).collect();
        let length = u32::try_from(image.len()).unwrap_or(u32::MAX);
        Self {
            cpu: Cpu::new(IMAGE),
            memory: Memory {
                regions: vec![
                    region(IMAGE, image.to_vec(), true, true),
                    region(PARAMETERS, vec![0; 12], true, false),
                    region(HANDLER_PLACE, vec![0; 4], false, true),
                    region(BLOCK, vec![0; BLOCK_BYTES], true, false),
                    region(WINDOW.start, window, false, false),
                    region(STACK.start, stack, true, true),
                ],
                misuse: None,
            },
            code: IMAGE..IMAGE.saturating_add(length),
            send: 0,
            parts: Vec::new(),
            tag: 0,
        }
    }

    /// Calls `function` and returns its result.
    fn call(&mut self, function: u32, arguments: [u32; 2]) -> Result<u32, String> {
        self.parts.clear();
        let mut registers = [0; 16];
        for (register, junk) in registers.iter_mut().zip(JUNK..) {
            *register = junk;
        }
        registers[..2].copy_from_slice(&arguments);
        self.cpu.regs = registers;
        self.cpu.sp = STACK.end;
        self.cpu.rets = RETURN;
        self.cpu.pc = function;

        for _ in 0..STEP_LIMIT {
            let pc = self.cpu.pc;
            if pc == RETURN {
                if self.cpu.sp != STACK.end || self.cpu.regs[4..] != registers[4..] {
                    return Err("it changed a register that it must preserve".to_owned());
                }
                return Ok(self.cpu.regs[0]);
            }
            if pc == self.send {
                self.receive_part()?;
                continue;
            }
            if !self.code.contains(&pc) {
                return Err(format!("it jumped to {pc:#010x}"));
            }
            self.cpu
                .step(&mut self.memory)
                .map_err(|error| format!("{error:?} at {pc:#010x}"))?;
            if let Some(misuse) = &self.memory.misuse {
                return Err(format!("{misuse}, at {pc:#010x}"));
            }
        }
        Err(format!("it did not return within {STEP_LIMIT} steps"))
    }

    /// Acts as the send function, which may change every register that a callee
    /// does not have to preserve.
    fn receive_part(&mut self) -> Result<(), String> {
        let [address, length, ..] = self.cpu.regs;
        let bytes = usize::try_from(length).unwrap_or(usize::MAX);
        if bytes == 0 || bytes > PART_BYTES {
            return Err(format!("it sent a part of {bytes} bytes"));
        }
        let end = u64::from(address) + u64::from(length);
        if address < WINDOW.start || end > u64::from(WINDOW.end) {
            return Err(format!("it sent {bytes} bytes from {address:#010x}"));
        }
        let part = self.memory.contents(address, bytes);
        self.parts.push(part.unwrap_or_default());
        self.cpu.pc = self.cpu.rets;
        self.cpu.rets = JUNK;
        self.cpu.regs[..4].fill(JUNK);
        self.cpu.flags = !self.cpu.flags & 0xf;
        Ok(())
    }

    /// Starts the program, and returns the address of its handler.
    fn install(&mut self, send: u32) -> Result<u32, String> {
        self.send = send;
        let words = [send, RECEIVE, HANDLER_PLACE].map(u32::to_le_bytes);
        self.memory.fill(PARAMETERS, words.as_flattened());
        self.memory.fill(HANDLER_PLACE, &[0; 4]);
        let result = self.call(IMAGE, [PARAMETERS, 1])?;
        if result != 0 {
            return Err(format!("it returned {result:#x} to the ROM"));
        }
        if !self.parts.is_empty() {
            return Err("it sent data before a command came".to_owned());
        }
        let handler = self.memory.contents(HANDLER_PLACE, 4).unwrap_or_default();
        let handler = handler
            .iter()
            .rev()
            .fold(0, |word, byte| word << 8 | u32::from(*byte));
        if !self.code.contains(&handler) {
            return Err(format!("it installed the handler {handler:#010x}"));
        }
        Ok(handler)
    }

    /// Sends one command block, laid out as M-Flasher does it.
    fn command(
        &mut self,
        handler: u32,
        opcode: u16,
        address: u32,
        length: u16,
    ) -> Result<u32, String> {
        self.tag = self.tag.wrapping_add(1);
        let mut block = [0; BLOCK_BYTES];
        block[..4].copy_from_slice(b"USBC");
        block[4..8].copy_from_slice(&self.tag.to_le_bytes());
        block[8..12].copy_from_slice(&u32::from(length).to_le_bytes());
        block[12] = 0x80;
        block[14] = 16;
        block[15..].fill(0xff);
        block[15..17].copy_from_slice(&opcode.to_be_bytes());
        block[17..21].copy_from_slice(&address.to_be_bytes());
        block[21..23].copy_from_slice(&length.to_be_bytes());
        self.memory.fill(BLOCK, &block);
        self.call(handler, [BLOCK, ANSWER])
    }

    fn expect_read(&mut self, handler: u32, address: u32, length: u16) -> Result<(), String> {
        let result = self.command(handler, READ_RAM, address, length)?;
        if result != 1 {
            return Err(format!("it returned {result:#x}, expected 1"));
        }
        let expected = self.memory.contents(address, length.into());
        if expected.as_ref() != Some(&self.parts.concat()) {
            let lengths: Vec<usize> = self.parts.iter().map(Vec::len).collect();
            return Err(format!("it sent the wrong bytes, in parts of {lengths:?}"));
        }
        Ok(())
    }

    fn expect_refusal(
        &mut self,
        handler: u32,
        opcode: u16,
        address: u32,
        length: u16,
    ) -> Result<(), String> {
        let result = self.command(handler, opcode, address, length)?;
        if result != 0 || !self.parts.is_empty() {
            return Err(format!(
                "it returned {result:#x} and sent {} parts, expected 0 and none",
                self.parts.len()
            ));
        }
        Ok(())
    }

    /// Reads `length` bytes with the commands into which M-Flasher splits them.
    fn read_as_flasher(&mut self, handler: u32, address: u32, length: u32) -> Result<(), String> {
        let mut done = 0;
        while done < length {
            let bytes = FLASHER_BYTES.min(length - done);
            let count = u16::try_from(bytes).map_err(|error| error.to_string())?;
            self.expect_read(handler, address + done, count)?;
            done += bytes;
        }
        Ok(())
    }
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
    let mut rom = Rom::new(image);

    let start = named("the start".to_owned());
    let mut handler = rom.install(SEND[0]).map_err(&start)?;
    for send in [SEND[0], SEND[1]] {
        if send != rom.send {
            handler = rom.install(send).map_err(named("a second start".into()))?;
        }
        for length in [268, 0x800, 268] {
            rom.read_as_flasher(handler, WINDOW.start, length)
                .map_err(named(format!("a read of {length} bytes")))?;
        }
        for (case, address, length) in REFUSED_READS {
            rom.expect_refusal(handler, READ_RAM, address, length)
                .map_err(named(case.to_owned()))?;
        }
        rom.expect_read(handler, WINDOW.end - 1, 1)
            .map_err(named("the last byte after refusals".to_owned()))?;
    }

    for opcode in (0..=u16::MAX).filter(|opcode| *opcode != READ_RAM) {
        rom.expect_refusal(handler, opcode, WINDOW.start, 16)
            .map_err(named(format!("the command {opcode:#06x}")))?;
    }

    for address in WINDOW.start - 4..WINDOW.end + 4 {
        for length in SWEPT_LENGTHS {
            let end = u64::from(address) + u64::from(length);
            let inside = length > 0 && address >= WINDOW.start && end <= u64::from(WINDOW.end);
            if inside {
                rom.expect_read(handler, address, length)
            } else {
                rom.expect_refusal(handler, READ_RAM, address, length)
            }
            .map_err(named(format!("{length} bytes at {address:#010x}")))?;
        }
    }
    Ok(rom.tag)
}
