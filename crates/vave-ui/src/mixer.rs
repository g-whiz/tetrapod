use vave_dsp::{exp2, log2};
use vave_engine::CHANNEL;
use vave_mod::{Curve, Descriptor, Norm, Patch, Place};
use vave_seq::{TRACKS, TrackIndex};

/// The value of a level, a send, or a side that is turned up fully.
pub(crate) const FULL: i16 = 128;

/// A row of the mixer, which holds one value of each track.
#[expect(
    clippy::exhaustive_enums,
    reason = "the engine that plays the mixer has to know every value"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MixerRow {
    /// The level, from 0 to 128.
    #[default]
    Level,
    /// The place between left and right, from -128 to 128.
    Pan,
    /// The send to the delay, from 0 to 128.
    Delay,
    /// The send to the reverb, from 0 to 128.
    Reverb,
}

impl MixerRow {
    pub(crate) const ALL: [Self; 4] = [Self::Level, Self::Pan, Self::Delay, Self::Reverb];

    const fn lowest(self) -> i16 {
        match self {
            Self::Pan => -FULL,
            Self::Level | Self::Delay | Self::Reverb => 0,
        }
    }

    /// Returns the number of the parameter in the channel of the engine.
    pub(crate) const fn number(self) -> u8 {
        FIRST_NUMBER + self as u8
    }

    /// Returns the row of a parameter in the channel of the engine.
    pub(crate) fn of_number(number: u8) -> Option<Self> {
        let row = number.checked_sub(FIRST_NUMBER)?;
        Self::ALL.get(usize::from(row)).copied()
    }

    /// Returns what describes the value in the engine.
    pub(crate) const fn descriptor(self) -> &'static Descriptor {
        &CHANNEL.parameters()[self.number() as usize]
    }

    /// Returns the place of a stored value on the slider of its row, from 0 to 1.
    pub(crate) fn place(self, stored: f32) -> f32 {
        match self {
            Self::Pan => stored,
            Self::Level | Self::Delay | Self::Reverb if stored > 0.0 => {
                exp2((stored - 1.0) * (LEVEL_RANGE / DECIBELS))
            }
            Self::Level | Self::Delay | Self::Reverb => 0.0,
        }
    }
}

/// The number of the level in the channel of the engine. The other rows follow in their order.
const FIRST_NUMBER: u8 = 4;

/// The decibels that a square has for each octave of its root.
const DECIBELS: f32 = 12.041_2;

/// The decibels of a level between its lowest value above 0 and its highest one.
const LEVEL_RANGE: f32 = decibels(MixerRow::Level);

const _: () = {
    assert!(
        decibels(MixerRow::Delay) == LEVEL_RANGE && decibels(MixerRow::Reverb) == LEVEL_RANGE,
        "the levels have different ranges"
    );
    assert!(
        matches!(MixerRow::Pan.descriptor().curve(), Curve::Linear { .. }),
        "another parameter has the number of the position"
    );
};

/// Returns the range of a level, or no number for another parameter, which equals nothing.
const fn decibels(row: MixerRow) -> f32 {
    match row.descriptor().curve() {
        Curve::Decibels { min, max } => max - min,
        _ => f32::NAN,
    }
}

/// Returns the value of a level whose gain is the square of `share`, which goes from 0 to 1.
///
/// The function is safe to call in the audio path.
#[must_use]
pub fn stored_level(share: f32) -> Norm {
    if share > 0.0 {
        norm(1.0 + log2(share) * (DECIBELS / LEVEL_RANGE))
    } else {
        Norm::ZERO
    }
}

/// Returns the value for a number from 0 to 1. Others are limited to this range.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the product lies between 0 and the largest value"
)]
fn norm(share: f32) -> Norm {
    Norm::saturating((share.clamp(0.0, 1.0) * f32::from(Norm::ONE.steps()) + 0.5) as u16)
}

/// An effect that tracks send to.
#[expect(
    clippy::exhaustive_enums,
    reason = "the engine that plays the mixer has to know every send"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Send {
    /// The delay.
    Delay,
    /// The reverb.
    Reverb,
}

/// The channel of a track in the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strip {
    values: [i16; MixerRow::ALL.len()],
    pub(crate) is_muted: bool,
    pub(crate) is_solo: bool,
    /// The sends that a held key turns up fully.
    pub(crate) throws: [bool; 2],
}

impl Strip {
    /// A channel that is silent and in the middle.
    pub const SILENT: Self = Self::new([0; MixerRow::ALL.len()]);

    const fn new(values: [i16; MixerRow::ALL.len()]) -> Self {
        Self {
            values,
            is_muted: false,
            is_solo: false,
            throws: [false; 2],
        }
    }

    /// Returns the channel that the patch of a track holds, muted or not.
    ///
    /// Each row gets the number whose stored value lies nearest. Of the lowest ones, which have
    /// the same stored value, it is the one that is silent.
    #[must_use]
    pub fn from_patch(patch: &Patch, is_muted: bool) -> Self {
        let mut strip = Self {
            is_muted,
            ..Self::SILENT
        };
        for row in MixerRow::ALL {
            let parameter = patch.parameter(Place::Channel, row.number());
            let value = parameter.map_or(Norm::ZERO, |parameter| patch.base(parameter));
            let distance = |number: &i16| {
                let mut other = Self::SILENT;
                other.values[row as usize] = *number;
                other.stored(row).steps().abs_diff(value.steps())
            };
            let nearest = (row.lowest()..=FULL).min_by_key(distance);
            strip.values[row as usize] = nearest.unwrap_or(0);
        }
        strip
    }

