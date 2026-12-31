use core::{fmt::Display, time::Duration};
use std::{
    ffi::OsString,
    fs::File,
    io::{ErrorKind, Read as _, Write},
    path::Path,
};

use vave_recovery::{DOWNLOAD_MESSAGE, StatusReport, TestCommand, WRITE_SECTOR_MESSAGE};

use crate::{
    Computer, Error,
    connection::{Connection, Firmware},
    message::{FlashChip, KeepAlive, Sector, Status, test_command, test_command_name},
    prove::{Proof, prove},
    records::{DUMP_BYTES, Records},
    step::{self, Task},
};

const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(60);
const WAIT_LIMIT: Duration = Duration::from_secs(60);
const WAIT_POLL: Duration = Duration::from_millis(250);

/// What the program prints when it is asked for help.
pub const USAGE: &str = "\
usage: vave-unit COMMAND

Talks to the FM-1 that is connected to this computer over USB MIDI.

  status         ask for the clock, the battery count, the supply flags, and
                 how busy the unit is, print the answer, and store it with the time in
                 vave-breaker/status below XDG_STATE_HOME or ~/.local/state
  keep-alive     send the keep-alive message every 60 s until the unit leaves
                 or has started again, which its uptime shows, or until nobody
                 reads the output any more. Print each answer, with its content
                 if that has changed
  wait           wait up to 60 s until the unit answers or comes back in
                 download mode
  test NAME      send a test command to a test build, once its status says that it is
                 one. The names are stop-main-loop, hold-main-loop,
                 stop-audio, stop-masked, panic, fail-starts-stopped,
                 fail-starts-without-usb, play-demo, and time-instructions
  prove NAME     trigger one recovery function of a test build, and end well only
                 if the unit did what it must do. The names are:
                 watchdog       wait until the count of starts is 0, stop the
                                main loop, and wait for the restart. The reset
                                cause names the watchdog, and the count is 1
                 failed-starts  make the next three starts fail, and wait for
                                download mode
                 usb-recovery   hold the main loop, and send the message that
                                asks for download mode. The unit leaves before
                                the main loop goes on
                 keep-alive     send nothing, and wait for download mode after
                                300 s
                 rec            wait until a person has switched the unit off and
                                on again with REC held, and it is in download mode.
                                Needs a count of 0, like the first two, and a
                                boot reason of 0, 1, or 3
  step NUMBER    carry out a step of the test of the second processor, CPU1, and
                 end well only if the test may go on. Waits until the count of
                 starts is 0, sends the command, and prints the result. NUMBER is
                 1, 3, 4, 5, 7, 8, or 9. Step 5 watches CPU1 for 14 s, sends the
                 message that asks for download mode, and leaves the unit there.
                 Step 8 takes some minutes and prints its times as answers to
                 status requests. Step 9 waits until a person has switched the
                 unit off for at least 10 s and on again
  flash-chip     ask a build that has looked at the flash chip at its start what
                 it has found, and print the answer. The refusal is 0 when
                 every look has passed, or the number of a refusal of vave-hal.
                 In a build that saves projects, it is the reason why the last
                 request for a project has failed, and from 64 on that is the
                 number of a KeepError of vave-demo
  write-sector   print the state of a build that may write one sector of the flash,
                 and send it the command. The first one restarts the unit, which
                 is then prepared, and the count of starts has to be 0. The second
                 one orders the write, which begins once the count is 0 again.
                 That takes 30 s and a keep-alive message. The sector lies in
                 the area for projects. The build erases nothing and answers with
                 a refusal if a project lies in its place
  sector         ask such a build how far it has come, and print the answer
  download-mode  send the message that asks for download mode
  records FILE   decode the 412 bytes of RAM from 0x01C7F000 in FILE

Prints lines of the form \"name = value\". A time is in seconds since 1970.

Exit status:
  0   done, and for wait, the unit answered
  1   a file, the output, or the computer failed
  2   wrong arguments
  3   found no unit
  4   found more than one unit
  5   the unit did not answer in time
  6   the answer of the unit is damaged
  7   the unit disappeared during the command, or started again during keep-alive
  8   the unit runs other firmware than vave-breaker, or for test, prove, and
      step, no test build that says so in its status, or for step, one that
      has no steps, or for write-sector, one that writes no sector
  9   another program uses the unit
  10  the unit is in download mode, for wait, prove, and step
  11  prove did not see what the unit must do. Except for 13, every other
      error of prove means that it did not trigger the function
  12  nobody switched the unit off for prove rec or step 9
  13  the unit started normally during prove rec, so REC was not held
  14  the boot record could not show whether REC works, so prove
      usb-recovery or keep-alive before rec
  15  the step did not end as the test needs it, so the test stops
  16  the unit stopped answering during a step, it is in download mode without a
      request, or the computer failed after the command. The message says what
      to do
  17  step 8 passed, but not all of its times arrived, so it can be repeated
  18  the count of starts is not 0 yet, so the unit would ignore write-sector
