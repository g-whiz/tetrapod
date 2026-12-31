use core::{
    fmt::{self, Display, Formatter},
    time::Duration,
};
use std::io::Write;

use vave_recovery::{DOWNLOAD_MESSAGE, SecondCoreAnswer, Step, StepOutcome, TestCommand};

use crate::{
    Computer, Error,
    command::print,
    connection::{Connection, Firmware},
    message::{KeepAlive, Status, test_command_name, yes_or_no},
    prove::{PERSON_LIMIT, SWITCH_ON_LIMIT, ask, cleared, downloads, is_connected},
    records::{write_second_core, write_step},
};

const POLL: Duration = Duration::from_secs(1);
/// Without an answer for this time, the unit counts as stopped.
const SILENCE_LIMIT: Duration = Duration::from_secs(60);
/// How often a unit is asked before the command.
const TRIES: usize = 3;
/// Every step but the last ends in this time. It has at most two resets of about 10 s.
const STEP_LIMIT: Duration = Duration::from_secs(90);
/// The rounds of the measurement take a few minutes.
const MEASUREMENT_LIMIT: Duration = Duration::from_mins(20);
/// A main loop that hangs leads to a reset after about 10.7 s, so a shorter look would miss it.
const WATCH_TIME: Duration = Duration::from_secs(14);
const ARRIVAL_LIMIT: Duration = Duration::from_secs(20);
/// The reports of the measurement. Each status answer holds the next one.
const REPORTS: usize = 90;
/// The time after which no further report is asked for. A last request can take as long as
/// [`SILENCE_LIMIT`] more, so all of them together end within 3 minutes.
const REPORTS_LIMIT: Duration = Duration::from_mins(2);
/// The time from one keep-alive message to the next while the reports come.
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(10);
/// The time after the measurement in which the unit times its last four cases alone.
const LAST_CASES_TIME: Duration = Duration::from_secs(5);
const OFF_TIME: Duration = Duration::from_secs(10);
/// The uptime has whole seconds, and an answer takes time.
const TOLERANCE: Duration = Duration::from_secs(3);

/// A step of the test of the second processor as the command line names it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Task {
    /// A step that the unit carries out. The one with endless work also ends in download mode.
    Step(Step),
    /// The start after a person has switched the unit off.
    PowerOn,
}

impl Task {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        if name == "9" {
            return Some(Self::PowerOn);
        }
        Step::ALL
            .into_iter()
            .find(|step| step.number().to_string() == name)
            .map(Self::Step)
    }
}

/// Carries out the task, and returns only if the unit did what the test needs to go on.
///
/// From the first command to the unit on, an answer that stays away, download mode without a
/// request, and a failure of the computer end in [`Error::Undecided`].
pub(crate) fn carry_out<C: Computer>(
    task: Task,
    computer: &C,
    output: &mut dyn Write,
) -> Result<(), Error> {
    if downloads(computer)? > 0 {
        return Err(Error::InDownloadMode);
    }
    drop(Connection::open_test_build(computer)?);
    let mut run = Run {
        computer,
        output,
        start: computer.elapsed(),
    };
    match task {
        Task::Step(step) => {
            cleared(computer)?;
            check_hold(ask_before(computer)?)?;
            run.step(step)
        }
        Task::PowerOn => run.power_on(),
    }
}

/// Asks for the state before the command. A lost or damaged answer gets another try, and only a
/// unit that answers everything else is a build without the steps.
fn ask_before<C: Computer>(computer: &C) -> Result<SecondCoreAnswer, Error> {
    let mut is_damaged = false;
    for _ in 0..TRIES {
        match Connection::open(computer, Firmware::Own)?.ask_second_core() {
            Err(Error::NoAnswer) => {}
            Err(Error::DamagedAnswer) => is_damaged = true,
            found => return found,
        }
    }
    if is_damaged {
        return Err(Error::DamagedAnswer);
    }
    let knows_steps = Connection::open(computer, Firmware::Own)?.knows_second_core()?;
    ask::<_, Status>(computer)?;
    Err(if knows_steps {
        Error::NoAnswer
    } else {
        Error::NoSteps
    })
}

fn wrong(reason: impl Into<String>) -> Error {
    Error::StepFailed(reason.into())
}

/// Checks that the last way into download mode has held CPU1.
fn check_hold(answer: SecondCoreAnswer) -> Result<(), Error> {
    if answer.has_failed_hold {
        Err(wrong("the boot record names a hold of CPU1 that failed"))
    } else {
        Ok(())
    }
}

/// Returns the error of a command after which nobody knows what the unit does.
fn undecided(error: Error) -> Error {
    match error {
        Error::StepFailed(_) | Error::Undecided(_) | Error::TimesIncomplete => error,
        other => Error::Undecided(format!("the command was sent, and then: {other}")),
    }
}

