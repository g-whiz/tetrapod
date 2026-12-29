//! The values of the screen that the modulators move, on their way from the engine.

use vave_engine::{
    SAMPLER_LEVEL,
    chops::{CHOP, ChopSettings},
};
use vave_mod::{Norm, Place, Sum};
use vave_seq::TrackIndex;

use super::Session;
use crate::{
    TrackKind,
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

    /// Returns where the modulators have moved the value on a card. `stored` is the set value
    /// there.
    pub(crate) fn moved_on_card(
        &self,
        track: TrackIndex,
        (destination, stored): (Destination, Norm),
    ) -> Option<Moved> {
        Some(match self.moved(track, destination)? {
            Moved::At(place) => Moved::At(self.place_on_card(track, (destination, stored), place)),
            Moved::Blurred => Moved::Blurred,
        })
    }

    /// Returns the lowest and the highest gain that the modulators give to all chops at present.
    /// They differ only while the level moves too fast for the display.
    pub(crate) fn moved_level_of_chops(&self, track: TrackIndex) -> (f32, f32) {
        let destination = Destination::of_instrument(SAMPLER_LEVEL);
        let moved = self.moved(track, destination);
        let (Some(moved), Some((level, base))) = (moved, self.parameter(track, destination)) else {
            return (1.0, 1.0);
        };
        let gain = |place: f32| level.curve().apply(Sum::new(place.clamp(0.0, 1.0)));
        match moved {
            Moved::At(place) => (gain(place), gain(place)),
            Moved::Blurred => {
                let reach = self.modulation().track(track).reach(destination);
                let (low, high) = reach.unwrap_or_default();
                (gain(base.to_f32() + low), gain(base.to_f32() + high))
            }
        }
    }

    /// Returns the place on a card for a place of the parameter behind it.
    ///
    /// They differ for a chop. Its card shows the value of the chop, and the parameter belongs
    /// to all chops. The sampler multiplies both levels, and adds both pitches and both pans.
    pub(crate) fn place_on_card(
        &self,
        track: TrackIndex,
        (destination, stored): (Destination, Norm),
        place: f32,
    ) -> f32 {
        let is_chop =
            Self::kind(track) == TrackKind::Sampler && destination.place == Place::Instrument;
        let setting = destination.setting_of_chop().filter(|_| is_chop);
        let of_chop = setting.and_then(|setting| CHOP.get(usize::from(setting)));
        let (Some(of_chop), Some((of_all, _))) = (of_chop, self.parameter(track, destination))
        else {
            return place;
        };
        let of_all = of_all.curve().apply(Sum::new(place));
        let own = of_chop.curve().apply(Sum::from(stored));
        let sum = if setting == Some(ChopSettings::LEVEL) {
            own * of_all
        } else {
            own + of_all
        };
        of_chop.curve().place_of(sum)
    }

    pub(crate) fn moved(&self, track: TrackIndex, destination: Destination) -> Option<Moved> {
        self.live.moved(track, destination)
    }
}
