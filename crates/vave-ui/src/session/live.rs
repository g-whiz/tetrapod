//! The values of the screen that the modulators move, on their way from the engine.

use vave_dsp::{exp2, spectrum::LEVELS};
use vave_engine::{
    SAMPLER_LEVEL,
    chops::{CHOP, ChopSettings},
};
use vave_mod::{Curve, InsertIndex, Norm, Place, Sum};
use vave_seq::TrackIndex;

use super::Session;
use crate::{
    KitSound, TrackKind,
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

    /// Takes the reported values for the next picture. The screen shows them until the next call.
    ///
    /// The caller does this when a round of the [`Schedule`](crate::Schedule) begins. In the middle
    /// of a picture, the upper and the lower part of it would show different values.
    pub fn sample_values(&mut self) {
        self.live.sample();
        self.spectrum.sample();
    }

    /// Returns the insert slot behind which the screen shows the spectrum of the sound, if it
    /// does.
    ///
    /// While [`needs_sound`](Self::needs_sound) returns `true`, a player lets the engine copy what
    /// comes out of the slot. It passes its levels to
    /// [`set_spectrum`](Self::set_spectrum) while [`needs_spectrum`](Self::needs_spectrum) returns
    /// `true`. The function is safe to call in the audio path.
    #[must_use]
    pub const fn tapped_slot(&self) -> Option<(TrackIndex, InsertIndex)> {
        self.spectrum.tapped()
    }

    /// Returns whether the engine has to copy the sound of the slot. It need not while a knob turns.
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn needs_sound(&self) -> bool {
        self.spectrum.needs_sound()
    }

    /// Returns whether the next picture can show new levels. It cannot while a knob turns,
    /// because the display then follows the hand first.
    #[must_use]
    pub fn needs_spectrum(&self) -> bool {
        self.spectrum.needs_levels()
    }

    /// Reports the levels behind the present [`tapped_slot`](Self::tapped_slot) for the next
    /// picture, in decibels relative to a sine of full scale.
    pub fn set_spectrum(&mut self, levels: [f32; LEVELS]) {
        self.spectrum.set_levels(levels);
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
        let (gain, base) = (
            |place: f32| level.curve().apply(Sum::new(place)),
            base.to_f32(),
        );
        let (low, high) = match moved {
            Moved::At(place) => (place, place),
            Moved::Blurred => self.way(track, destination).unwrap_or((base, base)),
        };
        (gain(low), gain(high))
    }

    /// Returns the lowest and the highest place to which the modulators of a track can move a
    /// value, or `None` if nothing moves it.
    pub(crate) fn way(&self, track: TrackIndex, destination: Destination) -> Option<(f32, f32)> {
        let (low, high) = self.modulation().track(track).reach(destination)?;
        let (_, base) = self.parameter(track, destination)?;
        let end = |way: f32| (base.to_f32() + way).clamp(0.0, 1.0);
        Some((end(low), end(high)))
    }

    /// Returns the curve in which the engine reports a value. The screen shows a value of a hit in
    /// the curve of its drum model, which the engine applies later.
    pub(crate) fn reported_curve(
        &self,
        track: TrackIndex,
        destination: Destination,
    ) -> Option<Curve> {
        let is_kit =
            Self::kind(track) == TrackKind::Drums && destination.place == Place::Instrument;
        let descriptor = if is_kit {
            KitSound::parameter(destination.number)
        } else {
            self.parameter(track, destination)
                .map(|(descriptor, _)| descriptor)
        };
        descriptor.map(|descriptor| descriptor.curve())
    }

    /// Returns the place on a card for a place of the parameter behind it.
    ///
    /// They differ for a chop. Its card shows the value of the chop, and the parameter belongs
    /// to all chops. The sampler multiplies both levels, and adds both pitches and both pans. The octaves of a
    /// cycle or a length multiply that of the chop.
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
        let sum = match setting {
            Some(ChopSettings::LEVEL) => own * of_all,
            Some(ChopSettings::CYCLE | ChopSettings::LENGTH) => own * exp2(of_all),
            _ => own + of_all,
        };
        of_chop.curve().place_of(sum)
    }

    pub(crate) fn moved(&self, track: TrackIndex, destination: Destination) -> Option<Moved> {
        self.live.moved(track, destination)
    }
}

#[cfg(test)]
mod tests {
    use vave_engine::{
        SAMPLER_CYCLE, SAMPLER_LENGTH, SAMPLER_LEVEL, SAMPLER_PAN, SAMPLER_PITCH,
        chops::{CHOP, ChopSettings},
    };
    use vave_mod::Sum;
    use vave_seq::TrackIndex;

    use crate::{Session, modulators::Destination, sound::norm};

    /// Returns the value that a card of a chop shows for a set place and one of the sampler.
    fn on_card(setting: u8, number: u8, own: f32, all: f32) -> f32 {
        let session = Session::new();
        let track = TrackIndex::new(1).unwrap();
        let destination = Destination::of_instrument(number);
        let curve = CHOP[usize::from(setting)].curve();
        let own = norm(curve.place_of(own));
        let (sampler, _) = session.parameter(track, destination).unwrap();
        let all = sampler.curve().place_of(all);
        curve.apply(Sum::new(session.place_on_card(
            track,
            (destination, own),
            all,
        )))
    }

    #[test]
    fn a_card_of_a_chop_shows_what_the_sampler_plays() {
        for (setting, number, own, all, together) in [
            (ChopSettings::PITCH, SAMPLER_PITCH, 5.0, 0.0, 5.0),
            (ChopSettings::PITCH, SAMPLER_PITCH, 5.0, -7.0, -2.0),
            (ChopSettings::PAN, SAMPLER_PAN, 0.25, 0.5, 0.75),
            (ChopSettings::PAN, SAMPLER_PAN, 0.75, 0.5, 1.0),
            (ChopSettings::LEVEL, SAMPLER_LEVEL, 0.5, 1.0, 0.5),
            (ChopSettings::LEVEL, SAMPLER_LEVEL, 0.5, 0.5, 0.25),
            (ChopSettings::CYCLE, SAMPLER_CYCLE, 0.02, 1.0, 0.04),
            (ChopSettings::LENGTH, SAMPLER_LENGTH, 1.0, -1.0, 0.5),
        ] {
            let shown = on_card(setting, number, own, all);
            assert!(
                (shown - together).abs() < 0.01,
                "{number}: {shown}, not {together}"
            );
        }
    }
}
