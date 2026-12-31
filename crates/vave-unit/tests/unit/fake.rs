extern crate alloc;

use alloc::{collections::VecDeque, rc::Rc};
use core::{cell::RefCell, time::Duration};
use std::io::{self, ErrorKind, Read, Write};

use vave_unit::{Computer, DownloadDevice, Error, MidiDevice, Outcome, run};

pub(crate) const START_TIME: u64 = 1_800_000_000;

pub(crate) const STATUS_REQUEST: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x03, 0xf7];
pub(crate) const KEEP_ALIVE: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x01, 0xf7];

/// The same answer from a build that also tells its load.
pub(crate) const STATUS_WITH_LOAD: [u8; 44] = [
    0xf0, 0x7d, 0x56, 0x42, 0x04, 2, 1, 25, 1, 4, 100, 0x41, 1, 1, 1, 3, 16, 6, 32, 0, 2, 11, 1, 0,
    1, 0, 2, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 1, 0, 127, 127, 127, 127, 0xf7,
];
pub(crate) const LOAD_TEXT: &str = "\
ram_code_refused = no
block_mean_permille = 400
block_slowest_permille = 800
late_blocks = 2
pictures_per_s = 11
display = yes
blocks = 16386
values = 5 0 128 268435455
last_stop = exception at 0x03ffffff or above
last_stop_text = the address does not fit into the status, maybe from the image before a flash
last_stop_unknown = a fault of CPU1 may have caused this and makes the address meaningless, but this start has cleared the words that would show it
";

/// A status answer with the battery count 612, the 5 V present, and an uptime of
/// 16,513 s.
pub(crate) const STATUS: [u8; 16] = [
    0xf0, 0x7d, 0x56, 0x42, 0x04, 1, 1, 25, 1, 4, 100, 0x41, 1, 1, 1, 0xf7,
];
pub(crate) const STATUS_TEXT: &str = "\
clock = switched
clock_mhz = 320.1
battery = 612
external_power = yes
charger_enabled = no
charge_full = no
test_build = unknown
uptime_s = 16513
";

/// The answer of a test build.
pub(crate) const TEST_STATUS: [u8; 44] = {
    let mut answer = STATUS_WITH_LOAD;
    answer[11] |= 1 << 5;
    answer
};

/// The answer to a keep-alive message after power-on.
pub(crate) const ALIVE: [u8; 12] = [0xf0, 0x7d, 0x56, 0x42, 0x02, 1, 0x01, 0x01, 1, 0, 0, 0xf7];

type Event = Box<dyn FnOnce(&mut World)>;
type Reaction = Box<dyn FnMut(&mut World, &[u8])>;

/// Something that the computer can fail at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Task {
    ListDevices,
    TellTime,
    Store,
}

/// Everything outside the program: the clock, the USB devices, and the unit.
#[derive(Default)]
pub(crate) struct World {
    now: Duration,
    events: Vec<(Duration, Event)>,
    input: VecDeque<u8>,
    pub(crate) names: Vec<&'static str>,
    pub(crate) downloads: Vec<&'static str>,
    /// The sent messages, with the time of each.
    pub(crate) sent: Vec<(Duration, Vec<u8>)>,
    pub(crate) stored: Vec<String>,
    /// Why the device cannot be opened, if it cannot.
    pub(crate) open_error: Option<ErrorKind>,
    /// Lets reads and writes take no byte, as at the end of a file.
    pub(crate) ended: bool,
    pub(crate) failing: Vec<Task>,
    /// The bytes that one write takes.
    pub(crate) write_limit: Option<usize>,
    pub(crate) opened: usize,
}

impl World {
    /// Lets the unit send `bytes` after `milliseconds`.
    pub(crate) fn answer_after(&mut self, milliseconds: u64, bytes: &[u8]) {
        let bytes = bytes.to_vec();
        self.after(milliseconds, move |world| world.input.extend(bytes));
    }

    pub(crate) fn after(&mut self, milliseconds: u64, event: impl FnOnce(&mut Self) + 'static) {
        let due = self.now + Duration::from_millis(milliseconds);
        self.events.push((due, Box::new(event)));
    }

    pub(crate) const fn now(&self) -> Duration {
        self.now
    }

    fn advance(&mut self, time: Duration) {
        let end = self.now + time;
        loop {
            let next = self
                .events
                .iter()
                .enumerate()
                .filter(|(_, (due, _))| *due <= end)
                .min_by_key(|(_, (due, _))| *due)
                .map(|(index, _)| index);
            let Some(index) = next else { break };
            let (due, event) = self.events.remove(index);
            self.now = self.now.max(due);
            event(self);
        }
        self.now = end;
    }
}

/// A computer whose clock moves only when the program waits.
pub(crate) struct Fake {
    world: Rc<RefCell<World>>,
    reaction: Rc<RefCell<Reaction>>,
}

