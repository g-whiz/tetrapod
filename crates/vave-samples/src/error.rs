use core::{
    error,
    fmt::{self, Display, Formatter},
};
use std::io;

/// Why no samples were written.
#[non_exhaustive]
#[derive(Debug)]
pub enum Error {
    /// The arguments are wrong.
    Usage,
    /// A file could not be read or written.
    File(io::Error),
    /// The file is not a WAV file that the program reads. The text says why.
    Wav(&'static str),
    /// The wanted part does not lie in the recording, or it is too short or too long.
    Part,
    /// The wanted part is silent.
    Silence,
}

impl Display for Error {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage => formatter.write_str("wrong arguments"),
            Self::File(_) => formatter.write_str("a file could not be read or written"),
            Self::Wav(reason) => write!(formatter, "the WAV file is not usable: {reason}"),
            Self::Part => formatter.write_str(
                "the part is outside the recording, shorter than 10 ms, or longer than 60 s",
            ),
            Self::Silence => formatter.write_str("the part is silent"),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::File(source) => Some(source),
            Self::Usage | Self::Wav(_) | Self::Part | Self::Silence => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(source: io::Error) -> Self {
        Self::File(source)
    }
}
