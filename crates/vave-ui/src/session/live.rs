//! The values of the screen that the modulators move, on their way from the engine.

use vave_mod::Place;
use vave_seq::TrackIndex;

use super::Session;
use crate::{
    live::{Moved, Wanted},
    modulators::Destination,
};

impl Session {
    pub(crate) fn want_values(&mut self, wanted: &Wanted) {
        self.live.want(wanted);
    }

    /// Returns the parameters of a track whose moved values the screen shows, each with its place
    /// and its number there.
    ///
    /// A player asks the engine for them and passes the answers to
    /// [`set_shown_values`](Self::set_shown_values). There are at most
    /// [`SHOWN_PARAMETERS`](vave_engine::SHOWN_PARAMETERS). The function is safe to call in the
    /// audio path.
    pub fn shown_parameters(&self, track: TrackIndex) -> impl Iterator<Item = (Place, u8)> {
        self.live.parameters(track)
    }

    /// Reports the values that the last block has applied to the sound, in the order of
    /// [`shown_parameters`](Self::shown_parameters) and in the units of the engine. One that the
    /// engine does not have is `None`.
    ///
    /// The function is safe to call in the audio path.
    pub fn set_shown_values(
        &mut self,
        track: TrackIndex,
        values: impl IntoIterator<Item = Option<f32>>,
    ) {
        self.live.report(track, values);
    }

    /// Takes the reported values for the next picture.
    pub(crate) fn sample_values(&mut self) {
        self.live.sample();
    }

    pub(crate) fn moved(&self, track: TrackIndex, destination: Destination) -> Option<Moved> {
        self.live.moved(track, destination)
    }
}
