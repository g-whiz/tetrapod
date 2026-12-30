//! Turns the session of the screens into a stored project and back.

use vave_engine::MIXER;
use vave_mod::{Norm, Patch};
use vave_project::{Project, SharedModule};
use vave_seq::{Command, TRACKS, TrackIndex};
use vave_ui::{Effects, Mixer, Session, SessionParts, TrackKind};

use crate::{
    changes::{self, Screens},
    sound::PAD_VOICES,
};

/// The shared place of the mixer.
const MIXER_PLACE: usize = 0;

/// Writes the session to `project`, whatever it held. Returns `false` if a part of the session
/// does not fit, and then `project` is not whole.
///
/// The project gets neither the solos nor the throws, nor the settings of a kind of modulator
/// that a slot does not use. It takes far longer than a block.
#[must_use = "a project that is not whole must not be saved"]
#[inline(never)]
pub fn write_project(session: &Session, project: &mut Project) -> bool {
    let screens = Screens {
        sounds: session.sounds(),
        mixer: session.mixer(),
        effects: session.effects(),
        modulation: session.modulation(),
    };
    let (song, patches) = project.parts_mut();
    song.clone_from(session.song());
    let mut is_whole = true;
    for (track, patch) in TrackIndex::all().zip(patches) {
        patch.clone_from(const { &Patch::new() });
        is_whole &= changes::set_up(patch, track, screens, PAD_VOICES);
    }
    for track in TrackIndex::all() {
        let chops = project.chops_mut(track);
        if Session::KINDS.get(usize::from(track.number())) == Some(&TrackKind::Sampler) {
            chops.clone_from(session.chops());
        } else {
            *chops = vave_engine::chops::Chops::new();
        }
    }
    let settings = project.settings_mut();
    *settings = vave_project::Settings::new();
    for command in session.settings() {
        *settings = match command {
            Command::Tempo(tempo) => settings.with_tempo(tempo),
            Command::Quantization(quantization) => settings.with_quantization(quantization),
            _ => *settings,
        };
    }
    let shared = project.shared_mut();
    *shared = [SharedModule::EMPTY; vave_project::SHARED_PLACES];
    is_whole & write_mixer(session, &mut shared[MIXER_PLACE])
}

fn write_mixer(session: &Session, place: &mut SharedModule) -> bool {
    let Ok(mut mixer) = SharedModule::new(&MIXER) else {
        return false;
    };
    let mutes = changes::mutes(session.mixer());
    let mut values = session.effects().sends().chain(mutes);
    let is_whole = values.all(|(number, value)| mixer.set(number, value).is_ok());
    *place = mixer;
    is_whole
}

/// Opens `project` in the session, which stops and keeps its breaks. Returns `false` and
/// changes nothing if the project has something that no screen shows.
#[must_use = "a refused project is not open"]
#[inline(never)]
pub fn open_project(project: &Project, session: &mut Session) -> bool {
    let mixer = &project.shared()[MIXER_PLACE];
    let mut tracks = TrackIndex::all().zip(project.patches());
    let strips = [(); TRACKS].map(|()| {
        tracks
            .next()
            .map_or(vave_ui::Strip::SILENT, |(track, patch)| {
                let muted = mixer.value(changes::mute(track));
                vave_ui::Strip::from_patch(patch, muted.is_some_and(|muted| muted > Norm::HALF))
            })
    });
    let sends = Effects::default();
    let sends = sends.sends().fold(sends, |effects, (number, value)| {
        effects.with_send(number, mixer.value(number).unwrap_or(value))
    });
    let mut chops = Session::KINDS.iter().zip(project.chops());
    let Some((_, chops)) = chops.find(|(kind, _)| **kind == TrackKind::Sampler) else {
        return false;
    };
    session.open_parts(&SessionParts {
        song: project.song(),
        patches: project.patches(),
        chops,
        mixer: Mixer::new(strips),
        sends,
        settings: project.settings().commands(),
    })
}
