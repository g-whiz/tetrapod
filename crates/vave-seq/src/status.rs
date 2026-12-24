use vave_mod::Norm;

use crate::{ClipIndex, ClipStep, Launch, TRACKS, TrackIndex};

const _: () = assert!(size_of::<Status>() == 84);

/// What a [`Sequencer`](crate::Sequencer) plays and what waits, at the start of
/// a block.
///
/// The value borrows nothing, so a program can take it between two blocks and
/// draw a screen from it while later blocks play.
/// [`Sequencer::status`](crate::Sequencer::status) returns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub(crate) tracks: [TrackStatus; TRACKS],
    pub(crate) is_running: bool,
}

impl Status {
    /// Returns whether the song plays.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.is_running
    }

    /// Returns what a track plays and what waits there.
    #[must_use]
    pub fn track(&self, track: TrackIndex) -> TrackStatus {
        let status = self.tracks.get(track.position());
        status.copied().unwrap_or(TrackStatus::EMPTY)
    }
}

/// What a track plays, and the launch that waits there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackStatus {
    pub(crate) clip: Option<ClipIndex>,
    pub(crate) position: Option<ClipPosition>,
    pub(crate) waiting: Launch,
    pub(crate) pulses_until_launch: Option<u32>,
}

impl TrackStatus {
    pub(crate) const EMPTY: Self = Self {
        clip: None,
        position: None,
        waiting: Launch::Keep,
        pulses_until_launch: None,
    };

    /// Returns the clip that the track plays, or that the next start would play if
    /// no launch waits.
    #[must_use]
    pub const fn clip(&self) -> Option<ClipIndex> {
        self.clip
    }

    /// Returns the place in the clip, or `None` when the track plays none, when the
    /// song is stopped, and while a start waits for its block.
    #[must_use]
    pub const fn position(&self) -> Option<ClipPosition> {
        self.position
    }

    /// Returns what the waiting launch will do, or [`Launch::Keep`] when none
    /// waits.
    #[must_use]
    pub const fn waiting(&self) -> Launch {
        self.waiting
    }

    /// Returns the pulses until the waiting launch, of which a quarter note has
    /// [`PULSES_PER_QUARTER`](crate::PULSES_PER_QUARTER).
    ///
    /// The result is `None` when no launch waits or the song is stopped, because a
    /// launch then waits for the next start.
    #[must_use]
    pub const fn pulses_until_launch(&self) -> Option<u32> {
        self.pulses_until_launch
    }
}

/// A place in a clip that plays.
///
/// It leaves out the swing, so a step begins exactly when its notes play, also
/// when they are late. A change of the swing, of the step length, or of the number
/// of steps gives the clip another grid at once. Until the next step plays, the
/// place can then go back or name a step that did not play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipPosition {
    pub(crate) step: ClipStep,
    pub(crate) progress: Norm,
}

impl ClipPosition {
    /// Returns the step that plays.
    ///
    /// After an edit that makes the clip shorter, the step can lie after its end
    /// until the next block.
    #[must_use]
    pub const fn step(self) -> ClipStep {
        self.step
    }

    /// Returns the part of the clip that has passed, from 0 to just below 1.
    #[must_use]
    pub const fn progress(self) -> Norm {
        self.progress
    }
}