/// The answers of one look at the unit.
struct Look {
    uptime: Duration,
    answer: SecondCoreAnswer,
}

struct Run<'a, C: Computer> {
    computer: &'a C,
    output: &'a mut dyn Write,
    /// When the unit got the command.
    start: Duration,
}

impl<C: Computer> Run<'_, C> {
    fn step(&mut self, step: Step) -> Result<(), Error> {
        let command = TestCommand::SecondCore(step);
        let mut connection = Connection::open(self.computer, Firmware::Own)?;
        self.start = self.computer.elapsed();
        connection.send(command.message()).map_err(undecided)?;
        drop(connection);
        self.report(format_args!("sent = {}\n", test_command_name(command)))
            .and_then(|()| self.finish(step))
            .map_err(undecided)
    }

    /// Waits for the end of the step whose command the unit has got.
    fn finish(&mut self, step: Step) -> Result<(), Error> {
        let Look { uptime, answer } = self.wait_for_end(step)?;
        self.report(Shown(answer))?;
        check_hold(answer)?;
        let outcome = answer.report.map(|report| report.outcome);
        match (step, outcome) {
            (Step::EndlessWork, Some(StepOutcome::Runs)) => self.leave_beside_work(answer),
            (Step::BothCores, Some(StepOutcome::Passed)) => self.print_reports(uptime),
            (_, Some(StepOutcome::Passed)) => Ok(()),
            (Step::BothCores, Some(outcome @ (StepOutcome::WrongResult | StepOutcome::Late))) => {
                match self.print_reports(uptime) {
                    Ok(()) | Err(Error::TimesIncomplete) => Err(wrong(outcome_text(outcome))),
                    Err(error) => Err(error),
                }
            }
            (_, Some(outcome)) => Err(wrong(outcome_text(outcome))),
            (_, None) => Err(wrong("the unit has no result")),
        }
    }

    /// Waits for a start after the command whose answer names the end of `step`. Endless
    /// work has come to its end when it runs.
    fn wait_for_end(&mut self, step: Step) -> Result<Look, Error> {
        let limit = if step == Step::BothCores {
            MEASUREMENT_LIMIT
        } else {
            STEP_LIMIT
        };
        while self.since_start() < limit {
            self.computer.sleep(POLL);
            let look = self.exchange()?;
            if look.uptime > self.since_start() {
                continue;
            }
            let Some(report) = look.answer.report.filter(|report| report.step == step) else {
                return Err(wrong(
                    "the unit started again and did not carry the step out",
                ));
            };
            let goes_on = match report.outcome {
                StepOutcome::Begun | StepOutcome::AwaitsReset => true,
                StepOutcome::Runs => step != Step::EndlessWork,
                _ => false,
            };
            if !goes_on {
                return Ok(look);
            }
        }
        Err(wrong("the step did not end in time"))
    }

    /// Asks for the uptime and the result until both come, and keeps the unit out of download
    /// mode meanwhile.
    ///
    /// A device can refuse to open while the computer still sets it up, so a failure of the
    /// computer counts only once it lasts.
    fn exchange(&self) -> Result<Look, Error> {
        self.ask_until_answered(Self::try_exchange)
    }

    /// Calls `ask` until it gives an answer.
    fn ask_until_answered<T>(&self, ask: impl Fn(&Self) -> Result<T, Error>) -> Result<T, Error> {
        let last = self.computer.elapsed();
        loop {
            let found = match downloads(self.computer) {
                Ok(0) => ask(self),
                Ok(_) => {
                    return Err(Error::Undecided(
                        "it is in download mode without a request".into(),
                    ));
                }
                Err(error) => Err(error),
            };
            let failure = match found {
                Ok(answer) => return Ok(answer),
                Err(
                    failure @ (Error::NoAnswer
                    | Error::DamagedAnswer
                    | Error::NoUnit
                    | Error::Disappeared(_)
                    | Error::Computer { .. }
                    | Error::Busy),
                ) => failure,
                Err(error) => return Err(error),
            };
            if self.computer.elapsed().saturating_sub(last) >= SILENCE_LIMIT {
                return Err(Error::Undecided(format!(
                    "it has not answered for 60 s, at last because {failure}"
                )));
            }
            self.computer.sleep(POLL);
        }
    }

    fn try_exchange(&self) -> Result<Look, Error> {
        ask::<_, KeepAlive>(self.computer)?;
        let status: Status = ask(self.computer)?;
        let answer = Connection::open(self.computer, Firmware::Own)?.ask_second_core()?;
        Ok(Look {
            uptime: Duration::from_secs(status.uptime_s().into()),
            answer,
        })
    }

    /// Watches the unit beside the endless work, and then asks for download mode while the
    /// work still runs.
    fn leave_beside_work(&mut self, first: SecondCoreAnswer) -> Result<(), Error> {
        let begun = self.computer.elapsed();
        let mut last = (begun, None, counter(first));
        loop {
            self.computer.sleep(POLL);
            let Look { uptime, answer, .. } = self.exchange()?;
            check_hold(answer)?;
            let now = self.computer.elapsed();
            let (then, earlier, count) = last;
            let expected = earlier.map(|earlier: Duration| earlier + now.saturating_sub(then));
            if expected.is_some_and(|expected| uptime + TOLERANCE < expected) {
                return Err(wrong("the unit started again beside the endless work"));
            }
            let runs = answer
                .report
                .is_some_and(|report| report.outcome == StepOutcome::Runs);
            if !runs || counter(answer) == count {
                self.report(Shown(answer))?;
                return Err(wrong("the endless work stopped"));
            }
            last = (now, Some(uptime), counter(answer));
            if now.saturating_sub(begun) >= WATCH_TIME {
                break;
            }
        }
        self.report("beside_work = the unit answered, and the work went on\n")?;
        self.start = self.computer.elapsed();
        Connection::open(self.computer, Firmware::Own)?.send(DOWNLOAD_MESSAGE)?;
        self.report("sent = download-mode\n")?;
        while self.since_start() < ARRIVAL_LIMIT {
            if downloads(self.computer)? > 0 {
                return self.report("state = download-mode\n");
            }
            self.computer.sleep(POLL / 10);
        }
        Err(Error::Undecided("it did not reach download mode".into()))
    }

    /// Prints the answers that hold the times, until each report has come. Each request takes
    /// one report, so a lost answer comes again only after all others. The number in each answer
    /// shows which report it holds, and a line before it says when this is not the expected one.
    ///
    /// A start of the unit clears the times, and `uptime` is the one of an answer before the
    /// first report, so a lower one ends the step.
    fn print_reports(&mut self, mut uptime: Duration) -> Result<(), Error> {
        self.computer.sleep(LAST_CASES_TIME);
        let mut reports = Reports::NONE;
        let mut alive: Option<Duration> = None;
        let begun = self.computer.elapsed();
        while self.computer.elapsed().saturating_sub(begun) < REPORTS_LIMIT {
            let now = self.computer.elapsed();
            if alive.is_none_or(|last| now.saturating_sub(last) >= KEEP_ALIVE_INTERVAL) {
                self.ask_until_answered(|run| ask::<_, KeepAlive>(run.computer))?;
                alive = Some(now);
                continue;
            }
            let status: Status = self.ask_until_answered(|run| ask(run.computer))?;
            let last = uptime;
            uptime = Duration::from_secs(status.uptime_s().into());
            if uptime < last {
                self.report(status)?;
                return Err(wrong(
                    "the unit started again while its times were read, so they are lost",
                ));
            }
            if let Some(number) = status.report_number() {
                match reports.take(number.into()) {
                    Order::Next => Ok(()),
                    Order::After { lost } => {
                        self.report(format_args!("reports_skipped = {lost}\n"))
                    }
                    Order::Repeated => self.report(format_args!("report_repeated = {number}\n")),
                    Order::Late => self.report(format_args!("report_late = {number}\n")),
                    Order::Unknown => self.report(format_args!("report_unknown = {number}\n")),
                }?;
            }
            self.report(status)?;
            if reports.are_complete() {
                return Ok(());
            }
        }
        Err(Error::TimesIncomplete)
    }

    fn power_on(&mut self) -> Result<(), Error> {
        self.report(format_args!(
            "action = switch the unit off within {} s, leave it off for at least {} s, and switch it on without a button\n",
            PERSON_LIMIT.as_secs(),
            OFF_TIME.as_secs()
        ))?;
        self.start = self.computer.elapsed();
        while is_connected(self.computer)? {
            if self.since_start() >= PERSON_LIMIT {
                return Err(Error::NotTriggered);
            }
            self.computer.sleep(POLL / 10);
        }
        let left = self.since_start();
        while !is_connected(self.computer)? {
            if downloads(self.computer)? > 0 {
                return Err(Error::Undecided(
                    "it is in download mode without a request".into(),
                ));
            }
            if self.since_start() >= left + SWITCH_ON_LIMIT {
                return Err(Error::Undecided("it did not come back on USB".into()));
            }
            self.computer.sleep(POLL / 10);
        }
        let off = self.since_start().saturating_sub(left);
        self.report(format_args!("off_for_ms = {}\n", off.as_millis()))?;
        if off < OFF_TIME {
            return Err(wrong(
                "the unit was off for less than 10 s, so repeat this step",
            ));
        }
        let Look { answer, .. } = self.exchange()?;
        let state: KeepAlive = ask(self.computer)?;
        self.report(format_args!("{state}{}", Shown(answer)))?;
        check_hold(answer)?;
        if !state.is_power_on() {
            Err(wrong("the reset cause does not name power-on"))
        } else if answer.has_mailbox || answer.report.is_some() {
            Err(wrong("the RAM still holds what the test has left"))
        } else if state.boot_count != 1 {
            Err(wrong("the count of starts is not 1"))
        } else {
            Ok(())
        }
    }

    fn since_start(&self) -> Duration {
        self.computer.elapsed().saturating_sub(self.start)
    }

    fn report(&mut self, text: impl Display) -> Result<(), Error> {
        print(self.output, text)
    }
}

