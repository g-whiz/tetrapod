use crate::{ClipIndex, Key, Mode, TRACKS, TrackIndex};

/// What a scene does to a track.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the choice, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Launch {
    /// Leaves the track as it is.
    Keep,
    /// Stops the clip of the track.
    Stop,
    /// Starts a clip.
    Start(ClipIndex),
}

/// A choice for every track, and a key and mode where the scene changes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    pub(crate) launches: [Launch; TRACKS],
    pub(crate) mode: Option<(Key, Mode)>,
}

impl Scene {
    pub(crate) const EMPTY: Self = Self {
        launches: [Launch::Keep; TRACKS],
        mode: None,
    };

    /// Returns what the scene does to a track.
    #[must_use]
    pub fn launch(&self, track: TrackIndex) -> Launch {
        self.launches
            .get(track.position())
            .copied()
            .unwrap_or(Launch::Keep)
    }

    /// Returns the key and the mode that the scene sets.
    #[must_use]
    pub const fn mode(&self) -> Option<(Key, Mode)> {
        self.mode
    }
}
