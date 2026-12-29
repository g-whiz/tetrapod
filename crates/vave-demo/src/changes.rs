//! Brings the values of the screens into the patches of the tracks and into the mixer.

use vave_dsp::log2;
use vave_engine::{
    CHANNEL, KIT, SAMPLER, SYNTHESIZER,
    mixer::{MixerChange, Performance},
};
use vave_mod::{Curve, ModuleDescriptor, Norm, Patch, PatchChange, Place};
use vave_seq::{MELODIC_EFFECTS, TRACKS, TrackIndex};
use vave_ui::{Mixer, MixerRow, Modulation, Send, Session, Sounds, Strip, TrackKind};

use crate::modulators;

/// The most changes that a track gets in a block. The rest follows in the next ones.
const CHANGES: usize = 16;

/// The number of the parameter of a synthesizer that sets how many voices it has.
const VOICES: u8 = 14;
const VOICE_COUNTS: u8 = 4;

/// The number of the parameter of the mixer that sets the level of the whole mix.
const MASTER_LEVEL: u8 = 6;
/// The number of the parameter that mutes the first track.
const FIRST_MUTE: u8 = 8;

/// The decibels of a level between its lowest value above 0 and its highest one.
const LEVEL_RANGE: f32 = match CHANNEL.parameters()[4].curve() {
    Curve::Decibels { min, max } => max - min,
    _ => panic!("a level is even in decibels"),
};

/// The changes that a track makes before a block.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Changes {
    list: [PatchChange; CHANGES],
    count: usize,
}

impl Changes {
    pub(crate) const NONE: Self = Self {
        list: [PatchChange::Module(Place::NoteEffects, None); CHANGES],
        count: 0,
    };

    pub(crate) fn list(&self) -> &[PatchChange] {
        self.list.get(..self.count).unwrap_or(&[])
    }

    pub(crate) const fn clear(&mut self) {
        self.count = 0;
    }

    /// Adds a change, and returns whether there was room for it.
    fn add(&mut self, change: PatchChange) -> bool {
        let Some(place) = self.list.get_mut(self.count) else {
            return false;
        };
        *place = change;
        self.count += 1;
        true
    }
}

/// How far the changes of a track have come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    /// The patch has every value.
    Done,
    /// Values are left for the next block.
    Partial,
    /// The patch refuses a value.
    Refused,
}

