use vave_engine::chops::Chops;
use vave_mod::Patch;
use vave_seq::{Command, Edit, Song, TRACKS, TrackIndex};

use super::{NO_SOUND, Playback, Session};
use crate::{Effects, Mixer, Modulation, Sounds};

/// The parts of a stored project that a [`Session`] opens.
#[expect(
    clippy::exhaustive_structs,
    reason = "whoever opens a project has every part of it"
)]
#[derive(Clone, Copy, Debug)]
pub struct SessionParts<'a> {
    /// The clips, the scenes, and the tunings.
    pub song: &'a Song,
    /// The sound of each track, without the levels of its channel.
    pub patches: &'a [Patch; TRACKS],
    /// The chops of the sampler.
    pub chops: &'a Chops,
    /// The channels of the tracks.
    pub mixer: Mixer,
    /// The effects of which only the values of the delay and the reverb count. The patches
    /// hold those in the slots of the tracks.
    pub sends: Effects,
    /// The tempo, the key and the mode, and the time for which launches wait.
    pub settings: [Command; 3],
}

/// A stored project has something that no screen shows, so the next save would lose it.
#[expect(
    clippy::exhaustive_structs,
    reason = "the refusal has no other reason, and none that names the part"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotShown;

impl core::fmt::Display for NotShown {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("project with parts that no screen shows")
    }
}

impl core::error::Error for NotShown {}

impl Session {
    /// Returns the commands that give a sequencer the tempo of the session, the key and the
    /// mode of its project, and the time for which its launches wait.
    #[must_use]
    pub fn settings(&self) -> [Command; 3] {
        self.playback().commands()
    }

    pub(super) fn playback(&self) -> Playback {
        let status = self.status(NO_SOUND);
        Playback {
            tempo: status.tempo(),
            mode: self.mode,
            quantization: status.quantization(),
        }
    }

    /// Stops playback and replaces the project by a stored one. The breaks stay.
    ///
    /// # Errors
    ///
    /// Returns [`NotShown`] and changes nothing if a patch has something that no screen shows,
    /// such as another instrument or the value of a macro.
    #[inline(never)]
    pub fn open_parts(&mut self, parts: &SessionParts<'_>) -> Result<(), NotShown> {
        let tracks = || TrackIndex::all().zip(parts.patches);
        let can_read = tracks().all(|(track, patch)| {
            Sounds::can_read(track, patch)
                && Effects::can_read(patch)
                && Modulation::can_read(patch)
        });
        if !can_read {
            return Err(NotShown);
        }
        self.sequencer.reset();
        self.history.clear();
        self.song.clone_from(parts.song);
        self.mixer = parts.mixer.without_throws();
        self.chops.clone_from(parts.chops);
        self.effects = parts.sends;
        for (track, patch) in tracks() {
            self.sounds.read(track, patch);
            self.effects.read(track, patch);
            self.modulation.read(track, patch);
        }
        self.finish_opening(parts.settings);
        Ok(())
    }

    /// Stops playback and opens an empty project. The breaks stay.
    pub fn open_empty(&mut self) {
        self.open(None);
    }

    /// Empties everything except the sequencer and the history.
    pub(super) fn clear_project(&mut self) {
        let reset = self.song.apply(&Edit::Reset);
        debug_assert!(reset.is_ok(), "a song can always be emptied");
        self.mixer = Mixer::START;
        self.sounds.clone_from(const { &Sounds::new() });
        self.modulation.copy_from(const { &Modulation::new() });
        self.effects = Effects::START;
        if !self.place_bars() {
            self.cut_first_break();
        }
    }

    /// Gives the sequencer the settings of a project that is there apart from them.
    pub(super) fn finish_opening(&mut self, settings: impl IntoIterator<Item = Command>) {
        for setting in settings {
            if let Command::Mode(key, mode) = setting {
                self.mode = (key, mode);
            }
            self.sequencer.command(setting);
        }
        self.changes = self.changes.wrapping_add(1);
        self.count_modulation_changes();
        self.is_unsaved = false;
    }
}

impl Playback {
    pub(super) const fn commands(self) -> [Command; 3] {
        let (key, mode) = self.mode;
        [
            Command::Tempo(self.tempo),
            Command::Mode(key, mode),
            Command::Quantization(self.quantization),
        ]
    }
}
