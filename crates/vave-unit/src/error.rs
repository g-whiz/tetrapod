use core::{
    error,
    fmt::{self, Display, Formatter},
};
use std::io;

/// Why a command did not do its work.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// The arguments name no command.
    Usage,
    /// The computer failed at something, such as listing devices or writing.
    Computer {
        /// What it was asked to do.
        task: &'static str,
        /// Why it failed.
        source: io::Error,
    },
    /// The file holds more or fewer bytes than the dump of the records.
    WrongDumpLength,
    /// No connected MIDI device is an FM-1.
    NoUnit,
    /// This many MIDI devices can be the unit.
    SeveralUnits(usize),
    /// The unit is in download mode, where it runs no firmware.
    InDownloadMode,
    /// The unit did not answer in time.
    NoAnswer,
    /// An answer came, but its content is not possible.
    DamagedAnswer,
    /// The unit left USB while the command used it.
    Disappeared(io::Error),
    /// The unit started again between two keep-alive messages.
    Restarted,
    /// The unit has this name, and not the one of the vave-breaker firmware.
    OtherFirmware(String),
    /// The unit runs a build of vave-breaker that does not say that it obeys test commands.
    NoTestBuild,
    /// Another program uses the MIDI device.
    Busy,
    /// The unit did not do what a recovery function must do.
    NotProven(String),
    /// Nobody triggered the recovery function that needs a person.
    NotTriggered,
    /// The unit started its firmware normally, although the key REC was to be held.
    NormalStart,
    /// A step of the test of the second processor ended in another way than the test needs.
    StepFailed(String),
    /// The unit stopped answering during a step, it is in download mode without a request, or
    /// the computer failed, so nobody knows how the step ended.
    Undecided(String),
    /// The unit runs a test build from before the steps of the second processor.
    NoSteps,
    /// The unit runs a test build that does not write a sector of the flash.
    NoSector,
    /// The count of starts is not 0, so the unit ignores the command.
    CountsStarts,
    /// The step passed, but not every report of its times has arrived.
    TimesIncomplete,
    /// The boot record holds this reason already, and starts without the key REC could
    /// store it again.
    AmbiguousReason(u8),
}

impl Error {
    pub(crate) fn computer(task: &'static str) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Computer { task, source }
    }

    /// Returns the exit status that stands for the error.
    #[must_use]
    pub const fn exit_code(&self) -> u8 {
        match self {
            Self::Computer { .. } | Self::WrongDumpLength => 1,
            Self::Usage => 2,
            Self::NoUnit => 3,
            Self::SeveralUnits(_) => 4,
            Self::NoAnswer => 5,
            Self::DamagedAnswer => 6,
            Self::Disappeared(_) | Self::Restarted => 7,
            Self::OtherFirmware(_) | Self::NoTestBuild | Self::NoSteps | Self::NoSector => 8,
            Self::Busy => 9,
            Self::InDownloadMode => 10,
            Self::NotProven(_) => 11,
            Self::NotTriggered => 12,
            Self::NormalStart => 13,
            Self::AmbiguousReason(_) => 14,
            Self::StepFailed(_) => 15,
            Self::Undecided(_) => 16,
            Self::TimesIncomplete => 17,
            Self::CountsStarts => 18,
        }
    }
}

impl Display for Error {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => formatter.write_str("the arguments name no command"),
            Self::Computer { task, .. } => write!(formatter, "cannot {task}"),
            Self::WrongDumpLength => formatter.write_str("the dump does not have 412 bytes"),
            Self::NoUnit => formatter.write_str("found no unit, expected 1"),
            Self::SeveralUnits(count) => write!(formatter, "found {count} units, expected 1"),
            Self::InDownloadMode => formatter.write_str("the unit is in download mode"),
            Self::NoAnswer => formatter.write_str("the unit did not answer"),
            Self::DamagedAnswer => formatter.write_str("the answer of the unit is damaged"),
            Self::Disappeared(_) => formatter.write_str("the unit disappeared"),
            Self::Restarted => formatter.write_str("the unit started again"),
            Self::OtherFirmware(name) => {
                write!(formatter, "the unit runs other firmware, named {name:?}")
            }
            Self::NoTestBuild => formatter.write_str("the unit runs no test build"),
            Self::NoSteps => formatter.write_str(
                "this test build has no steps for the second processor, so flash a newer one",
            ),
            Self::NoSector => formatter.write_str("this test build writes no sector of the flash"),
            Self::CountsStarts => formatter.write_str(
                "the count of starts is not 0 yet, which takes 30 s and a keep-alive message",
            ),
            Self::TimesIncomplete => formatter
                .write_str("the step passed, but its times are incomplete, so carry it out again"),
            Self::Busy => formatter.write_str("another program uses the unit"),
            Self::NotProven(reason) => write!(formatter, "the unit gave no proof, {reason}"),
            Self::NotTriggered => formatter.write_str("nobody switched the unit off in time"),
            Self::NormalStart => formatter.write_str("the unit started normally, without REC"),
            Self::StepFailed(reason) => write!(formatter, "the step did not pass: {reason}"),
            Self::Undecided(reason) => write!(
                formatter,
                "stopped and undecided, {reason}. Send nothing more to the unit. Switch it off for at least 10 s, hold REC, switch it on, and keep REC held for about 3 s"
            ),
            Self::AmbiguousReason(reason) => {
                write!(formatter, "the boot record already holds reason {reason}")
            }
        }?;
        match self {
            Self::Computer { source, .. } | Self::Disappeared(source) => {
                write!(formatter, ": {source}")
            }
            Self::Usage
            | Self::WrongDumpLength
            | Self::NoUnit
            | Self::SeveralUnits(_)
            | Self::InDownloadMode
            | Self::NoAnswer
            | Self::DamagedAnswer
            | Self::Restarted
            | Self::OtherFirmware(_)
            | Self::NoTestBuild
            | Self::NoSteps
            | Self::NoSector
            | Self::CountsStarts
            | Self::TimesIncomplete
            | Self::Busy
            | Self::NotProven(_)
            | Self::NotTriggered
            | Self::NormalStart
            | Self::StepFailed(_)
            | Self::Undecided(_)
            | Self::AmbiguousReason(_) => Ok(()),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Computer { source, .. } | Self::Disappeared(source) => Some(source),
            Self::Usage
            | Self::WrongDumpLength
            | Self::NoUnit
            | Self::SeveralUnits(_)
            | Self::InDownloadMode
            | Self::NoAnswer
            | Self::DamagedAnswer
            | Self::Restarted
            | Self::OtherFirmware(_)
            | Self::NoTestBuild
            | Self::NoSteps
            | Self::NoSector
            | Self::CountsStarts
            | Self::TimesIncomplete
            | Self::Busy
            | Self::NotProven(_)
            | Self::NotTriggered
            | Self::NormalStart
            | Self::StepFailed(_)
            | Self::Undecided(_)
            | Self::AmbiguousReason(_) => None,
        }
    }
}