/// Gives a new track its modules and the values of the session. Returns whether the patch
/// accepts all of them.
#[inline(never)]
pub(crate) fn set_up(
    patch: &mut Patch,
    track: TrackIndex,
    (sounds, mixer, modulation): (&Sounds, &Mixer, &Modulation),
    voices: u8,
) -> bool {
    /// Stretches the bars of a break to the tempo of the song by their speed.
    const FOLLOWS_TEMPO: Norm = Norm::for_choice(1, 2);

    let modules: &[(Place, &'static ModuleDescriptor)] =
        match Session::KINDS.get(usize::from(track.number())) {
            Some(TrackKind::Drums) => &[(Place::Instrument, &KIT)],
            Some(TrackKind::Sampler) => &[(Place::Instrument, &SAMPLER)],
            Some(TrackKind::Synthesizer) => &[
                (Place::NoteEffects, &MELODIC_EFFECTS),
                (Place::Instrument, &SYNTHESIZER),
            ],
            None => &[],
        };
    let mut is_accepted = true;
    for (place, module) in modules.iter().chain(&[(Place::Channel, &CHANNEL)]) {
        let change = PatchChange::Module(*place, Some(module));
        is_accepted &= patch.apply(&change).is_ok();
    }
    if Session::KINDS.get(usize::from(track.number())) == Some(&TrackKind::Sampler)
        && let Some(parameter) = patch.parameter(Place::Instrument, 0)
    {
        let change = PatchChange::Base(parameter, FOLLOWS_TEMPO);
        is_accepted &= patch.apply(&change).is_ok();
    }
    for (place, number, value) in wanted(track, sounds, mixer, voices) {
        if let Some(parameter) = patch.parameter(place, number)
            && patch.base(parameter) != value
        {
            let change = PatchChange::Base(parameter, value);
            is_accepted &= patch.apply(&change).is_ok();
        }
    }
    let is_whole = modulators::follow(patch, modulation.track(track), |patch, change| {
        is_accepted &= patch.apply(&change).is_ok();
        true
    });
    is_accepted && is_whole
}

/// Moves a patch towards the values of the session, and collects the same changes for its
/// track.
#[inline(never)]
pub(crate) fn follow(
    patch: &mut Patch,
    changes: &mut Changes,
    track: TrackIndex,
    (sounds, mixer, modulation): (&Sounds, &Mixer, &Modulation),
    voices: u8,
) -> Progress {
    let mut progress = Progress::Done;
    for (place, number, value) in wanted(track, sounds, mixer, voices) {
        let Some(parameter) = patch.parameter(place, number) else {
            continue;
        };
        if patch.base(parameter) == value {
            continue;
        }
        let change = PatchChange::Base(parameter, value);
        if !changes.add(change) {
            return Progress::Partial;
        }
        if patch.apply(&change).is_err() {
            progress = Progress::Refused;
        }
    }
    let is_whole = modulators::follow(patch, modulation.track(track), |patch, change| {
        if !changes.add(change) {
            return false;
        }
        if patch.apply(&change).is_err() {
            progress = Progress::Refused;
        }
        true
    });
    if is_whole {
        progress
    } else {
        Progress::Partial
    }
}

/// Returns every value that the screens can change, with its place and its number in the patch
/// of a track. The numbers of a kit have gaps, for which a patch has no parameter.
fn wanted(
    track: TrackIndex,
    sounds: &Sounds,
    mixer: &Mixer,
    voices: u8,
) -> impl Iterator<Item = (Place, u8, Norm)> {
    let is_kit = Session::KINDS.get(usize::from(track.number())) == Some(&TrackKind::Drums);
    let kit = is_kit.then(|| sounds.kit().parameters());
    let synthesizer = sounds.synthesizer(track).map(|sound| {
        sound.parameters().map(move |(number, value)| {
            let most = Norm::for_choice(voices.saturating_sub(1), VOICE_COUNTS);
            let value = if number == VOICES {
                value.min(most)
            } else {
                value
            };
            (number, value)
        })
    });
    let of_instrument = kit
        .into_iter()
        .flatten()
        .chain(synthesizer.into_iter().flatten())
        .map(|(number, value)| (Place::Instrument, number, value));
    let of_channel = channel(mixer.strip(track))
        .into_iter()
        .map(|(number, value)| (Place::Channel, number, value));
    of_instrument.chain(of_channel)
}

/// Returns the values of a channel with their numbers. The mixer of the engine adds the throws.
fn channel(strip: &Strip) -> [(u8, Norm); 4] {
    let share = |row| f32::from(strip.value(row)) / 128.0;
    [
        (4, level(share(MixerRow::Level))),
        (5, norm(0.5 + share(MixerRow::Pan) / 2.0)),
        (6, level(share(MixerRow::Delay))),
        (7, level(share(MixerRow::Reverb))),
    ]
}

/// Returns the value of a level whose gain is the square of `share`, which goes from 0 to 1.
fn level(share: f32) -> Norm {
    /// The decibels that a square has for each octave of its root.
    const DECIBELS: f32 = 12.041_2;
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

/// Returns the changes that mute the tracks as the session does.
pub(crate) fn mutes(mixer: &Mixer) -> [MixerChange; TRACKS] {
    let mut numbers = FIRST_MUTE..;
    let mut tracks = TrackIndex::all();
    [(); TRACKS].map(|()| {
        let is_muted = tracks
            .next()
            .is_some_and(|track| mixer.strip(track).is_muted());
        let value = Norm::for_choice(is_muted.into(), 2);
        MixerChange::new(numbers.next().unwrap_or(FIRST_MUTE), value)
    })
}

/// Returns the solos and the throws of the session.
pub(crate) fn performance(mixer: &Mixer) -> Performance {
    TrackIndex::all().fold(Performance::NONE, |performance, track| {
        let strip = mixer.strip(track);
        performance
            .with_solo(track, strip.is_solo())
            .with_delay_throw(track, strip.is_thrown(Send::Delay))
            .with_reverb_throw(track, strip.is_thrown(Send::Reverb))
    })
}

/// Returns the change that sets the volume of the whole mix, from 0 to 1.
pub(crate) fn volume(volume: f32) -> MixerChange {
    MixerChange::new(MASTER_LEVEL, level(volume))
}
