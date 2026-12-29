//! How loud each part of a chop sounds, compared with its recording.

use vave_dsp::exp2;
use vave_engine::{
    Recording,
    chops::{Chop, ChopMode, ChopSettings, ChopSpeed},
};
use vave_mod::Norm;
use vave_seq::Tempo;

use crate::{draw::fall, waves::Part};

/// The gain of what is as loud as its recording.
pub(crate) const WHOLE: u8 = u8::MAX;

/// The loudness of a chop over a waveform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Loudness {
    /// All of it is as loud as the recording.
    Whole,
    Shot {
        settings: ChopSettings,
        level: f32,
        view: Places,
    },
    /// The attack and the release last for these parts of the chop.
    Envelope {
        attack: f32,
        release: f32,
        level: f32,
        view: Places,
    },
}

/// The start and the end of a waveform, as places in a chop, whose own are 0 and 1.
type Places = (f32, f32);

impl Loudness {
    /// Follows a chop at a tempo, over the waveform of a part of its recording.
    ///
    /// With an envelope, the note ends so early that the release is over at the end of the chop.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a recording has fewer than 2^24 samples, which a float holds"
    )]
    pub(crate) fn new(chop: Chop, recording: &Recording<'_>, tempo: Tempo, part: Part) -> Self {
        /// The seconds of a minute, in hundredths, which are the unit of a tempo.
        const SECONDS: f32 = 6000.0;
        let settings = chop.settings();
        let length = (chop.end() - chop.start()) as f32;
        let place = |sample: u32| (sample as f32 - chop.start() as f32) / length;
        let view = (place(part.start), place(part.end));
        let level = settings.applied(ChopSettings::LEVEL);
        if settings.mode() == ChopMode::Shot {
            let is_whole = settings.value(ChopSettings::FADE_OUT) == Norm::ZERO
                && settings.value(ChopSettings::LEVEL) == Norm::ONE;
            return if is_whole {
                Self::Whole
            } else {
                Self::Shot {
                    settings,
                    level,
                    view,
                }
            };
        }
        let original = if settings.speed() == ChopSpeed::Fixed {
            recording.sample_rate()
        } else {
            let beats = 4.0 * f32::from(recording.bars());
            recording.samples() as f32 * f32::from(tempo.hundredths()) / (SECONDS * beats)
        };
        let pitch = if settings.speed().cycle().is_some() {
            0.0
        } else {
            settings.applied(ChopSettings::PITCH)
        };
        let share = original * exp2(pitch / 12.0) / length;
        Self::Envelope {
            attack: settings.applied(ChopSettings::ATTACK) * share,
            release: settings.applied(ChopSettings::RELEASE) * share,
            level,
            view,
        }
    }

    /// Fills in the gain of each column of the waveform.
    pub(crate) fn fill(&self, gains: &mut [u8]) {
        let (Self::Shot { view, .. } | Self::Envelope { view, .. }) = self else {
            gains.fill(WHOLE);
            return;
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "a waveform has at most as many columns as the display"
        )]
        let step = (view.1 - view.0) / gains.len().max(1) as f32;
        let mut place = view.0 + step / 2.0;
        for gain in gains {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the gain of a chop lies between 0 and 1"
            )]
            let rounded = (self.at(place) * f32::from(WHOLE) + 0.5) as u8;
            *gain = rounded;
            place += step;
        }
    }

    /// Returns the gain at a place in the chop.
    fn at(&self, place: f32) -> f32 {
        match self {
            Self::Whole => 1.0,
            Self::Shot {
                settings, level, ..
            } => level * settings.gain_before_end(1.0 - place),
            Self::Envelope {
                attack,
                release,
                level,
                ..
            } => {
                let rise = (place / attack.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
                let since_end = place - (1.0 - release);
                level * rise * fall(since_end / release.max(f32::MIN_POSITIVE))
            }
        }
    }
}