    /// Returns the value in a row, without the throws.
    #[must_use]
    pub const fn value(&self, row: MixerRow) -> i16 {
        self.values[row as usize]
    }

    /// Returns the value in a row as the engine stores it, without the throws.
    pub(crate) fn stored(&self, row: MixerRow) -> Norm {
        let share = f32::from(self.value(row)) / f32::from(FULL);
        match row {
            MixerRow::Pan => norm(0.5 + share / 2.0),
            MixerRow::Level | MixerRow::Delay | MixerRow::Reverb => stored_level(share),
        }
    }

    /// Returns the numbers and the values of the parameters in the channel of the engine,
    /// without the throws.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn parameters(&self) -> [(u8, Norm); MixerRow::ALL.len()] {
        MixerRow::ALL.map(|row| (row.number(), self.stored(row)))
    }

    /// Returns whether the track is muted.
    #[must_use]
    pub const fn is_muted(&self) -> bool {
        self.is_muted
    }

    /// Returns whether the track is solo.
    #[must_use]
    pub const fn is_solo(&self) -> bool {
        self.is_solo
    }

    /// Returns whether a held key sends all of the track to an effect.
    #[must_use]
    pub const fn is_thrown(&self, send: Send) -> bool {
        self.throws[send as usize]
    }

    /// Returns what the track sends to an effect, from 0 to 128. A throw sends all.
    #[must_use]
    pub const fn send(&self, send: Send) -> i16 {
        if self.throws[send as usize] {
            return FULL;
        }
        self.value(match send {
            Send::Delay => MixerRow::Delay,
            Send::Reverb => MixerRow::Reverb,
        })
    }

    pub(crate) const fn without_throws(self) -> Self {
        Self {
            throws: [false; 2],
            ..self
        }
    }

    pub(crate) fn change(&mut self, row: MixerRow, difference: i16) {
        let value = &mut self.values[row as usize];
        *value = value.saturating_add(difference).clamp(row.lowest(), FULL);
    }
}

/// The levels, places, and sends of all tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mixer([Strip; TRACKS]);

impl Default for Mixer {
    /// Returns the mixer of a new session.
    fn default() -> Self {
        Self::START
    }
}

impl Mixer {
    pub(crate) const START: Self = Self([
        Strip::new([100, 0, 0, 8]),
        Strip::new([88, 0, 0, 8]),
        Strip::new([92, 0, 0, 0]),
        Strip::new([72, 0, 40, 64]),
    ]);

    /// Creates a mixer from the channels of the tracks.
    #[must_use]
    pub const fn new(strips: [Strip; TRACKS]) -> Self {
        Self(strips)
    }

    /// Returns the channel of a track.
    #[must_use]
    pub fn strip(&self, track: TrackIndex) -> &Strip {
        self.0
            .get(usize::from(track.number()))
            .unwrap_or(&self.0[0])
    }

    pub(crate) fn without_throws(self) -> Self {
        Self(self.0.map(Strip::without_throws))
    }

    pub(crate) fn strip_mut(&mut self, track: TrackIndex) -> Option<&mut Strip> {
        self.0.get_mut(usize::from(track.number()))
    }

    /// Returns whether a track sounds. It does not while it is muted, or while
    /// another track is solo and it is not.
    #[must_use]
    pub fn is_heard(&self, track: TrackIndex) -> bool {
        let strip = self.strip(track);
        !strip.is_muted && (strip.is_solo || !self.0.iter().any(|strip| strip.is_solo))
    }
}

#[cfg(test)]
mod tests {
    use vave_mod::Norm;

    use super::{FULL, MixerRow, Strip, stored_level};

    #[test]
    fn a_stored_value_leads_back_to_its_place_on_the_slider() {
        for row in MixerRow::ALL {
            assert_eq!(MixerRow::of_number(row.number()), Some(row));
            for value in [0, 1, 64, 100, FULL] {
                let mut strip = Strip::new([0; 4]);
                strip.values[row as usize] = value;
                let place = f32::from(value) / f32::from(FULL);
                let place = if row == MixerRow::Pan {
                    0.5 + place / 2.0
                } else {
                    place
                };
                let shown = row.place(strip.stored(row).to_f32());
                let is_silent = row != MixerRow::Pan && value == 1;
                let place = if is_silent { 0.0 } else { place };
                assert!((shown - place).abs() < 0.001, "{row:?} {value} {shown}");
            }
        }
        assert_eq!(MixerRow::of_number(3), None);
        assert_eq!(MixerRow::of_number(8), None);
    }

    #[test]
    fn half_of_a_slider_is_a_quarter_of_the_gain() {
        let decibels = |share| 60.0 * (stored_level(share).to_f32() - 1.0);
        assert!((decibels(0.5) + 12.041).abs() < 0.002);
        assert!((decibels(0.1) + 40.0).abs() < 0.002);
        assert_eq!(stored_level(1.0), Norm::ONE);
        assert_eq!(stored_level(0.0), Norm::ZERO);
    }
}
