//! The mask ROM in download mode, as far as a program that it calls sees it.

use core::ops::Range;

use fm1_core::{Bus, Cpu};

pub(crate) const HANDLER_PLACE: u32 = 0x01c0_6100;
pub(crate) const ANSWER: u32 = 0x01c0_6300;
pub(crate) const ANSWER_BYTES: u16 = 16;
pub(crate) const ROM_STACK: Range<u32> = 0x01c0_7000..0x01c0_7100;
pub(crate) const PART_BYTES: usize = 512;

const PARAMETERS: u32 = 0x01c0_6000;
const BLOCK: u32 = 0x01c0_6201;
const BLOCK_BYTES: usize = 31;
const RECEIVE: u32 = 0x0010_0080;
const RETURN: u32 = 0x0010_00c0;
const JUNK: u32 = 0xa5a5_5a00;

/// What a program may do with the memory beside that of the ROM.
pub(crate) trait Rules {
    /// Copies what is at `address` into `value`. Returns `false` if the program may not
    /// read it.
    fn read(&mut self, address: u32, value: &mut [u8]) -> bool;

    /// Returns `false` if the program may not write there.
    fn write(&mut self, address: u32, value: &[u8]) -> bool;

    /// Returns the memory that the program came with.
    fn image(&self) -> (u32, &[u8]);

    /// Returns where the program may have its code.
    fn code(&self) -> Range<u32>;

    /// Returns what the ROM would send for a part of `length` bytes from `address`, or why
    /// the program may not send it.
    fn part(&self, address: u32, length: usize) -> Option<Vec<u8>>;

    /// Follows an instruction from `address`, after which the processor is as `cpu` shows.
    ///
    /// # Errors
    ///
    /// Returns a description of what the program did wrong.
    fn follow(&mut self, address: u32, cpu: &Cpu) -> Result<(), String>;
}

/// The memory of the ROM, the rules for the rest, and the first access that breaks them.
pub(crate) struct Memory<R> {
    pub(crate) rules: R,
    parameters: [u8; 12],
    handler: [u8; 4],
    block: [u8; BLOCK_BYTES],
    answer: [u8; ANSWER_BYTES as usize],
    stack: Vec<u8>,
    misuse: Option<String>,
}

/// Returns the place of `bytes` bytes from `address` in a region of `length` bytes.
pub(crate) fn place(start: u32, length: usize, address: u32, bytes: usize) -> Option<Range<usize>> {
    let first = usize::try_from(address.checked_sub(start)?).ok()?;
    let end = first.checked_add(bytes)?;
    (end <= length).then_some(first..end)
}

fn is_aligned(address: u32, length: usize) -> bool {
    usize::try_from(address).is_ok_and(|address| address.is_multiple_of(length))
}

impl<R: Rules> Memory<R> {
    fn readable(&self, address: u32, length: usize) -> Option<&[u8]> {
        [
            (PARAMETERS, &self.parameters[..]),
            (BLOCK, &self.block[..]),
            (ANSWER, &self.answer[..]),
            (ROM_STACK.start, &self.stack[..]),
        ]
        .into_iter()
        .find_map(|(start, bytes)| bytes.get(place(start, bytes.len(), address, length)?))
    }

    fn writable(&mut self, address: u32, length: usize) -> Option<&mut [u8]> {
        [
            (HANDLER_PLACE, &mut self.handler[..]),
            (ANSWER, &mut self.answer[..]),
            (ROM_STACK.start, &mut self.stack[..]),
        ]
        .into_iter()
        .find_map(|(start, bytes)| bytes.get_mut(place(start, bytes.len(), address, length)?))
    }

    fn load<const N: usize>(&mut self, address: u32) -> [u8; N] {
        let mut value = [0; N];
        if is_aligned(address, N) {
            if let Some(bytes) = self.readable(address, N) {
                value.copy_from_slice(bytes);
                return value;
            }
            if self.rules.read(address, &mut value) {
                return value;
            }
        }
        self.record("read", address, N);
        [0; N]
    }

    fn store<const N: usize>(&mut self, address: u32, value: [u8; N]) {
        if is_aligned(address, N) {
            if let Some(bytes) = self.writable(address, N) {
                bytes.copy_from_slice(&value);
                return;
            }
            if self.rules.write(address, &value) {
                return;
            }
        }
        self.record("wrote", address, N);
    }

    fn record(&mut self, verb: &str, address: u32, length: usize) {
        self.misuse
            .get_or_insert_with(|| format!("it {verb} {length} bytes at {address:#010x}"));
    }
}

