//! What the image sends to the display.

use vave_panel::{PROGRAMMING_COMMANDS, START_UP, Step, Steps};

const SPI_BYTE: u32 = 0x1_1d08;
const SPI_ADDRESS: u32 = 0x1_1d0c;
const SPI_COUNT: u32 = 0x1_1d10;
const PORT_C_OUTPUT: u32 = 0x5_0080;
const DATA_PIN: u32 = 1 << 8;

const WAIT_TOLERANCE_US: u64 = 100;
const DISPLAY_ON: u8 = 0x29;
const PIXELS: u8 = 0x2c;
/// What the driver of the board support crate sends before the start-up.
const DRIVER_START: [(u8, &[u8]); 6] = [
    (0x01, &[]),
    (0x11, &[]),
    (0x3a, &[0x55]),
    (0x36, &[0]),
    (0x21, &[]),
    (0x13, &[]),
];
/// The commands and data bytes that are kept. The start needs fewer.
const KEPT_COMMANDS: usize = 64;
const KEPT_BYTES: usize = 16;

/// A command with its first data bytes.
#[derive(Clone, Debug)]
struct Sent {
    command: u8,
    data: Vec<u8>,
    bytes: usize,
    first_cycle: u64,
    last_cycle: u64,
}

/// The commands that the display has got since the last reset.
#[derive(Clone, Debug, Default)]
pub(crate) struct PanelLog {
    sent: Vec<Sent>,
    is_full: bool,
    has_shown: bool,
    programming: Option<u8>,
    early_data: bool,
}

/// What a write to a register sends to the display.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Transfer {
    Command(u8),
    Data(u8),
    /// Some commands from the memory.
    CommandMemory(MemoryPart),
    /// Some data from the memory.
    DataMemory(MemoryPart),
}

/// Bytes in the memory of the image.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MemoryPart {
    pub(crate) start: u32,
    pub(crate) bytes: u32,
}

impl PanelLog {
    /// Returns what a write sends. `read` reads a register.
    pub(crate) fn transfer(
        address: u32,
        value: u32,
        mut read: impl FnMut(u32) -> u32,
    ) -> Option<Transfer> {
        if !matches!(address, SPI_BYTE | SPI_COUNT) {
            return None;
        }
        let [byte, ..] = value.to_le_bytes();
        let part = MemoryPart {
            start: read(SPI_ADDRESS),
            bytes: value,
        };
        let is_data = read(PORT_C_OUTPUT) & DATA_PIN != 0;
        Some(match (address == SPI_BYTE, is_data) {
            (true, true) => Transfer::Data(byte),
            (true, false) => Transfer::Command(byte),
            (false, true) => Transfer::DataMemory(part),
            (false, false) => Transfer::CommandMemory(part),
        })
    }

    pub(crate) fn command(&mut self, command: u8, cycle: u64) {
        if PROGRAMMING_COMMANDS.contains(&command) {
            self.programming = Some(command);
        }
        self.has_shown |= command == DISPLAY_ON;
        self.is_full |= self.sent.len() == KEPT_COMMANDS;
        if !self.is_full {
            self.sent.push(Sent {
                command,
                data: Vec::new(),
                bytes: 0,
                first_cycle: cycle,
                last_cycle: cycle,
            });
        }
    }

    pub(crate) fn data(&mut self, bytes: impl ExactSizeIterator<Item = u8>, cycle: u64) {
        if self.is_full {
            return;
        }
        let Some(last) = self.sent.last_mut() else {
            self.early_data = true;
            return;
        };
        last.bytes += bytes.len();
        last.last_cycle = cycle;
        let room = KEPT_BYTES - last.data.len();
        last.data.extend(bytes.take(room));
    }

    /// Checks that no command has programmed the permanent memory of the display.
    pub(crate) fn misuse(&self) -> Option<String> {
        self.programming
            .map(|command| format!("the image sent the command {command:#04x} to the display, which programs its permanent memory"))
    }

