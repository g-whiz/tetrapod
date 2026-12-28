use core::time::Duration;
use std::io::{self, ErrorKind, Read as _, Write as _};

use vave_recovery::{MESSAGE_BYTES, SecondCoreAnswer};

use crate::{
    Computer, Error, MidiDevice,
    message::{Answer, Damaged, Half, Status},
    sysex::MessageReader,
};

pub(crate) const OWN_NAME: &str = "vave-breaker";
const UNIT_NAME: &str = "FM-1";

const POLL: Duration = Duration::from_millis(5);
/// Another run of this program holds the device for less time than this.
const BUSY_LIMIT: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_millis(200);
const EMPTYING_LIMIT: Duration = Duration::from_secs(1);
const ANSWER_LIMIT: Duration = Duration::from_secs(2);
const SEND_LIMIT: Duration = Duration::from_secs(1);

/// The firmware that a command may talk to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Firmware {
    /// Only builds of this project.
    Own,
    /// Whatever runs on the unit.
    Any,
}

/// The open MIDI device of the one unit.
#[derive(Debug)]
pub(crate) struct Connection<'computer, C: Computer> {
    computer: &'computer C,
    port: C::Port,
}

impl<'computer, C: Computer> Connection<'computer, C> {
    /// Opens the unit, and refuses when no device or more than one can be it.
    pub(crate) fn open(computer: &'computer C, firmware: Firmware) -> Result<Self, Error> {
        let device = find_unit(computer)?;
        if firmware == Firmware::Own && device.name() != OWN_NAME {
            return Err(Error::OtherFirmware(device.name().to_owned()));
        }
        let start = computer.elapsed();
        loop {
            match computer.open(&device) {
                Ok(port) => return Ok(Self { computer, port }),
                Err(error) if is_busy(&error) => {
                    if computer.elapsed().saturating_sub(start) >= BUSY_LIMIT {
                        return Err(Error::Busy);
                    }
                    computer.sleep(POLL);
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Err(Error::Disappeared(error));
                }
                Err(error) => return Err(Error::computer("open the MIDI device")(error)),
            }
        }
    }

    /// Opens the unit, and refuses any firmware that does not say that it is a test build.
    pub(crate) fn open_test_build(computer: &'computer C) -> Result<Self, Error> {
        let mut connection = Self::open(computer, Firmware::Own)?;
        let status: Status = connection.ask()?;
        if status.is_test_build() {
            Ok(connection)
        } else {
            Err(Error::NoTestBuild)
        }
    }

    /// Sends the request for the answer `A` and waits for it. It first reads the
    /// input empty, because an answer to an earlier request can wait there.
    pub(crate) fn ask<A: Answer>(&mut self) -> Result<A, Error> {
        self.empty_input()?;
        self.send(A::REQUEST)?;
        let start = self.computer.elapsed();
        let mut reader = MessageReader::default();
        let mut failure = Error::NoAnswer;
        while self.since(start) < ANSWER_LIMIT {
            for byte in self.receive()? {
                match reader.push(byte).as_deref().and_then(A::read) {
                    Some(Ok(answer)) => return Ok(answer),
                    Some(Err(Damaged)) => failure = Error::DamagedAnswer,
                    None => {}
                }
            }
        }
        Err(failure)
    }

    /// Asks for both halves of the answer about the test of the second processor. Its counter
    /// can move between them, but only the first half holds the counter.
    pub(crate) fn ask_second_core(&mut self) -> Result<SecondCoreAnswer, Error> {
        let Half(first) = self.ask::<Half<0>>()?;
        let Half(second) = self.ask::<Half<1>>()?;
        SecondCoreAnswer::from_messages([first, second]).ok_or(Error::DamagedAnswer)
    }

    /// Asks for the first half alone, and returns whether it came.
    pub(crate) fn knows_second_core(&mut self) -> Result<bool, Error> {
        match self.ask::<Half<0>>() {
            Ok(_) => Ok(true),
            Err(Error::NoAnswer) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn send(&mut self, message: [u8; MESSAGE_BYTES]) -> Result<(), Error> {
        let start = self.computer.elapsed();
        let mut rest: &[u8] = &message;
        while !rest.is_empty() {
            match self.port.write(rest) {
                Ok(0) => return Err(Error::Disappeared(ErrorKind::WriteZero.into())),
                Ok(count) => rest = rest.get(count..).unwrap_or_default(),
                Err(error) if is_not_ready(&error) => {
                    if self.since(start) >= SEND_LIMIT {
                        return Err(Error::computer("send to the unit")(
                            ErrorKind::TimedOut.into(),
                        ));
                    }
                    self.computer.sleep(POLL);
                }
                Err(error) => return Err(Error::Disappeared(error)),
            }
        }
        Ok(())
    }

    /// Reads until nothing has come for a while. A stream that never stops, such
    /// as a MIDI clock, ends the wait too, because an old answer comes first.
    fn empty_input(&mut self) -> Result<(), Error> {
        let start = self.computer.elapsed();
        let mut last = start;
        while self.since(last) < QUIET && self.since(start) < EMPTYING_LIMIT {
            if !self.receive()?.is_empty() {
                last = self.computer.elapsed();
            }
        }
        Ok(())
    }

    /// Returns the bytes that have arrived, or none after a short wait.
    fn receive(&mut self) -> Result<Vec<u8>, Error> {
        let mut buffer = [0; 256];
        match self.port.read(&mut buffer) {
            Ok(0) => Err(Error::Disappeared(ErrorKind::UnexpectedEof.into())),
            Ok(count) => Ok(buffer.into_iter().take(count).collect()),
            Err(error) if is_not_ready(&error) => {
                self.computer.sleep(POLL);
                Ok(Vec::new())
            }
            Err(error) => Err(Error::Disappeared(error)),
        }
    }

    fn since(&self, start: Duration) -> Duration {
        self.computer.elapsed().saturating_sub(start)
    }
}

fn find_unit<C: Computer>(computer: &C) -> Result<MidiDevice, Error> {
    let mut units = computer
        .midi_devices()
        .map_err(Error::computer("list the MIDI devices"))?;
    units.retain(|device| device.name() == OWN_NAME || device.name().contains(UNIT_NAME));
    let count = units.len();
    match units.pop() {
        None => Err(Error::NoUnit),
        Some(unit) if count == 1 => Ok(unit),
        Some(_) => Err(Error::SeveralUnits(count)),
    }
}

fn is_busy(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::WouldBlock | ErrorKind::ResourceBusy
    )
}

fn is_not_ready(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}