impl<R: Rules> Bus for Memory<R> {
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
        let (start, image) = self.rules.image();
        let mut word = [0; 4];
        for (byte, address) in word.iter_mut().zip(addr..) {
            if let Some(place) = place(start, image.len(), address, 1) {
                *byte = image[place.start];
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

/// A command as the computer asks for it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Command {
    pub(crate) opcode: u16,
    pub(crate) address: u32,
    pub(crate) length: u16,
    /// How many bytes of answer the computer waits for.
    pub(crate) wanted: u16,
}

impl Command {
    /// Returns the USB command block that M-Flasher sends. `tag` grows with each command.
    /// The bytes of the command that have no meaning are 0xff.
    fn block(self, tag: u32) -> [u8; BLOCK_BYTES] {
        let mut block = [0; BLOCK_BYTES];
        block[..4].copy_from_slice(b"USBC");
        block[4..8].copy_from_slice(&tag.to_le_bytes());
        block[8..12].copy_from_slice(&u32::from(self.wanted).to_le_bytes());
        block[12] = 0x80;
        block[14] = 16;
        block[15..].fill(0xff);
        block[15..17].copy_from_slice(&self.opcode.to_be_bytes());
        block[17..21].copy_from_slice(&self.address.to_be_bytes());
        block[21..23].copy_from_slice(&self.length.to_be_bytes());
        block
    }
}

/// The mask ROM with the program that it has loaded.
pub(crate) struct Rom<R> {
    cpu: Cpu,
    pub(crate) memory: Memory<R>,
    send: u32,
    handler: u32,
    pub(crate) parts: Vec<Vec<u8>>,
    tag: u32,
    step_limit: usize,
}

impl<R: Rules> Rom<R> {
    pub(crate) fn new(rules: R, step_limit: usize) -> Self {
        Self {
            cpu: Cpu::new(rules.image().0),
            memory: Memory {
                rules,
                parameters: [0; 12],
                handler: [0; 4],
                block: [0; BLOCK_BYTES],
                answer: [0; ANSWER_BYTES as usize],
                stack: ROM_STACK.map(|_| 0xee).collect(),
                misuse: None,
            },
            send: 0,
            handler: 0,
            parts: Vec::new(),
            tag: 0,
            step_limit,
        }
    }

    /// Returns the number of commands so far.
    pub(crate) const fn commands(&self) -> u32 {
        self.tag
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
        self.cpu.sp = ROM_STACK.end;
        self.cpu.rets = RETURN;
        self.cpu.pc = function;
        let code = self.memory.rules.code();

        for _ in 0..self.step_limit {
            let pc = self.cpu.pc;
            if pc == RETURN {
                if self.cpu.sp != ROM_STACK.end || self.cpu.regs[4..] != registers[4..] {
                    return Err("it changed a register that it must preserve".to_owned());
                }
                return Ok(self.cpu.regs[0]);
            }
            if pc == self.send {
                self.receive_part()?;
                continue;
            }
            if !code.contains(&pc) {
                return Err(format!("it jumped to {pc:#010x}"));
            }
            self.cpu
                .step(&mut self.memory)
                .map_err(|error| format!("{error:?} at {pc:#010x}"))?;
            if let Some(misuse) = &self.memory.misuse {
                return Err(format!("{misuse}, at {pc:#010x}"));
            }
            self.memory.rules.follow(pc, &self.cpu)?;
        }
        Err(format!(
            "it did not return within {} steps",
            self.step_limit
        ))
    }

    /// Acts as the send function, which may change every register that a callee does
    /// not have to preserve.
    fn receive_part(&mut self) -> Result<(), String> {
        let [address, length, ..] = self.cpu.regs;
        let bytes = usize::try_from(length).unwrap_or(usize::MAX);
        if bytes == 0 || bytes > PART_BYTES {
            return Err(format!("it sent a part of {bytes} bytes"));
        }
        if !(ROM_STACK.contains(&self.cpu.sp) || self.cpu.sp == ROM_STACK.end) {
            return Err("it called the ROM on its own stack".to_owned());
        }
        let answer = place(ANSWER, self.memory.answer.len(), address, bytes);
        let part = answer
            .map(|place| self.memory.answer[place].to_vec())
            .or_else(|| self.memory.rules.part(address, bytes))
            .ok_or_else(|| format!("it sent {bytes} bytes from {address:#010x}"))?;
        self.parts.push(part);
        self.cpu.pc = self.cpu.rets;
        self.cpu.rets = JUNK;
        self.cpu.regs[..4].fill(JUNK);
        self.cpu.flags = !self.cpu.flags & 0xf;
        Ok(())
    }

    /// Starts the program, which gets `send` as the address of the send function, and keeps
    /// the handler that it installs.
    pub(crate) fn install(&mut self, send: u32) -> Result<(), String> {
        self.send = send;
        let words = [send, RECEIVE, HANDLER_PLACE].map(u32::to_le_bytes);
        self.memory.parameters.copy_from_slice(words.as_flattened());
        self.memory.handler.fill(0);
        let start = self.memory.rules.image().0;
        let result = self.call(start, [PARAMETERS, 1])?;
        if result != 0 {
            return Err(format!("its start returned {result:#x}, expected 0"));
        }
        if !self.parts.is_empty() {
            return Err("it sent data before a command came".to_owned());
        }
        self.handler = u32::from_le_bytes(self.memory.handler);
        if !self.memory.rules.code().contains(&self.handler) {
            return Err(format!("it installed the handler {:#010x}", self.handler));
        }
        Ok(())
    }

    /// Sends a command to the handler and returns its result.
    pub(crate) fn command(&mut self, command: Command) -> Result<u32, String> {
        self.tag = self.tag.wrapping_add(1);
        self.memory.block = command.block(self.tag);
        self.memory.answer.fill(0x55);
        self.call(self.handler, [BLOCK, ANSWER])
    }

    pub(crate) fn expect_refusal(&mut self, command: Command) -> Result<(), String> {
        let result = self.command(command)?;
        if result != 0 || !self.parts.is_empty() {
            return Err(format!(
                "it returned {result:#x} and sent {} parts, expected 0 and none",
                self.parts.len()
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Command;

    /// The block of M-Flasher 0.13.0 for the first command, a read of 268 bytes.
    #[test]
    fn a_command_block_is_that_of_m_flasher() {
        let read = Command {
            opcode: 0xfd61,
            address: 0x01c7_f000,
            length: 268,
            wanted: 268,
        };
        let expected = [
            0x55, 0x53, 0x42, 0x43, 1, 0, 0, 0, 0x0c, 1, 0, 0, 0x80, 0, 16, 0xfd, 0x61, 0x01, 0xc7,
            0xf0, 0x00, 0x01, 0x0c, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        ];
        assert_eq!(read.block(1), expected);
    }
}