/// The reports that have come, by the numbers in their answers.
struct Reports {
    missing: [bool; REPORTS],
    /// The number that the next answer should have, which follows the last one.
    next: Option<usize>,
}

/// How the number of an answer follows the one before.
enum Order {
    Next,
    /// It leaves this many numbers out.
    After {
        lost: usize,
    },
    /// It is the same.
    Repeated,
    /// It is an earlier one.
    Late,
    /// No report has it.
    Unknown,
}

impl Reports {
    const NONE: Self = Self {
        missing: [true; REPORTS],
        next: None,
    };

    /// Notes the report with this number. The numbers go round, so a number less than half a round
    /// ahead counts as a later one, and any other as an earlier one.
    fn take(&mut self, number: usize) -> Order {
        let Some(place) = self.missing.get_mut(number) else {
            return Order::Unknown;
        };
        *place = false;
        let ahead = (number + REPORTS - self.next.unwrap_or(number)) % REPORTS;
        if ahead == REPORTS - 1 {
            return Order::Repeated;
        }
        if ahead >= REPORTS / 2 {
            return Order::Late;
        }
        self.next = Some((number + 1) % REPORTS);
        if ahead == 0 {
            Order::Next
        } else {
            Order::After { lost: ahead }
        }
    }

    fn are_complete(&self) -> bool {
        !self.missing.contains(&true)
    }
}

