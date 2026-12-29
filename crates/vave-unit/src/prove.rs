use core::{fmt::Display, time::Duration};
use std::io::Write;

use vave_recovery::{DOWNLOAD_MESSAGE, Reason, TestCommand};

use crate::{
    Computer, Error,
    command::print,
    connection::{Connection, Firmware, OWN_NAME},
    message::{Answer, KeepAlive, Status},
};

const POLL: Duration = Duration::from_millis(50);
/// The gap that lets the main loop take a command before the next message.
const COMMAND_TIME: Duration = Duration::from_millis(200);
const HOLD: Duration = Duration::from_secs(TestCommand::HOLD_SECONDS as u64);
/// A reset by the watchdog and the start after it take about 10 s.
const RESTART_LIMIT: Duration = Duration::from_secs(60);
/// A test build clears its count 30 s after the start.
const CLEAR_LIMIT: Duration = Duration::from_secs(60);
const CLEAR_POLL: Duration = Duration::from_secs(1);
/// Four resets by the watchdog lead to download mode.
const FAILED_STARTS_LIMIT: Duration = Duration::from_secs(90);
const ARRIVAL_LIMIT: Duration = Duration::from_secs(20);
/// After this time without a keep-alive message, a test build enters download
/// mode.
const KEEP_ALIVE_LIMIT: Duration = Duration::from_secs(300);
const KEEP_ALIVE_TOLERANCE: Duration = Duration::from_secs(10);
/// Less than [`KEEP_ALIVE_LIMIT`], which would lead to download mode too.
pub(crate) const PERSON_LIMIT: Duration = Duration::from_secs(240);
/// The time that a person has to switch the unit on again.
pub(crate) const SWITCH_ON_LIMIT: Duration = Duration::from_secs(60);
/// A unit that stays connected for this time has started its firmware normally.
const NORMAL_START_TIME: Duration = Duration::from_secs(5);

/// A recovery function that a test build can show on the unit.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Proof {
    Watchdog,
    FailedStarts,
    UsbRecovery,
    KeepAlive,
    Rec,
}

impl Proof {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "watchdog" => Some(Self::Watchdog),
            "failed-starts" => Some(Self::FailedStarts),
            "usb-recovery" => Some(Self::UsbRecovery),
            "keep-alive" => Some(Self::KeepAlive),
            "rec" => Some(Self::Rec),
            _ => None,
        }
    }
}

/// Triggers the function, and returns only once the unit did what it must do.
///
/// - After the trigger every error is [`Error::NotProven`], because the unit may
///   have failed then. The one exception is [`Error::NormalStart`], because the key
///   REC was not held then.
/// - Before the trigger only a count of starts that does not return to 0 is
///   [`Error::NotProven`], because the core has to clear it after an answer.
/// - Any other error says that the function was not triggered.
pub(crate) fn prove<C: Computer>(
    proof: Proof,
    computer: &C,
    output: &mut dyn Write,
) -> Result<(), Error> {
    match (downloads(computer)?, is_connected(computer)?) {
        (0, _) => {}
        (1, false) => return Err(Error::InDownloadMode),
        (waiting, connected) => {
            return Err(Error::SeveralUnits(waiting + usize::from(connected)));
        }
    }
    drop(Connection::open_test_build(computer)?);
    let before = match proof {
        Proof::Watchdog | Proof::FailedStarts | Proof::Rec => cleared(computer)?,
        Proof::UsbRecovery | Proof::KeepAlive => ask(computer)?,
    };
    if matches!(proof, Proof::Rec) && !shows_a_new_reason(before.reason) {
        return Err(Error::AmbiguousReason(before.reason));
    }
    print(output, format_args!("moment = before\n{before}"))?;
    let mut trial = Trial {
        computer,
        output,
        start: computer.elapsed(),
        triggered: false,
    };
    let result = match proof {
        Proof::Watchdog => trial.watchdog(before),
        Proof::FailedStarts => trial.failed_starts(),
        Proof::UsbRecovery => trial.usb_recovery(),
        Proof::KeepAlive => trial.keep_alive(),
        Proof::Rec => trial.rec(),
    };
    result.map_err(|error| {
        let is_final = matches!(error, Error::NotProven(_) | Error::NormalStart);
        if trial.triggered && !is_final {
            Error::NotProven(format!("the check ended early: {error}"))
        } else {
            error
        }
    })
}

fn not_proven(reason: &str) -> Error {
    Error::NotProven(reason.to_owned())
}

