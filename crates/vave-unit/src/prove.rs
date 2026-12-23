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
const PERSON_LIMIT: Duration = Duration::from_secs(240);
/// The time that a person has to switch the unit on again.
const SWITCH_ON_LIMIT: Duration = Duration::from_secs(60);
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
/// After the trigger every error is [`Error::NotProven`], because the unit may
/// have failed then. Before it, only a count of starts that does not return to 0
/// is [`Error::NotProven`], because the core has to clear it after an answer. Any
/// other error says that the function was not triggered.
/// A normal start after a person switched the unit is such an error, because REC
/// was not held then.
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
    let mut connection = Connection::open(computer, Firmware::Own)?;
    let status: Status = connection.ask()?;
    let before = match proof {
        Proof::Watchdog | Proof::FailedStarts | Proof::Rec => cleared(computer, &mut connection)?,
        Proof::UsbRecovery | Proof::KeepAlive => connection.ask()?,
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
        Proof::Watchdog => trial.watchdog(connection, status, before),
        Proof::FailedStarts => trial.failed_starts(connection),
        Proof::UsbRecovery => trial.usb_recovery(connection),
        Proof::KeepAlive => trial.keep_alive(connection),
        Proof::Rec => trial.rec(connection),
    };
    result.map_err(|error| match error {
        Error::NotProven(_) | Error::NormalStart => error,
        _ if trial.triggered => Error::NotProven(format!("the check ended early: {error}")),
        _ => error,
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

impl<C: Computer> Trial<'_, C> {
    /// The core answers while the main loop stands still, so an answer counts only
    /// after the unit has started again. The unit can be back before the next look
    /// at USB, and then its uptime shows the new start. A start that finds no valid
    /// record after a watchdog reset enters download mode.
    fn watchdog(
        &mut self,
        mut connection: Connection<'_, C>,
        status: Status,
        before: KeepAlive,
    ) -> Result<(), Error> {
        self.send(&mut connection, TestCommand::StopMainLoop)?;
        drop(connection);
        let mut restarted = false;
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
                restarted = self
                    .ask::<Status>()
                    .is_ok_and(|now| now.uptime_s() < status.uptime_s());
            }
            if connected
                && restarted
                && let Ok(after) = self.ask::<KeepAlive>()
            {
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
        Err(not_proven(if restarted {
            "it did not answer after it left"
        } else {
            "the watchdog did not restart it"
        }))
    }

    /// The firmware ignores the command unless the count is 0.
    fn failed_starts(&mut self, mut connection: Connection<'_, C>) -> Result<(), Error> {
        self.send(&mut connection, TestCommand::FailStartsStopped)?;
        drop(connection);
        self.wait_for_download_mode(FAILED_STARTS_LIMIT)
    }

    fn usb_recovery(&mut self, mut connection: Connection<'_, C>) -> Result<(), Error> {
        self.send(&mut connection, TestCommand::HoldMainLoop)?;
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

    /// The request before this was the last keep-alive message.
    fn keep_alive(&mut self, connection: Connection<'_, C>) -> Result<(), Error> {
        self.triggered = true;
        drop(connection);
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

    fn rec(&mut self, connection: Connection<'_, C>) -> Result<(), Error> {
        drop(connection);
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

    fn send(
        &mut self,
        connection: &mut Connection<'_, C>,
        command: TestCommand,
    ) -> Result<(), Error> {
        connection.send(command.message())?;
        self.triggered = true;
        let name = crate::message::test_command_name(command);
        self.report(format_args!("sent = {name}\n"))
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

    fn ask<A: Answer>(&self) -> Result<A, Error> {
        Connection::open(self.computer, Firmware::Own)?.ask()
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
const fn shows_a_new_reason(reason: u8) -> bool {
    const NONE: u32 = 0;
    const MESSAGE: u32 = Reason::Message.number();
    const KEEP_ALIVE: u32 = Reason::KeepAlive.number();
    matches!(reason as u32, NONE | MESSAGE | KEEP_ALIVE)
}

/// Asks until the count of starts is 0. A test build clears it only after an
/// answer and some time, so another count could change right after the answer.
fn cleared<C: Computer>(
    computer: &C,
    connection: &mut Connection<'_, C>,
) -> Result<KeepAlive, Error> {
    let start = computer.elapsed();
    loop {
        let state: KeepAlive = connection.ask()?;
        if state.boot_count == 0 {
            return Ok(state);
        }
        if computer.elapsed().saturating_sub(start) >= CLEAR_LIMIT {
            return Err(not_proven("its count of starts did not return to 0"));
        }
        computer.sleep(CLEAR_POLL);
    }
}

fn is_connected<C: Computer>(computer: &C) -> Result<bool, Error> {
    computer
        .midi_devices()
        .map(|devices| devices.iter().any(|device| device.name() == OWN_NAME))
        .map_err(Error::computer("list the MIDI devices"))
}

fn downloads<C: Computer>(computer: &C) -> Result<usize, Error> {
    computer
        .download_devices()
        .map(|devices| devices.len())
        .map_err(Error::computer("list the USB devices"))
}