";

/// How a command that worked ended.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The command did its work.
    Done,
    /// The unit is in download mode, although the command waited for an answer.
    DownloadMode,
}

impl Outcome {
    /// Returns the exit status that stands for the outcome.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Done => 0,
            Self::DownloadMode => 10,
        }
    }
}

/// Carries out the command that `arguments` name, without the name of the
/// program, and prints the result to `output`.
///
/// # Examples
///
/// ```
/// use vave_unit::{LinuxComputer, Outcome, run};
///
/// let mut output = Vec::new();
/// let outcome = run(&["--help".into()], &LinuxComputer::new(), &mut output)?;
/// assert_eq!(outcome, Outcome::Done);
/// assert!(output.starts_with(b"usage: vave-unit COMMAND"));
/// # Ok::<(), vave_unit::Error>(())
/// ```
///
/// # Errors
///
/// Returns an error when the arguments name no command, and when the command
/// fails. What was printed before stays valid.
pub fn run<C: Computer>(
    arguments: &[OsString],
    computer: &C,
    output: &mut dyn Write,
) -> Result<Outcome, Error> {
    let (command, rest) = arguments.split_first().ok_or(Error::Usage)?;
    match (command.to_str().ok_or(Error::Usage)?, rest) {
        ("-h" | "--help", _) => print(output, USAGE)?,
        ("status", []) => status(computer, output)?,
        ("keep-alive", []) => return Err(keep_alive(computer, output)),
        ("wait", []) => return wait(computer, output),
        ("test", [name]) => {
            let command = name.to_str().and_then(test_command).ok_or(Error::Usage)?;
            test(command, computer, output)?;
        }
        ("prove", [name]) => {
            let proof = name
                .to_str()
                .and_then(Proof::from_name)
                .ok_or(Error::Usage)?;
            prove(proof, computer, output)?;
        }
        ("step", [name]) => {
            let task = name
                .to_str()
                .and_then(Task::from_name)
                .ok_or(Error::Usage)?;
            step::carry_out(task, computer, output)?;
        }
        ("flash-chip", []) => {
            let answer: FlashChip = Connection::open(computer, Firmware::Own)?.ask()?;
            print(output, answer)?;
        }
        ("write-sector", []) => {
            let state = write_sector(computer)?;
            print(output, format_args!("{state}sent = write-sector\n"))?;
        }
        ("sector", []) => {
            let answer: Sector = Connection::open(computer, Firmware::Own)?.ask()?;
            print(output, answer)?;
        }
        ("download-mode", []) => {
            Connection::open(computer, Firmware::Any)?.send(DOWNLOAD_MESSAGE)?;
            print(output, "sent = download-mode\n")?;
        }
        ("records", [file]) => print(output, Records::new(&read_dump(Path::new(file))?))?,
        _ => return Err(Error::Usage),
    }
    Ok(Outcome::Done)
}

fn status<C: Computer>(computer: &C, output: &mut dyn Write) -> Result<(), Error> {
    let answer: Status = Connection::open(computer, Firmware::Own)?.ask()?;
    let text = format!("time = {}\n{answer}", time(computer)?);
    print(output, &text)?;
    computer
        .store_status(&text)
        .map_err(Error::computer("store the status"))
}

fn test<C: Computer>(
    command: TestCommand,
    computer: &C,
    output: &mut dyn Write,
) -> Result<(), Error> {
    Connection::open_test_build(computer)?.send(command.message())?;
    print(
        output,
        format_args!("sent = {}\n", test_command_name(command)),
    )
}

/// Sends the command to write the sector, and returns what the unit has told before it.
///
/// A build that cannot write ignores the command, and so does one whose count of starts is
/// not 0, unless it is prepared already. The unit has no answer that would show that.
fn write_sector<C: Computer>(computer: &C) -> Result<Sector, Error> {
    let mut connection = Connection::open_test_build(computer)?;
    let state: Sector = connection.ask().map_err(|error| match error {
        Error::NoAnswer => Error::NoSector,
        error => error,
    })?;
    if !state.is_prepared() && connection.ask::<KeepAlive>()?.boot_count != 0 {
        return Err(Error::CountsStarts);
    }
    connection.send(WRITE_SECTOR_MESSAGE)?;
    Ok(state)
}

fn time<C: Computer>(computer: &C) -> Result<u64, Error> {
    computer
        .unix_time()
        .map_err(Error::computer("read the time"))
}

