use vave_mod::{ModuleDescriptor, ModuleKind, VOICES};
use vave_seq::TRACKS;

use crate::{BREAKS, KIT};

/// The largest number of tracks that play breaks.
pub const BREAK_TRACKS: usize = 1;

/// The largest number of tracks that play a drum kit.
pub const DRUM_TRACKS: usize = 2;

/// The largest number of drum hits of a track that sound at once, apart from the ends of
/// replaced ones.
pub const SOUNDING_HITS: usize = VOICES;

/// The largest number of voices of a synthesizer.
pub const SYNTHESIZER_VOICES: usize = VOICES;

/// The largest size of an instrument in memory, so that a track with all of its parts and
/// two instruments, of which one fades out, keeps to 32 KiB.
pub(crate) const INSTRUMENT_BYTES: usize = 2560;

/// The largest number of parameters whose values a [`TrackReport`](crate::TrackReport)
/// holds for the screen.
pub const SHOWN_PARAMETERS: usize = 8;

/// An instrument that too many tracks play.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstrumentLimit {
    /// More than [`BREAK_TRACKS`] tracks play breaks.
    Breaks,
    /// More than [`DRUM_TRACKS`] tracks play a drum kit.
    Drums,
}

impl core::fmt::Display for InstrumentLimit {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Breaks => "too many tracks with breaks",
            Self::Drums => "too many tracks with drums",
        })
    }
}

impl core::error::Error for InstrumentLimit {}

/// Checks how many tracks play an instrument that only some of them may play.
///
/// `kinds` holds the instrument of each track. A caller checks them before it changes an
/// instrument, because the tracks know nothing of each other.
///
/// # Examples
///
/// ```
/// use vave_engine::{BREAKS, InstrumentLimit, KIT, check_instruments};
///
/// let (breaks, kit) = (Some(BREAKS.kind()), Some(KIT.kind()));
/// assert_eq!(check_instruments([kit, breaks, kit, None]), Ok(()));
/// assert_eq!(
///     check_instruments([kit, kit, kit, None]),
///     Err(InstrumentLimit::Drums)
/// );
/// ```
///
/// # Errors
///
/// Returns the first limit that the instruments exceed.
pub fn check_instruments(kinds: [Option<ModuleKind>; TRACKS]) -> Result<(), InstrumentLimit> {
    let count = |module: &ModuleDescriptor| {
        let kinds = kinds.iter().flatten();
        kinds.filter(|kind| **kind == module.kind()).count()
    };
    if count(&BREAKS) > BREAK_TRACKS {
        return Err(InstrumentLimit::Breaks);
    }
    if count(&KIT) > DRUM_TRACKS {
        return Err(InstrumentLimit::Drums);
    }
    Ok(())
}