struct Trial<'a, C: Computer> {
    computer: &'a C,
    output: &'a mut dyn Write,
    start: Duration,
    triggered: bool,
}

impl<'a, C: Computer> Trial<'a, C> {
    /// Stops the main loop and waits for the answer of the next start.
    ///
    /// The core answers while the main loop stands still, so an answer counts only
    /// once the unit has left USB or its uptime is shorter. An exchange that fails is
    /// repeated until the time is over, because a unit that starts does not answer yet.
    fn watchdog(&mut self, before: KeepAlive) -> Result<(), Error> {
        let uptime_s = ask::<_, Status>(self.computer)?.uptime_s();
        drop(self.send(TestCommand::StopMainLoop)?);
        let mut restarted = false;
        let mut failure = None;
        while self.since_start() < RESTART_LIMIT {
            if downloads(self.computer)? > 0 {
                self.report("state = download-mode\n")?;
                return Err(not_proven(
                    "it entered download mode, so the RAM lost the boot record",
                ));
            }
            let connected = is_connected(self.computer)?;
            restarted |= !connected;
            if connected && !restarted {
                match ask::<_, Status>(self.computer) {
                    Ok(now) => {
                        restarted = now.uptime_s() < uptime_s;
                        failure = None;
                    }
                    Err(error) => failure = Some(error),
                }
            }
            if connected && restarted {
                let after: KeepAlive = match ask(self.computer) {
                    Ok(after) => after,
                    Err(error) => {
                        failure = Some(error);
                        self.computer.sleep(POLL);
                        continue;
                    }
                };
                self.report_time("answered_after_ms")?;
                self.report(format_args!("moment = after\n{after}"))?;
                return if !after.is_watchdog_reset() {
                    Err(not_proven("the reset cause does not name the watchdog"))
                } else if after.boot_count != before.boot_count + 1 {
                    Err(not_proven("the boot record did not go on counting"))
                } else {
                    Ok(())
                };
            }
            self.computer.sleep(POLL);
        }
        let reason = if restarted {
            "it did not answer after it left"
        } else {
            "the watchdog did not restart it"
        };
        Err(match failure {
            None | Some(Error::NoAnswer | Error::NoUnit | Error::Disappeared(_)) => {
                not_proven(reason)
            }
            Some(error) => Error::NotProven(format!("{reason}, the last exchange failed: {error}")),
        })
    }

    /// Makes the next starts fail and waits for download mode. The firmware ignores the
    /// command unless the count is 0.
    fn failed_starts(&mut self) -> Result<(), Error> {
        drop(self.send(TestCommand::FailStartsStopped)?);
        self.wait_for_download_mode(FAILED_STARTS_LIMIT)
    }

    /// Asks for download mode while the main loop is held, and waits for it.
    fn usb_recovery(&mut self) -> Result<(), Error> {
        let mut connection = self.send(TestCommand::HoldMainLoop)?;
        self.computer.sleep(COMMAND_TIME);
        connection.send(DOWNLOAD_MESSAGE)?;
        drop(connection);
        self.report("sent = download-mode\n")?;
        if !self.leaves_before(HOLD)? {
            return Err(not_proven("it did not leave while its main loop was held"));
        }
        self.report_time("left_after_ms")?;
        self.wait_for_download_mode(HOLD + ARRIVAL_LIMIT)
    }

    /// Sends nothing more, and waits for download mode at the time that the last
    /// keep-alive message allows.
    fn keep_alive(&mut self) -> Result<(), Error> {
        self.triggered = true;
        self.report(format_args!(
            "waiting = {} s without a keep-alive message\n",
            KEEP_ALIVE_LIMIT.as_secs()
        ))?;
        if !self.leaves_before(KEEP_ALIVE_LIMIT + KEEP_ALIVE_TOLERANCE)? {
            return Err(not_proven(
                "it stayed connected without keep-alive messages",
            ));
        }
        let left = self.since_start();
        self.report_time("left_after_ms")?;
        if left + KEEP_ALIVE_TOLERANCE < KEEP_ALIVE_LIMIT {
            return Err(not_proven("it left before its keep-alive time was over"));
        }
        self.wait_for_download_mode(left + ARRIVAL_LIMIT)
    }

