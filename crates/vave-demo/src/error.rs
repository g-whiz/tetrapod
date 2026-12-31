use vave_project::{DeleteError, SaveError};

/// The reason why a [`Keeper`](crate::Keeper) could not do what the interface asked for.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum KeepError {
    /// A part of the session does not fit in a project.
    DoesNotFit = 64,
    /// The project has something that no screen shows, so the next save would lose it.
    NotShown = 65,
    /// The project cannot be read.
    Unreadable = 66,
    /// The flash refused a write, for a reason that it tells itself.
    FlashRefused = 67,
    /// The flash reported a fault.
    Flash = 68,
    /// The flash does not hold what was written.
    Verify = 69,
    /// Every place that a save could use has failed.
    NoGoodPlace = 70,
    /// The only room holds a damaged version of another project.
    DamagedCopy = 71,
    /// The project could not be opened again, so it was not saved.
    Refused = 72,
    /// The project is larger than a place.
    TooLarge = 73,
    /// The project was saved too often. A deletion makes room.
    SequenceExhausted = 74,
    /// An old copy could be neither erased nor made invalid.
    NotErased = 75,
    /// A newer version of the store gives a reason that this crate does not know.
    Unknown = 76,
}

impl KeepError {
    /// Returns a number for a message to the host. The numbers of the flash driver are smaller.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }
}

impl core::fmt::Display for KeepError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::DoesNotFit => "session does not fit in a project",
            Self::NotShown => "project with parts that no screen shows",
            Self::Unreadable => "unreadable project",
            Self::FlashRefused => "flash operation refused",
            Self::Flash => "flash operation failed",
            Self::Verify => "flash holds other bytes than were written",
            Self::NoGoodPlace => "no usable flash place",
            Self::DamagedCopy => "damaged version of another project in the way",
            Self::Refused => "project could not be opened again",
            Self::TooLarge => "project too large",
            Self::SequenceExhausted => "no sequence number left",
            Self::NotErased => "old copy could not be erased",
            Self::Unknown => "unknown reason",
        })
    }
}

impl core::error::Error for KeepError {}

impl From<SaveError> for KeepError {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::Flash => Self::Flash,
            SaveError::Verify => Self::Verify,
            SaveError::NoGoodPlace => Self::NoGoodPlace,
            SaveError::DamagedCopy(_) => Self::DamagedCopy,
            SaveError::Refused(_) => Self::Refused,
            SaveError::TooLarge => Self::TooLarge,
            SaveError::SequenceExhausted => Self::SequenceExhausted,
            SaveError::FlashRefused => Self::FlashRefused,
            _ => Self::Unknown,
        }
    }
}

impl From<DeleteError> for KeepError {
    fn from(error: DeleteError) -> Self {
        match error {
            DeleteError::Flash => Self::Flash,
            DeleteError::Verify => Self::Verify,
            DeleteError::DamagedCopy(_) => Self::DamagedCopy,
            DeleteError::NotErased => Self::NotErased,
            DeleteError::FlashRefused => Self::FlashRefused,
            _ => Self::Unknown,
        }
    }
}