impl Fake {
    /// Creates a computer with one MIDI device of this name, and a unit that
    /// calls `reaction` with each message that it receives.
    pub(crate) fn new(
        name: &'static str,
        reaction: impl FnMut(&mut World, &[u8]) + 'static,
    ) -> Self {
        let fake = Self {
            world: Rc::default(),
            reaction: Rc::new(RefCell::new(Box::new(reaction))),
        };
        fake.world().names.push(name);
        fake
    }

    /// Creates a computer with a unit that answers every request as it should.
    pub(crate) fn healthy() -> Self {
        Self::with_status(&STATUS)
    }

    /// Creates the same with a test build.
    pub(crate) fn test_build() -> Self {
        Self::with_status(&TEST_STATUS)
    }

    fn with_status(status: &'static [u8]) -> Self {
        Self::new("vave-breaker", move |world, message| {
            if message == STATUS_REQUEST {
                world.answer_after(3, status);
            } else if message == KEEP_ALIVE {
                world.answer_after(3, &ALIVE);
            }
        })
    }

    pub(crate) fn world(&self) -> core::cell::RefMut<'_, World> {
        self.world.borrow_mut()
    }

    pub(crate) fn sent(&self) -> Vec<Vec<u8>> {
        let world = self.world();
        world
            .sent
            .iter()
            .map(|(_, message)| message.clone())
            .collect()
    }

    /// Runs a command and returns what it printed.
    pub(crate) fn run(&self, arguments: &[&str]) -> (Result<Outcome, Error>, String) {
        let arguments: Vec<_> = arguments.iter().map(Into::into).collect();
        let mut output = Vec::new();
        let result = run(&arguments, self, &mut output);
        (
            result,
            String::from_utf8(output).expect("the output is text"),
        )
    }

    /// Runs a command that has to fail, and returns its exit status.
    pub(crate) fn fail(&self, arguments: &[&str]) -> u8 {
        let (result, output) = self.run(arguments);
        assert_eq!(output, "");
        result.expect_err("the command fails").exit_code()
    }
}

impl Computer for Fake {
    type Port = Port;

    fn midi_devices(&self) -> io::Result<Vec<MidiDevice>> {
        let world = self.world();
        if world.failing.contains(&Task::ListDevices) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(world
            .names
            .iter()
            .map(|name| MidiDevice::new((*name).to_owned(), "/tmp/midi".into()))
            .collect())
    }

    fn download_devices(&self) -> io::Result<Vec<DownloadDevice>> {
        let world = self.world();
        if world.failing.contains(&Task::ListDevices) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(world
            .downloads
            .iter()
            .map(|connection| DownloadDevice::new((*connection).to_owned()))
            .collect())
    }

    fn open(&self, _: &MidiDevice) -> io::Result<Port> {
        let mut world = self.world();
        if let Some(kind) = world.open_error {
            return Err(kind.into());
        }
        world.opened += 1;
        Ok(Port {
            world: Rc::clone(&self.world),
            reaction: Rc::clone(&self.reaction),
            written: Vec::new(),
        })
    }

    fn unix_time(&self) -> io::Result<u64> {
        let world = self.world();
        if world.failing.contains(&Task::TellTime) {
            return Err(io::Error::other("the clock is wrong"));
        }
        Ok(START_TIME + world.now.as_secs())
    }

    fn elapsed(&self) -> Duration {
        self.world().now
    }

    fn sleep(&self, time: Duration) {
        self.world().advance(time);
    }

    fn store_status(&self, text: &str) -> io::Result<()> {
        let mut world = self.world();
        if world.failing.contains(&Task::Store) {
            return Err(ErrorKind::StorageFull.into());
        }
        world.stored.push(text.to_owned());
        Ok(())
    }
}

/// The open MIDI device of a [`Fake`].
pub(crate) struct Port {
    world: Rc<RefCell<World>>,
    reaction: Rc<RefCell<Reaction>>,
    written: Vec<u8>,
}

impl Drop for Port {
    fn drop(&mut self) {
        self.world.borrow_mut().opened -= 1;
    }
}

impl Read for Port {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut world = self.world.borrow_mut();
        if world.names.is_empty() {
            return Err(io::Error::other("no such device"));
        }
        if world.ended {
            return Ok(0);
        }
        if world.input.is_empty() {
            return Err(ErrorKind::WouldBlock.into());
        }
        world.input.read(buffer)
    }
}

impl Write for Port {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut world = self.world.borrow_mut();
        if world.names.is_empty() {
            return Err(io::Error::other("no such device"));
        }
        if world.ended {
            return Ok(0);
        }
        let count = world.write_limit.unwrap_or(bytes.len()).min(bytes.len());
        if count == 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        self.written.extend_from_slice(&bytes[..count]);
        if self.written.ends_with(&[0xf7]) {
            let message = core::mem::take(&mut self.written);
            let now = world.now;
            world.sent.push((now, message.clone()));
            (self.reaction.borrow_mut())(&mut world, &message);
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