    /// Waits until a person has started the unit with the key REC held.
    fn rec(&mut self) -> Result<(), Error> {
        self.report(format_args!(
            "action = switch the unit off within {} s, hold REC, switch it on within {} s, and keep REC held for about 3 s\n",
            PERSON_LIMIT.as_secs(),
            SWITCH_ON_LIMIT.as_secs()
        ))?;
        if !self.leaves_before(PERSON_LIMIT)? {
            return Err(Error::NotTriggered);
        }
        self.triggered = true;
        let left = self.since_start();
        self.report_time("left_after_ms")?;
        let mut returned = None;
        while self.since_start() < left + SWITCH_ON_LIMIT {
            if downloads(self.computer)? > 0 {
                return self.report_arrival();
            }
            if is_connected(self.computer)? {
                let since = *returned.get_or_insert(self.since_start());
                if self.since_start() >= since + NORMAL_START_TIME {
                    break;
                }
            } else {
                returned = None;
            }
            self.computer.sleep(POLL);
        }
        Err(if returned.is_some() {
            Error::NormalStart
        } else {
            not_proven("it did not come back on USB")
        })
    }

    /// Sends the command that triggers the function, and returns the open connection.
    fn send(&mut self, command: TestCommand) -> Result<Connection<'a, C>, Error> {
        let mut connection = Connection::open(self.computer, Firmware::Own)?;
        self.start = self.computer.elapsed();
        connection.send(command.message())?;
        self.triggered = true;
        let name = crate::message::test_command_name(command);
        self.report(format_args!("sent = {name}\n"))?;
        Ok(connection)
    }

    fn leaves_before(&self, limit: Duration) -> Result<bool, Error> {
        while self.since_start() < limit {
            if !is_connected(self.computer)? {
                return Ok(true);
            }
            self.computer.sleep(POLL);
        }
        Ok(false)
    }

    fn report_arrival(&mut self) -> Result<(), Error> {
        self.report_time("arrived_after_ms")?;
        self.report("state = download-mode\n")
    }

    fn wait_for_download_mode(&mut self, limit: Duration) -> Result<(), Error> {
        while self.since_start() < limit {
            if downloads(self.computer)? > 0 {
                return self.report_arrival();
            }
            self.computer.sleep(POLL);
        }
        Err(not_proven("it did not reach download mode in time"))
    }

    fn since_start(&self) -> Duration {
        self.computer.elapsed().saturating_sub(self.start)
    }

    fn report_time(&mut self, name: &str) -> Result<(), Error> {
        let time = self.since_start().as_millis();
        self.report(format_args!("{name} = {time}\n"))
    }

    fn report(&mut self, text: impl Display) -> Result<(), Error> {
        print(self.output, text)
    }
}

/// Returns whether a record with this reason changes when the unit is switched off
/// and on until the core enters download mode.
///
/// REC through M-Bootloader leaves the record alone, so only a changed record can
/// show that the core acted instead. The reasons for which this holds need a
/// message, or more time than a person has.
fn shows_a_new_reason(reason: u8) -> bool {
    match Reason::from_number(reason.into()) {
        Some(Reason::Message | Reason::KeepAlive) => true,
        Some(Reason::FailedStarts | Reason::RecKey | Reason::LostRecord | Reason::Watchdog) => {
            false
        }
        None => reason == 0,
    }
}

/// Asks until the count of starts is 0. A test build clears it only after an
/// answer and some time, so another count could change right after the answer.
/// The device is open only during an exchange, so other commands work in between.
pub(crate) fn cleared<C: Computer>(computer: &C) -> Result<KeepAlive, Error> {
    let start = computer.elapsed();
    loop {
        let state: KeepAlive = ask(computer)?;
        if state.boot_count == 0 {
            return Ok(state);
        }
        if computer.elapsed().saturating_sub(start) >= CLEAR_LIMIT {
            return Err(not_proven("its count of starts did not return to 0"));
        }
        computer.sleep(CLEAR_POLL);
    }
}

pub(crate) fn ask<C: Computer, A: Answer>(computer: &C) -> Result<A, Error> {
    Connection::open(computer, Firmware::Own)?.ask()
}

pub(crate) fn is_connected<C: Computer>(computer: &C) -> Result<bool, Error> {
    computer
        .midi_devices()
        .map(|devices| devices.iter().any(|device| device.name() == OWN_NAME))
        .map_err(Error::computer("list the MIDI devices"))
}

pub(crate) fn downloads<C: Computer>(computer: &C) -> Result<usize, Error> {
    computer
        .download_devices()
        .map(|devices| devices.len())
        .map_err(Error::computer("list the USB devices"))
}