/// An answer in the form of the output.
struct Shown(SecondCoreAnswer);

impl Display for Shown {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let Self(answer) = self;
        match answer.start {
            Some(start) => write_second_core(start, formatter),
            None => writeln!(formatter, "second_core_record = unknown"),
        }?;
        match answer.report {
            Some(report) => write_step(report, formatter),
            None => writeln!(formatter, "step_record = unknown"),
        }?;
        writeln!(
            formatter,
            "mailbox_marker = {}",
            yes_or_no(answer.has_mailbox)
        )?;
        writeln!(
            formatter,
            "boot_hold_failed = {}",
            yes_or_no(answer.has_failed_hold)
        )
    }
}

/// Returns the counter that the endless work raises.
fn counter(answer: SecondCoreAnswer) -> Option<u32> {
    let [counter, ..] = answer.report?.values;
    Some(counter)
}

pub(crate) const fn outcome_text(outcome: StepOutcome) -> &'static str {
    match outcome {
        StepOutcome::Begun => "the step has begun and did not go on",
        StepOutcome::AwaitsReset => "the unit waits for the reset by the watchdog",
        StepOutcome::Runs => "the work on CPU1 runs",
        StepOutcome::Passed => "passed",
        StepOutcome::NoWindow => "CPU1 may not run code from the place of its program",
        StepOutcome::WrongSetting => "the flash controller or the supplies are not set as expected",
        StepOutcome::NoAnswer => "CPU1 did not answer within 20 ms",
        StepOutcome::FaultAtStart => "a new fault was there after the start of CPU1",
        StepOutcome::StoppedByItself => "CPU1 stopped by itself",
        StepOutcome::HoldLost => "the hold of CPU1 did not read back",
        StepOutcome::MovedAfterHold => "CPU1 ran on after its hold",
        StepOutcome::RamLost => "the RAM did not keep its contents over the reset",
        StepOutcome::TimerKept => "undecided, because the reset neither cleared nor stopped TIMER4",
        StepOutcome::RanOn => "the reset left CPU1 running",
        StepOutcome::HeldLater => {
            "CPU1 ran on past the reset and something held it later, or it was held before the reset"
        }
        StepOutcome::StoppedBefore => "undecided, because CPU1 stopped before the reset",
        StepOutcome::Unexplained => "undecided, because no explanation fits what the start found",
        StepOutcome::StackDamaged => "CPU1 wrote below its stack",
        StepOutcome::Late => "CPU1 did not finish its work in time",
        StepOutcome::NoFault => "CPU1 stored no fault",
        StepOutcome::NoMessage => "the message for download mode did not come in time",
        StepOutcome::WrongResult => "both cores together did not compute the same as one alone",
    }
}
