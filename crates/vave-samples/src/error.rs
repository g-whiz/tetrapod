use core::{
    error,
    fmt::{self, Display, Formatter},
};
use std::{io, path::PathBuf};

/// Why the program did not do its work.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// The arguments are wrong.
    Usage,
    /// The WAV file could not be read.
    Read(PathBuf, io::Error),
    /// The samples could not be written.
    Write(PathBuf, io::Error),
    /// The samples were written, and the facts about them could not be printed.
    Print(io::Error),
    /// The file for the samples exists already.
    Exists(PathBuf),
    /// The samples would replace the WAV file that they come from.
    SameFile(PathBuf),
    /// The file for the samples lies in a git repository that does not ignore it.
    Tracked(PathBuf),
    /// The file is not a WAV file that the program reads. The text says why.
    Wav(&'static str),
    /// The wanted part does not lie in the recording, or it is too short or too long.
    Part,
    /// The wanted part is silent.
    Silence,
    /// Whole blocks would move the rate too far, to this many hertz.
    Rate(f64),
}

impl Display for Error {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => formatter.write_str("wrong arguments"),
            Self::Read(path, _) => write!(formatter, "cannot read {}", path.display()),
            Self::Write(path, _) => write!(formatter, "cannot write {}", path.display()),
            Self::Print(_) => {
                formatter.write_str("the samples are written, but their facts cannot be printed")
            }
            Self::Exists(path) => write!(
                formatter,
                "{} exists already, and only --force replaces it",
                path.display()
            ),
            Self::SameFile(path) => {
                write!(formatter, "{} is the WAV file itself", path.display())
            }
            Self::Tracked(path) => write!(
                formatter,
                "{} lies in a git repository that does not ignore it",
                path.display()
            ),
            Self::Wav(reason) => write!(formatter, "the WAV file is not usable: {reason}"),
            Self::Part => formatter.write_str(
                "the part is outside the recording, shorter than 10 ms, or longer than 60 s",
            ),
            Self::Silence => formatter.write_str("the part is silent"),
            Self::Rate(rate) => write!(
                formatter,
                "whole blocks would move the rate to {rate:.0} Hz, so use --pad for a sound that does not loop"
            ),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::Read(_, source) | Self::Write(_, source) | Self::Print(source) => Some(source),
            _ => None,
        }
    }
}