/// Sends the message until that is no longer possible, and returns why. The
/// device is open only during an exchange, so other commands work in between.
/// The time comes before every further message, because a closed output, such as
/// that of an ended SSH session, shows only when something is written to it.
fn keep_alive<C: Computer>(computer: &C, output: &mut dyn Write) -> Error {
    let mut last = None;
    let mut restarts = RestartCheck::default();
    loop {
        let start = computer.elapsed();
        let time = match time(computer) {
            Ok(time) => format!("time = {time}\n"),
            Err(error) => return error,
        };
        if last.is_some()
            && let Err(error) = print(output, &time)
        {
            return error;
        }
        let answer = Connection::open(computer, Firmware::Own).and_then(|mut connection| {
            let answer = connection.ask::<KeepAlive>()?;
            restarts.check(&mut connection, computer.elapsed())?;
            Ok(answer)
        });
        let state = match answer {
            Ok(answer) => format!("answer = received\n{answer}"),
            Err(Error::NoAnswer) if last.is_some() => "answer = none\n".to_owned(),
            Err(Error::DamagedAnswer) if last.is_some() => "answer = damaged\n".to_owned(),
            Err(Error::Busy) if last.is_some() => "answer = busy\n".to_owned(),
            Err(error) => return error,
        };
        let printed = match &last {
            None => print(output, format_args!("{time}{state}\n")),
            Some(last) if *last == state => print(output, "answer = unchanged\n\n"),
            Some(_) => print(output, format_args!("{state}\n")),
        };
        if let Err(error) = printed {
            return error;
        }
        last = Some(state);
        let used = computer.elapsed().saturating_sub(start);
        computer.sleep(KEEP_ALIVE_INTERVAL.saturating_sub(used));
    }
}

/// Notices from the uptime that the unit started again between two exchanges.
#[derive(Default)]
struct RestartCheck {
    /// The last uptime that the unit told, and when.
    last: Option<(Duration, Duration)>,
}

impl RestartCheck {
    /// The uptime has whole seconds, and an answer takes time.
    const TOLERANCE: Duration = Duration::from_secs(5);

    /// Asks for the uptime. A unit that does not tell it passes, because the keep-alive
    /// message has been answered.
    fn check<C: Computer>(
        &mut self,
        connection: &mut Connection<'_, C>,
        now: Duration,
    ) -> Result<(), Error> {
        let status = match connection.ask::<Status>() {
            Ok(status) => status,
            Err(Error::NoAnswer | Error::DamagedAnswer) => return Ok(()),
            Err(error) => return Err(error),
        };
        let uptime = Duration::from_secs(status.uptime_s().into());
        let expected = self.last.map(|(uptime, time)| {
            let expected = uptime + now.saturating_sub(time);
            expected.min(Duration::from_secs(StatusReport::MAX_UPTIME_S.into()))
        });
        self.last = Some((uptime, now));
        if expected.is_some_and(|expected| uptime + Self::TOLERANCE < expected) {
            Err(Error::Restarted)
        } else {
            Ok(())
        }
    }
}

/// Waits for the unit after a restart. One that is in download mode from the
/// start counts only at the end, because the restart may not have begun yet.
fn wait<C: Computer>(computer: &C, output: &mut dyn Write) -> Result<Outcome, Error> {
    let list = || {
        computer
            .download_devices()
            .map_err(Error::computer("list the USB devices"))
    };
    let start = computer.elapsed();
    let mut waiting_to_leave = list()?;
    loop {
        let present = list()?;
        waiting_to_leave.retain(|device| present.contains(device));
        let expired = computer.elapsed().saturating_sub(start) >= WAIT_LIMIT;
        if present.len() > waiting_to_leave.len() || (expired && !present.is_empty()) {
            print(output, "state = download-mode\n")?;
            return Ok(Outcome::DownloadMode);
        }
        let answer = Connection::open(computer, Firmware::Own)
            .and_then(|mut connection| connection.ask::<Status>());
        match answer {
            Ok(answer) => {
                let time = time(computer)?;
                print(
                    output,
                    format_args!("state = running\ntime = {time}\n{answer}"),
                )?;
                return Ok(Outcome::Done);
            }
            Err(error @ Error::SeveralUnits(_)) => return Err(error),
            Err(error) if expired => return Err(error),
            Err(_) => computer.sleep(WAIT_POLL),
        }
    }
}

fn read_dump(path: &Path) -> Result<[u8; DUMP_BYTES], Error> {
    let mut dump = [0; DUMP_BYTES];
    let mut file = File::open(path).map_err(Error::computer("read the dump"))?;
    match file.read_exact(&mut dump) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => {
            return Err(Error::WrongDumpLength);
        }
        result => result.map_err(Error::computer("read the dump"))?,
    }
    match file.read(&mut [0]) {
        Ok(0) => Ok(dump),
        Ok(_) => Err(Error::WrongDumpLength),
        Err(error) => Err(Error::computer("read the dump")(error)),
    }
}

/// Prints at once, because a script may read the output of a command that goes
/// on.
pub(crate) fn print(output: &mut dyn Write, text: impl Display) -> Result<(), Error> {
    write!(output, "{text}")
        .and_then(|()| output.flush())
        .map_err(Error::computer("write the output"))
}
