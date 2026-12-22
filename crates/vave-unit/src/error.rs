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
    /// The unit did not answer in time.
    NoAnswer,
    /// An answer came, but its content is not possible.
    DamagedAnswer,
    /// The unit left USB while the command used it.
    Disappeared(io::Error),
    /// The unit has this name, and not the one of the vave-breaker firmware.
    OtherFirmware(String),
    /// Another program uses the MIDI device.
    Busy,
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
            Self::Disappeared(_) => 7,
            Self::OtherFirmware(_) => 8,
            Self::Busy => 9,
        }
    }
}

impl Display for Error {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => formatter.write_str("the arguments name no command"),
            Self::Computer { task, .. } => write!(formatter, "cannot {task}"),
            Self::WrongDumpLength => formatter.write_str("the dump does not have 268 bytes"),
            Self::NoUnit => formatter.write_str("found no unit, expected 1"),
            Self::SeveralUnits(count) => write!(formatter, "found {count} units, expected 1"),
            Self::NoAnswer => formatter.write_str("the unit did not answer"),
            Self::DamagedAnswer => formatter.write_str("the answer of the unit is damaged"),
            Self::Disappeared(_) => formatter.write_str("the unit disappeared"),
            Self::OtherFirmware(name) => {
                write!(formatter, "the unit runs other firmware, named {name:?}")
            }
            Self::Busy => formatter.write_str("another program uses the unit"),
        }?;
        match self {
            Self::Computer { source, .. } | Self::Disappeared(source) => {
                write!(formatter, ": {source}")
            }
            Self::Usage
            | Self::WrongDumpLength
            | Self::NoUnit
            | Self::SeveralUnits(_)
            | Self::NoAnswer
            | Self::DamagedAnswer
            | Self::OtherFirmware(_)
            | Self::Busy => Ok(()),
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
            | Self::NoAnswer
            | Self::DamagedAnswer
            | Self::OtherFirmware(_)
            | Self::Busy => None,
        }
    }
}