    /// Checks that the display got exactly the start of the driver, the whole start-up
    /// with its waits, and then a picture.
    pub(crate) fn check_start(&self, mhz: u32) -> Result<(), String> {
        if self.early_data {
            return Err("the display got data before the first command".to_owned());
        }
        let mut sent = self.sent.iter();
        let mut expect = |command: u8, data: &[u8]| match sent.next() {
            Some(found)
                if found.command == command && found.data == data && found.bytes == data.len() =>
            {
                Ok(found)
            }
            found => Err(format!(
                "the display got {}, expected the command {command:#04x} with {data:02x?}",
                found.map_or_else(|| "nothing".to_owned(), describe)
            )),
        };
        for (command, data) in DRIVER_START {
            expect(command, data)?;
        }
        let mut ready_at = 0;
        let mut last_cycle = 0;
        for step in Steps::new(START_UP) {
            match step {
                Step::Send { command, data } => {
                    let found = expect(command, data)?;
                    if found.first_cycle < ready_at {
                        return Err(format!(
                            "the command {command:#04x} came {} us too early",
                            (ready_at - found.first_cycle) / u64::from(mhz)
                        ));
                    }
                    last_cycle = found.last_cycle;
                }
                Step::Wait(millis) => {
                    let us = u64::from(millis) * 1_000 - WAIT_TOLERANCE_US;
                    ready_at = last_cycle + us * u64::from(mhz);
                }
            }
        }
        let window: Vec<u8> = sent.by_ref().take(3).map(|sent| sent.command).collect();
        if window != [0x2a, 0x2b, PIXELS] {
            return Err(format!(
                "the commands {window:02x?} follow the start-up, expected a picture"
            ));
        }
        if self.has_shown {
            Ok(())
        } else {
            Err("the image never switched the display on".to_owned())
        }
    }
}

fn describe(sent: &Sent) -> String {
    let Sent {
        command,
        data,
        bytes,
        ..
    } = sent;
    format!("the command {command:#04x} with {bytes} bytes {data:02x?}")
}

#[cfg(test)]
mod tests {
    use super::{DISPLAY_ON, DRIVER_START, PanelLog};
    use vave_panel::{PROGRAMMING_COMMANDS, START_UP, Step, Steps};

    const MHZ: u32 = 1;

    struct Sender {
        log: PanelLog,
        now: u64,
    }

    impl Sender {
        fn send(&mut self, command: u8, data: &[u8]) {
            self.now += 1;
            self.log.command(command, self.now);
            if !data.is_empty() {
                self.log.data(data.iter().copied(), self.now);
            }
        }

        fn send_stream(&mut self, stream: &[u8], wait_us: u64) {
            for step in Steps::new(stream) {
                match step {
                    Step::Send { command, data } => self.send(command, data),
                    Step::Wait(millis) => self.now += u64::from(millis) * wait_us,
                }
            }
        }
    }

    /// Sends a whole start with another start-up and other waits.
    fn start(stream: &[u8], wait_us: u64) -> Sender {
        let mut sender = Sender {
            log: PanelLog::default(),
            now: 0,
        };
        for (command, data) in DRIVER_START {
            sender.send(command, data);
        }
        sender.send_stream(stream, wait_us);
        for command in [0x2a, 0x2b, 0x2c, DISPLAY_ON] {
            sender.send(command, &[]);
        }
        sender
    }

    #[test]
    fn the_whole_start_is_accepted() {
        let log = start(START_UP, 1_000).log;
        assert_eq!(log.check_start(MHZ), Ok(()));
        assert_eq!(log.misuse(), None);
    }

    #[test]
    fn every_other_byte_of_the_start_up_is_noticed() {
        for place in 0..START_UP.len() {
            let mut stream = START_UP.to_vec();
            stream[place] ^= 0x40;
            let log = start(&stream, 1_000).log;
            let is_longer_wait = stream[place] > START_UP[place]
                && place >= 2
                && START_UP[place - 2..place] == [0, 1];
            assert_eq!(log.check_start(MHZ).is_ok(), is_longer_wait, "{place}");
        }
    }

    #[test]
    fn a_missing_or_additional_command_is_noticed() {
        let cut = &START_UP[..START_UP.len() - 2];
        assert!(start(cut, 1_000).log.check_start(MHZ).is_err());
        let longer = [START_UP, &[0x26, 1, 1]].concat();
        assert!(start(&longer, 1_000).log.check_start(MHZ).is_err());
        assert!(start(&[], 1_000).log.check_start(MHZ).is_err());
    }

    #[test]
    fn waits_that_are_too_short_are_noticed() {
        let error = start(START_UP, 900).log.check_start(MHZ).unwrap_err();
        assert!(error.contains("too early"), "{error}");
    }

    #[test]
    fn a_command_that_programs_permanent_memory_is_noticed_at_any_time() {
        for command in PROGRAMMING_COMMANDS {
            let mut sender = start(START_UP, 1_000);
            for _ in 0..1_000 {
                sender.send(0x2c, &[0; 20]);
            }
            assert_eq!(sender.log.misuse(), None);
            sender.send(command, &[]);
            assert!(sender.log.misuse().is_some(), "{command:#x}");
        }
    }
}
