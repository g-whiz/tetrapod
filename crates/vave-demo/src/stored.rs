//! Turns the session of the screens into a stored project and back.

use vave_engine::MIXER;
use vave_mod::{Norm, Patch, Place};
use vave_project::{Project, SHARED_PLACES, SharedModule};
use vave_seq::{Command, TRACKS, TrackIndex};
use vave_ui::{Effects, Mixer, Session, SessionParts, Strip, TrackKind};

use crate::{
    KeepError,
    changes::{self, MASTER_LEVEL, Screens},
    sound::PAD_VOICES,
};

/// The shared place of the mixer.
const MIXER_PLACE: usize = 0;

/// Writes the session to `project`, whatever it held.
///
/// The project gets neither the solos nor the throws, nor the settings of a kind of modulator
/// that a slot does not use. It takes far longer than a block.
///
/// # Errors
///
/// Returns [`KeepError::DoesNotFit`] if a part of the session does not fit. Then `project` is
/// not whole.
#[inline(never)]
pub fn write_project(session: &Session, project: &mut Project) -> Result<(), KeepError> {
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
            Command::Mode(key, mode) => settings.with_mode(key, mode),
            Command::Quantization(quantization) => settings.with_quantization(quantization),
            _ => *settings,
        };
    }
    let shared = project.shared_mut();
    *shared = [SharedModule::EMPTY; SHARED_PLACES];
    if is_whole & write_mixer(session, &mut shared[MIXER_PLACE]) {
        Ok(())
    } else {
        Err(KeepError::DoesNotFit)
    }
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

/// Returns whether the shared places hold nothing except the mixer, whose volume no project sets.
fn can_read_shared(shared: &[SharedModule; SHARED_PLACES]) -> bool {
    let mut places = shared.iter().map(SharedModule::module).enumerate();
    let is_known = places.all(|(place, module)| {
        module.is_none_or(|module| place == MIXER_PLACE && module.kind() == MIXER.kind())
    });
    let mut parameters = MIXER.parameters().iter();
    let volume = parameters.find(|parameter| parameter.number() == MASTER_LEVEL);
    let has_volume = volume.is_some_and(|volume| {
        let stored = shared[MIXER_PLACE].value(MASTER_LEVEL);
        stored.is_some_and(|stored| stored != volume.default_value())
    });
    is_known && !has_volume
}

/// Returns whether the channels of the screens have exactly the stored values.
fn can_read_channels(project: &Project, strips: &[Strip; TRACKS]) -> bool {
    let mut tracks = project.patches().iter().zip(strips);
    tracks.all(|(patch, strip)| {
        strip.parameters().into_iter().all(|(number, value)| {
            let parameter = patch.parameter(Place::Channel, number);
            parameter.is_none_or(|parameter| patch.base(parameter) == value)
        })
    })
}

/// Opens `project` in the session, which stops and keeps its breaks.
///
/// # Errors
///
/// Returns [`KeepError::NotShown`] and changes nothing if the project has something that no
/// screen shows.
#[inline(never)]
pub fn open_project(project: &Project, session: &mut Session) -> Result<(), KeepError> {
    let mixer = &project.shared()[MIXER_PLACE];
    if !can_read_shared(project.shared()) {
        return Err(KeepError::NotShown);
    }
    let mut tracks = TrackIndex::all().zip(project.patches());
    let strips = [(); TRACKS].map(|()| {
        tracks.next().map_or(Strip::SILENT, |(track, patch)| {
            let muted = mixer.value(changes::mute(track));
            Strip::from_patch(patch, muted.is_some_and(|muted| muted > Norm::HALF))
        })
    });
    if !can_read_channels(project, &strips) {
        return Err(KeepError::NotShown);
    }
    let sends = Effects::default();
    let sends = sends.sends().fold(sends, |effects, (number, value)| {
        effects.with_send(number, mixer.value(number).unwrap_or(value))
    });
    let mut chops = Session::KINDS.iter().zip(project.chops());
    let Some((_, chops)) = chops.find(|(kind, _)| **kind == TrackKind::Sampler) else {
        return Err(KeepError::NotShown);
    };
    let parts = SessionParts {
        song: project.song(),
        patches: project.patches(),
        chops,
        mixer: Mixer::new(strips),
        sends,
        settings: project.settings().commands(),
    };
    session
        .open_parts(&parts)
        .map_err(|_not_shown| KeepError::NotShown)
}
