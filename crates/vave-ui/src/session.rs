mod live;
mod modulation;
mod parts;

pub use parts::{NotShown, SessionParts};

use vave_engine::{
    Recording,
    chops::{Chop, ChopLength, ChopSpeed, Chops},
    kit::{HitEngine, HitType, choice_of},
};
use vave_mod::{Descriptor, InsertIndex, ModulatorPosition, Norm, Patch, Place, SLOTS};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Changed, ClipId, ClipIndex, ClipPosition, ClipView, Command, Edit,
    EditError, Frames, History, HistoryError, Key as Root, Launch, LaunchQuantization, Level,
    LiveNote, Mode, Note, NoteNumber, NoteSource, OTHER_BYTES, Other, PULSES_PER_QUARTER, Pitch,
    RecordQuantization, RecordSettings, RecordStatus, Sequencer, Song, Status, TRACKS, Tempo,
    TrackIndex,
};

use crate::{
    Effects, Key, Mixer, Modulation, Sounds, Strip,
    chop::{self, ChopValue},
    effects::{Effect, EffectPart, Third},
    interface::moved,
    live::Live,
    mixer::FULL,
    modulators::{Part, bytes_of},
    notes,
    sound::{self, HitIndex, PART_VALUES, SoundPart},
    spectrum::Spectrum,
};

/// Stands for the sound where it makes no difference, such as for the position in a
/// clip.
pub(crate) const NO_SOUND: [&Patch; TRACKS] = [const { &Patch::new() }; TRACKS];

/// What makes the sound of a track.
#[expect(
    clippy::exhaustive_enums,
    reason = "the engine has to know every instrument"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrackKind {
    /// A kit of 8 drum hits. The number of a note is that of a hit.
    Drums,
    /// A sampler with 16 chops. The number of a note is that of a chop.
    Sampler,
    /// A synthesizer, which plays melodies.
    Synthesizer,
}

impl TrackKind {
    /// Returns the number of sounds that a step editor shows as rows, which is 0
    /// for an instrument that plays melodies.
    pub(crate) const fn sounds(self) -> u8 {
        match self {
            Self::Drums => 8,
            Self::Sampler => 16,
            Self::Synthesizer => 0,
        }
    }
}

/// What a project keeps of a [`Session`].
#[derive(Clone, Debug)]
pub(crate) struct Content {
    pub(crate) song: Song,
    mixer: Mixer,
    chops: Chops,
    sounds: Sounds,
    modulation: Modulation,
    effects: Effects,
    /// The commands that give a sequencer the settings of the project.
    settings: [Command; 4],
}

/// The commands for the settings of a new sequencer.
const NEW_SETTINGS: [Command; 4] = [
    Command::Tempo(Tempo::DEFAULT),
    Command::Mode(Root::C, Mode::Chromatic),
    Command::Quantization(LaunchQuantization::Bar),
    Command::RecordSettings(RecordSettings::DEFAULT),
];

impl Content {
    /// Creates an empty project with the settings of a new sequencer.
    pub(crate) const fn new() -> Self {
        Self {
            song: Song::new(),
            mixer: Mixer::START,
            chops: Chops::new(),
            sounds: Sounds::new(),
            modulation: Modulation::new(),
            effects: Effects::START,
            settings: NEW_SETTINGS,
        }
    }
}

/// An open project: its song, the sequencer that plays it, and its mixer.
#[derive(Clone, Debug)]
pub struct Session {
    song: Song,
    history: History,
    sequencer: Sequencer,
    mixer: Mixer,
    /// The recordings of the device, which belong to every project.
    ///
    /// A session without them has nothing here, and no empty list, so that its memory can be zeros
    /// before [`start_anew`](Self::start_anew).
    breaks: Option<&'static [Recording<'static>]>,
    chops: Chops,
    sounds: Sounds,
    modulation: Modulation,
    modulation_changes: [u32; TRACKS],
    modulator_positions: [[Option<ModulatorPosition>; SLOTS]; TRACKS],
    /// Where the modulators have moved the values on the screen.
    pub(crate) live: Live,
    pub(crate) spectrum: Spectrum,
    effects: Effects,
    block_start: u32,
    /// The loudest sample of each track in its last blocks, from 0 to 128.
    peaks: [u8; TRACKS],
    /// The same with a faster fall, which leaves room for the next hit.
    loudness: [u8; TRACKS],
    /// The first value of a drum hit that the last undo or redo changed.
    restored: Option<u8>,
    /// The number of changes of the song and of the mixer.
    changes: u32,
    /// Whether the project differs from what was saved or opened last.
    is_unsaved: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// The instruments of the four tracks.
    pub const KINDS: [TrackKind; TRACKS] = [
        TrackKind::Drums,
        TrackKind::Sampler,
        TrackKind::Synthesizer,
        TrackKind::Synthesizer,
    ];

    /// Creates a session with an empty song that is stopped.
    ///
    /// A constant or a static holds the result without a temporary copy on the
    /// stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            song: Song::new(),
            history: History::new(),
            sequencer: Sequencer::new(),
            mixer: Mixer::START,
            breaks: None,
            chops: Chops::new(),
            sounds: Sounds::new(),
            modulation: Modulation::new(),
            modulation_changes: [0; TRACKS],
            modulator_positions: [[None; SLOTS]; TRACKS],
            live: Live::new(),
            spectrum: Spectrum::new(),
            effects: Effects::START,
            block_start: 0,
            peaks: [0; TRACKS],
            loudness: [0; TRACKS],
            restored: None,
            changes: 0,
            is_unsaved: false,
        }
    }

    /// Makes the session like a [new](Self::new) one where it lies, whatever it held. A new one
    /// would take more than the stack of the device.
    #[inline(never)]
    pub fn start_anew(&mut self) {
        let Self {
            song,
            history,
            sequencer,
            mixer,
            breaks,
            chops,
            sounds,
            modulation,
            modulation_changes,
            modulator_positions,
            live,
            spectrum,
            effects,
            block_start,
            peaks,
            loudness,
            restored,
            changes,
            is_unsaved,
        } = self;
        song.start_anew();
        history.start_anew();
        sequencer.start_anew();
        *mixer = Mixer::START;
        *breaks = None;
        *chops = Chops::new();
        sounds.clone_from(const { &Sounds::new() });
        modulation.copy_from(const { &Modulation::new() });
        *modulation_changes = [0; TRACKS];
        *modulator_positions = [[None; SLOTS]; TRACKS];
        live.start_anew();
        spectrum.tap(None);
        *effects = Effects::START;
        *block_start = 0;
        *peaks = [0; TRACKS];
        *loudness = [0; TRACKS];
        *restored = None;
        *changes = 0;
        *is_unsaved = false;
    }

    /// Computes the events of the next block. The function is safe to call in the
    /// audio path.
    pub fn next_block(&mut self, patches: &[Patch; TRACKS], output: &mut BlockOutput) {
        self.sequencer.next_block(&self.song, patches, output);
        self.block_start = self.block_start.wrapping_add(BLOCK_FRAMES.into());
        self.live.next_block();
    }

    /// Returns the mixer.
    #[must_use]
    pub const fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    /// Returns the chops of the sampler, whose recordings are places in the breaks. The
    /// function is safe to call in the audio path.
    #[must_use]
    pub const fn chops(&self) -> &Chops {
        &self.chops
    }

    /// Returns the sounds that the screens shape. The function is safe to call in the audio
    /// path.
    #[must_use]
    pub const fn sounds(&self) -> &Sounds {
        &self.sounds
    }

    /// Returns the insert effects of the tracks, and the settings of the delay and the reverb.
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn effects(&self) -> &Effects {
        &self.effects
    }

    /// Keeps what a change outside the song is about to replace, for the undo.
    fn record(&mut self, key: UndoKey, old: [u8; OTHER_BYTES]) -> Result<(), HistoryError> {
        self.history.record(&self.song, key.entry(old))?;
        self.count_change();
        Ok(())
    }

    const fn count_change(&mut self) {
        self.is_unsaved = true;
        self.changes = self.changes.wrapping_add(1);
    }

    /// Replaces the effect in a slot of a track, or some of its values. Another kind has other
    /// values, so nothing that moved the old ones stays.
    pub(crate) fn set_effect(
        &mut self,
        track: TrackIndex,
        slot: InsertIndex,
        effect: Effect,
    ) -> Result<(), HistoryError> {
        let is_other = effect.kind() != self.effects.slot(track, slot).kind();
        let mut effects = self.effects;
        effects.set_slot(track, slot, effect);
        let replaced = is_other.then_some((track, Place::Insert(slot)));
        self.change_effects(&effects, &EffectPart::of_slot(track, slot), replaced)
    }

    /// Turns the tempo by whole quarter notes per minute.
    pub(crate) fn turn_tempo(&mut self, detents: i8) -> Result<(), HistoryError> {
        const STEP: i32 = 100;
        let old = self.tempo();
        let whole = (i32::from(old.hundredths()) + STEP / 2) / STEP;
        let new = ((whole + i32::from(detents)) * STEP).clamp(
            Tempo::MIN.hundredths().into(),
            Tempo::MAX.hundredths().into(),
        );
        let new = u16::try_from(new).ok().and_then(|new| Tempo::new(new).ok());
        self.set(Setting::Tempo, new.map(Command::Tempo))
    }

    /// Turns the key by semitones.
    pub(crate) fn turn_key(&mut self, detents: i8) -> Result<(), HistoryError> {
        let (key, mode) = self.sequencer.mode();
        let key = Root::new(moved(key.semitones(), detents, 12)).ok();
        self.set(Setting::Mode, key.map(|key| Command::Mode(key, mode)))
    }

    /// Chooses another mode.
    pub(crate) fn turn_mode(&mut self, detents: i8) -> Result<(), HistoryError> {
        let (key, mode) = self.sequencer.mode();
        let mode = Mode::ALL.get(usize::from(moved(mode as u8, detents, Mode::ALL.len())));
        self.set(Setting::Mode, mode.map(|mode| Command::Mode(key, *mode)))
    }

    /// Turns the seed of all random values. Neighbouring seeds give unrelated values.
    pub(crate) fn turn_seed(&mut self, detents: i8) -> Result<(), HistoryError> {
        const LAST_SEED: u32 = 9_999;
        let old = self.song.seed();
        let new = old
            .saturating_add_signed(detents.into())
            .min(LAST_SEED.max(old));
        if new == old {
            return Ok(());
        }
        self.change(&Edit::Seed(new))
    }

    /// Turns one of the three settings of a recording: where the notes go, the count-in, and the
    /// clicks during a take.
    pub(crate) fn turn_recording(&mut self, knob: u8, detents: i8) -> Result<(), HistoryError> {
        let old = self.record_settings();
        let is_on = detents > 0;
        let new = match knob {
            0 if is_on => old.with_quantization(RecordQuantization::Step),
            0 => old.with_quantization(RecordQuantization::Off),
            1 => old.with_count_in(is_on),
            2 => old.with_metronome(is_on),
            _ => old,
        };
        self.set(Setting::Recording, Some(Command::RecordSettings(new)))
    }

    /// Returns how a take puts live notes into a clip.
    pub(crate) const fn record_settings(&self) -> RecordSettings {
        self.sequencer.record_settings()
    }

    /// Returns what live notes do to the clips.
    pub(crate) fn recording(&self) -> RecordStatus {
        self.sequencer.recording()
    }

    /// Returns how many recorded notes have found no place.
    pub(crate) const fn lost_notes(&self) -> u32 {
        self.sequencer.lost_notes()
    }

    /// Puts the next note of a take that is ready into its clip. Returns why the clip has no
    /// room for it, or `None` if no note is ready.
    pub(crate) fn store_recorded(&mut self) -> Option<Result<(), HistoryError>> {
        let stored = self
            .history
            .store_recorded(&mut self.song, &mut self.sequencer);
        if stored == Some(Ok(())) {
            self.is_unsaved = true;
            self.changes = self.changes.wrapping_add(1);
        }
        stored
    }

    fn set(&mut self, setting: Setting, command: Option<Command>) -> Result<(), HistoryError> {
        let is_new = match command {
            Some(Command::Tempo(tempo)) => tempo != self.tempo(),
            Some(Command::Mode(key, mode)) => (key, mode) != self.mode(),
            Some(Command::RecordSettings(settings)) => settings != self.record_settings(),
            _ => false,
        };
        if let Some(command) = command.filter(|_| is_new) {
            self.record(
                UndoKey::Setting(setting),
                Settings::of(&self.sequencer).to_bytes(setting),
            )?;
            self.sequencer.command(command);
        }
        Ok(())
    }

    /// Returns the key and the mode that play.
    pub(crate) const fn mode(&self) -> (Root, Mode) {
        self.sequencer.mode()
    }

    /// Returns the seed of all random values.
    pub(crate) const fn seed(&self) -> u32 {
        self.song.seed()
    }

    /// Turns a value of the delay or the reverb by a number of detents.
    pub(crate) fn turn_send(&mut self, number: u8, detents: i8) -> Result<(), HistoryError> {
        let Some((parameter, old)) = self.effects.send(number) else {
            return Ok(());
        };
        let mut effects = self.effects;
        effects.set_send(number, sound::turned(&parameter, old, detents));
        self.change_effects(&effects, &[EffectPart::Sends], None)
    }

    /// Takes other effects, which differ from the present ones only in `parts`, and takes back every
    /// connection to the module in `replaced`. If the undo has no room for all of this, nothing
    /// changes.
    fn change_effects(
        &mut self,
        effects: &Effects,
        parts: &[EffectPart],
        replaced: Option<(TrackIndex, Place)>,
    ) -> Result<(), HistoryError> {
        let old = &self.effects;
        let values = parts.iter().filter_map(|part| {
            let value = old.part(*part);
            (value != effects.part(*part)).then(|| UndoKey::Effect(*part).entry(value))
        });
        let modulation = &self.modulation;
        let connections = replaced.into_iter().flat_map(|(track, place)| {
            let assignments = modulation.track(track).on(place);
            assignments.map(move |(index, assignment)| {
                UndoKey::Modulation(track, Part::Assignment(index)).entry(assignment.to_bytes())
            })
        });
        let has_connections = connections.clone().next().is_some();
        let entries = values.chain(connections);
        if entries.clone().next().is_none() {
            return Ok(());
        }
        self.history.record_all(&self.song, entries)?;
        self.count_change();
        self.effects = *effects;
        if let Some((track, place)) = replaced.filter(|_| has_connections) {
            self.modulation.remove(track, place);
            self.count_modulation_change(track);
        }
        Ok(())
    }

    /// Returns the value with this number in the sound of a track, and what describes it. The
    /// values of a sampler are those of its chops.
    pub(crate) fn value(&self, track: TrackIndex, number: u8) -> Option<(Descriptor, Norm)> {
        if Self::kind(track) == TrackKind::Sampler {
            chop::value(&self.chops, ChopValue::from_number(number))
        } else {
            self.sounds.get(track, number)
        }
    }

    /// Turns a value of the sound of a track by a number of detents.
    pub(crate) fn turn_sound(
        &mut self,
        track: TrackIndex,
        number: u8,
        detents: i8,
    ) -> Result<(), HistoryError> {
        let Some((parameter, old)) = self.value(track, number) else {
            return Ok(());
        };
        let new = sound::turned(&parameter, old, detents);
        if new == old {
            return Ok(());
        }
        let part = Some(track)
            .filter(|track| Self::kind(*track) == TrackKind::Drums)
            .and_then(|_| SoundPart::of_value(number));
        if let Some((hit, part)) = part {
            let old = part_to_bytes(self.sounds.kit().part((hit, part)));
            self.record(UndoKey::Hit(track, hit, part), old)?;
        } else {
            self.record(UndoKey::Sound(track, number), to_bytes(old))?;
        }
        replace_value((&mut self.chops, &mut self.sounds), track, number, new);
        Ok(())
    }

    /// Gives a hit of a drum track another sound with its own values. The level, the position,
    /// and the choke group stay. Returns whether the sound is another one.
    pub(crate) fn choose_sound(
        &mut self,
        track: TrackIndex,
        hit: HitIndex,
        choose: impl FnOnce((HitType, HitEngine)) -> Option<u8>,
    ) -> Result<bool, HistoryError> {
        let present = self.sounds.kit().choice(hit);
        let Some(entry) = choose(present) else {
            return Ok(false);
        };
        if choice_of(entry) == Some(present) {
            return Ok(false);
        }
        for part in SoundPart::ALL {
            let old = part_to_bytes(self.sounds.kit().part((hit, part)));
            self.record(UndoKey::Hit(track, hit, part), old)?;
        }
        for part in SoundPart::ALL {
            let values = self.sounds.kit().start_values((hit, part), entry);
            self.sounds.kit_mut().replace_part((hit, part), values);
        }
        Ok(true)
    }

    /// Returns whether the song plays a clip of a track that holds a note with this number.
    pub(crate) fn plays(&self, track: TrackIndex, number: u8) -> bool {
        let has_note = |clip: ClipId| {
            let mut notes = self.clip(clip).notes();
            notes.any(|note| notes::number(note).map(NoteNumber::number) == Some(number))
        };
        self.is_running()
            && ClipIndex::all()
                .map(|clip| ClipId::new(track, clip))
                .any(|clip| self.position(clip).is_some() && has_note(clip))
    }

    /// Sets the recordings from which the sampler can play chops, and cuts the first one
    /// into eighths.
    ///
    /// The caller does this once for each session, before the first picture.
    pub fn set_breaks(&mut self, breaks: &'static [Recording<'static>]) {
        self.breaks = Some(breaks);
        self.history.clear();
        self.changes = self.changes.wrapping_add(1);
        self.cut_first_break();
    }

    fn cut_first_break(&mut self) {
        self.chops = Chops::new();
        if let Some(first) = self.breaks().first() {
            let divided = self.chops.divide(0, first, ChopLength::Eighth);
            debug_assert!(divided.is_ok(), "a break has eighths that are long enough");
            for number in (0..=u8::MAX).take(Chops::COUNT) {
                let chop = self.chops.get(number);
                let chop = chop.map(|chop| chop::with_speed(chop, ChopSpeed::Tempo));
                let set = self.chops.set(number, chop);
                debug_assert!(set.is_ok(), "the number is that of a chop");
            }
        }
    }

    /// Puts one bar of the breaks on each of the first 11 places, the quarters of the first
    /// bar on the next 4, and its first half on the last one, each with this speed. Returns `false`
    /// and changes nothing if the breaks have another number of bars.
    pub(crate) fn place_bars(&mut self, speed: ChopSpeed) -> bool {
        const BARS: usize = 11;
        let part = |recording: u8, samples: u32, (first, end, count): (u32, u32, u32)| {
            Chop::new(recording, samples / count * first, samples / count * end)
        };
        let breaks = self.breaks();
        let bars = (0..).zip(breaks).flat_map(|(recording, of)| {
            let count = u32::from(of.bars());
            (0..count).map(move |bar| part(recording, of.samples(), (bar, bar + 1, count)))
        });
        let Some(first) = breaks.first().filter(|_| bars.clone().count() == BARS) else {
            return false;
        };
        let quarters = 4 * u32::from(first.bars());
        let parts = [(0, 1), (1, 2), (2, 3), (3, 4), (0, 2)];
        let parts = parts.map(|(start, end)| part(0, first.samples(), (start, end, quarters)));
        let mut chops = Chops::new();
        for (number, chop) in (0..).zip(bars.chain(parts)) {
            let set = chop.and_then(|chop| chops.set(number, Some(chop::with_speed(chop, speed))));
            debug_assert!(set.is_ok(), "a quarter of a bar is long enough");
        }
        self.chops = chops;
        self.history.clear();
        self.changes = self.changes.wrapping_add(1);
        self.is_unsaved = true;
        true
    }

    /// Returns the commands that give a sequencer the tempo, the key and the mode, the time for
    /// which launches wait, and the settings of a recording.
    #[must_use]
    pub fn settings(&self) -> [Command; 4] {
        let status = self.status(NO_SOUND);
        let (key, mode) = self.sequencer.mode();
        [
            Command::Tempo(status.tempo()),
            Command::Mode(key, mode),
            Command::Quantization(status.quantization()),
            Command::RecordSettings(status.record_settings()),
        ]
    }

    /// Writes the project to `content`. Its temporary values leave the stack before the
    /// caller goes on.
    #[inline(never)]
    pub(crate) fn copy_to(&self, content: &mut Content) {
        content.song.clone_from(&self.song);
        content.mixer = self.mixer.without_throws();
        content.chops.clone_from(&self.chops);
        content.sounds.clone_from(&self.sounds);
        content.modulation.copy_from(&self.modulation);
        content.effects = self.effects;
        content.settings = self.settings();
    }

    /// Stops playback and replaces the project, by an empty one if there is no content.
    /// The breaks stay. Its temporary values leave the stack before the caller goes on.
    #[inline(never)]
    pub(crate) fn open(&mut self, content: Option<&Content>) {
        self.sequencer.reset();
        self.history.clear();
        let settings = if let Some(content) = content {
            self.song.clone_from(&content.song);
            self.mixer = content.mixer;
            self.chops.clone_from(&content.chops);
            self.sounds.clone_from(&content.sounds);
            self.modulation.copy_from(&content.modulation);
            self.effects = content.effects;
            content.settings
        } else {
            self.clear_project();
            NEW_SETTINGS
        };
        self.finish_opening(settings);
    }

    /// Returns whether the project differs from what was saved or opened last. An undo
    /// counts as another change, and so does a recorded note that the song does not have yet.
    pub(crate) fn is_unsaved(&self) -> bool {
        self.is_unsaved || self.sequencer.has_recorded_notes()
    }

    /// Takes the present state as the saved one, of which no change is lost.
    pub const fn set_saved(&mut self) {
        self.is_unsaved = false;
    }

    /// Lets SAVE save the present state although it has not changed.
    pub(crate) const fn set_unsaved(&mut self) {
        self.is_unsaved = true;
    }

    pub(crate) const fn breaks(&self) -> &'static [Recording<'static>] {
        match self.breaks {
            Some(breaks) => breaks,
            None => &[],
        }
    }

    pub(crate) fn set_chop(&mut self, number: u8, chop: Chop) -> Result<(), HistoryError> {
        if let Some(old) = self.chops.get(number) {
            self.record(UndoKey::Chop(number), chop::to_bytes(old))?;
        }
        let set = self.chops.set(number, Some(chop));
        debug_assert!(set.is_ok(), "the interface shows only chops that exist");
        Ok(())
    }

    /// Changes the song as a part of the present step of the undo.
    pub(crate) fn change(&mut self, edit: &Edit) -> Result<(), HistoryError> {
        self.changes = self.changes.wrapping_add(1);
        self.history.apply(&mut self.song, edit)?;
        self.is_unsaved = true;
        Ok(())
    }

    /// Lets the next change begin another step of the undo.
    pub(crate) fn end_step(&mut self) {
        self.history.end_step(&self.song);
    }

    /// Returns whether an undo, or a redo, has a step to go to.
    pub(crate) fn can_go_back(&self, is_redo: bool) -> bool {
        if is_redo {
            self.history.can_redo(&self.song)
        } else {
            self.history.can_undo(&self.song) || self.sequencer.has_recorded_notes()
        }
    }

    /// Takes back the last step, or does the last one again that was taken back. Returns what it
    /// changed, or `None` if there is none.
    pub(crate) fn go_back(&mut self, is_redo: bool) -> Option<Changed> {
        self.changes = self.changes.wrapping_add(1);
        let Self {
            history,
            song,
            chops,
            sounds,
            effects,
            modulation,
            sequencer,
            restored,
            ..
        } = self;
        *restored = None;
        let mut parts = Parts {
            chops,
            sounds,
            effects,
            modulation,
            settings: Settings::of(sequencer),
            restored,
        };
        let changed = if is_redo {
            history.redo(song, |other| parts.exchange(other))
        } else {
            history.undo_recorded(song, sequencer, |other| parts.exchange(other))
        };
        parts.settings.restore(sequencer);
        self.count_modulation_changes();
        self.is_unsaved |= changed.is_some();
        changed
    }

    /// Returns the number of the first value of a drum hit that the last undo or redo changed.
    pub(crate) const fn restored_value(&self) -> Option<u8> {
        self.restored
    }

    /// Reports the loudest sample of a track in a block, of which 1.0 is full
    /// scale. The meter of the track falls slowly afterwards, and the water of the overview
    /// comes to rest.
    ///
    /// Both fall a little with each call. They are made for a call after every 256 frames.
    pub fn set_peak(&mut self, track: TrackIndex, peak: f32) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the product lies between 0 and 128"
        )]
        let steps = (peak.clamp(0.0, 1.0) * f32::from(FULL)) as u8;
        if let Some(shown) = self.peaks.get_mut(usize::from(track.number())) {
            *shown = shown.saturating_sub(1).max(steps);
        }
        if let Some(loudness) = self.loudness.get_mut(usize::from(track.number())) {
            *loudness = loudness.saturating_sub(1 + *loudness / 32).max(steps);
        }
    }

    /// Returns the song.
    #[must_use]
    pub const fn song(&self) -> &Song {
        &self.song
    }

    /// Lends the song and its sequencer to a caller that plays without the interface.
    pub const fn split(&mut self) -> (&Song, &mut Sequencer) {
        (&self.song, &mut self.sequencer)
    }

    /// Returns whether the song plays.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.sequencer.is_running()
    }

    /// Returns the tempo of the song. The function is safe to call in the audio path.
    #[must_use]
    pub const fn tempo(&self) -> Tempo {
        self.sequencer.tempo()
    }

    /// Returns what plays and what waits. `patches` holds the sound of each track, as
    /// for [`next_block`](Self::next_block).
    #[must_use]
    pub fn status<'a>(&self, patches: impl IntoIterator<Item = &'a Patch>) -> Status {
        self.sequencer.status(patches)
    }

    /// Returns the place in a clip that plays, or `None` while another clip of its
    /// track plays, or none.
    pub(crate) fn position(&self, clip: ClipId) -> Option<ClipPosition> {
        self.is_playing(clip)
            .then(|| self.sequencer.position(clip.track()))
            .flatten()
    }

    fn is_playing(&self, clip: ClipId) -> bool {
        self.sequencer.clip(clip.track()) == Some(clip.clip())
    }

    /// Returns the present pass of a clip in its group of 4, counted from 0, or `None` while it
    /// does not play.
    pub(crate) fn pass(&self, clip: ClipId) -> Option<u8> {
        self.is_playing(clip)
            .then(|| self.sequencer.pass(clip.track()))
            .flatten()
    }

    /// Returns whether a note of a clip plays in the present pass.
    pub(crate) fn plays_note(&self, clip: ClipId, note: Note) -> bool {
        self.sequencer.plays(&self.song, clip, note)
    }

    /// Changes the tempo, a launch, or another part of the playback.
    pub fn command(&mut self, command: Command) {
        self.sequencer.command(command);
    }

    /// Changes the song without a way back, which empties the undo.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which leaves the song as it was.
    pub fn edit(&mut self, edit: &Edit) -> Result<(), EditError> {
        self.changes = self.changes.wrapping_add(1);
        self.song.apply(edit)?;
        self.is_unsaved = true;
        Ok(())
    }

    pub(crate) fn kind(track: TrackIndex) -> TrackKind {
        let kind = Self::KINDS.get(usize::from(track.number()));
        kind.copied().unwrap_or(TrackKind::Synthesizer)
    }

    pub(crate) fn clip(&self, clip: ClipId) -> ClipView<'_> {
        self.song.clip(clip)
    }

    pub(crate) fn has_notes(&self, clip: ClipId) -> bool {
        self.clip(clip).notes().next().is_some()
    }

    /// Returns what waits on a track, which can also be the end of its clip.
    pub(crate) fn waiting_launch(&self, track: TrackIndex) -> Launch {
        self.sequencer.waiting(track)
    }

    /// Returns the clip that the next start would play.
    pub(crate) fn chosen(&self, track: TrackIndex) -> Option<ClipIndex> {
        match self.waiting_launch(track) {
            Launch::Start(clip) => Some(clip),
            Launch::Stop => None,
            Launch::Keep => self.sequencer.clip(track),
        }
    }

    /// Returns whether the flash of a clip that plays is on, which is the first half of
    /// each beat.
    pub(crate) fn is_beat_on(&self, clip: ClipId, position: ClipPosition) -> bool {
        let all = u32::from(self.clip(clip).settings().pulses());
        let (progress, whole) = (position.progress().steps(), Norm::ONE.steps());
        let pulses = u32::from(progress) * all + u32::from(whole) / 2;
        let pulses = pulses.checked_div(whole.into()).unwrap_or_default();
        let beat = u32::from(PULSES_PER_QUARTER);
        pulses % beat < beat / 2
    }

    /// Returns the pulses since the last beat, or `None` while the song is stopped.
    pub(crate) const fn beat(&self) -> Option<u16> {
        if self.is_running() {
            Some(self.sequencer.time().pulse())
        } else {
            None
        }
    }

    /// Returns a number that changes with each change of the song or of the mixer.
    pub(crate) const fn changes(&self) -> u32 {
        self.changes
    }

    /// Changes the channel of a track. A throw is not a part of the project.
    pub(crate) fn change_strip(&mut self, track: TrackIndex, change: impl FnOnce(&mut Strip)) {
        self.changes = self.changes.wrapping_add(1);
        if let Some(strip) = self.mixer.strip_mut(track) {
            let before = strip.without_throws();
            change(strip);
            self.is_unsaved |= strip.without_throws() != before;
        }
    }

    pub(crate) fn peak(&self, track: TrackIndex) -> u8 {
        let peak = self.peaks.get(usize::from(track.number()));
        peak.copied().unwrap_or_default()
    }

    /// Returns how loud the loudest track is, from 0 to 128. After a hit, it falls by half in
    /// about 0.1 s, if the peaks come after every 256 frames.
    pub(crate) fn loudness(&self) -> u8 {
        self.loudness.into_iter().max().unwrap_or(0)
    }

    /// Starts a note at full level that ends when the key goes up. A full inbox ends the notes of
    /// the track instead, so that none can hang.
    pub(crate) fn play(&mut self, track: TrackIndex, key: Key, number: NoteNumber) {
        let source = NoteSource::Key(key.number());
        let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
        let arrival = Frames::new(self.block_start);
        if self.sequencer.note_on(track, note, arrival).is_err() {
            self.sequencer.release_all(track);
        }
    }

    pub(crate) fn end(&mut self, track: TrackIndex, key: Key) {
        let source = NoteSource::Key(key.number());
        let arrival = Frames::new(self.block_start);
        if self.sequencer.note_off(source, arrival).is_err() {
            self.sequencer.release_all(track);
        }
    }
}

/// What a key of the undo names beside the song.
///
/// No two keys name the same value, because the entries of a step come back in no particular
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UndoKey {
    Chop(u8),
    /// The value with this number in the sound of a track, if it is in no [`SoundPart`].
    Sound(TrackIndex, u8),
    /// A part of what the sound of a hit of a drum track sets.
    Hit(TrackIndex, HitIndex, SoundPart),
    Effect(EffectPart),
    Setting(Setting),
    /// A part of the modulators of a track.
    Modulation(TrackIndex, Part),
}

/// A setting of the project that the song does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Setting {
    Tempo,
    /// The key and the mode.
    Mode,
    /// The settings of a recording.
    Recording,
}

/// The first half of the keys of what belongs to the chops, to the sound of the first track, to
/// its insert effects, to the delay and the reverb, to the settings, and to the modulators of the first
/// track.
const CHOP_KEYS: u8 = 0;
const SOUND_KEYS: u8 = 1;
const INSERT_KEYS: u8 = 5;
const SEND_KEYS: u8 = 9;
const SETTING_KEYS: u8 = 10;
const MODULATION_KEYS: u8 = 128;

/// The first key of the hits among those of a drum kit, whose sound has fewer values, and the
/// number of keys of each hit. The values of the chops of a sampler use these keys too.
const FIRST_HIT: u8 = 128;
const HIT_KEYS: u8 = 2;

/// The keys of an insert slot: one for its kind, and one for each third of its values.
const SLOT_KEYS: u8 = 4;

impl UndoKey {
    fn entry(self, value: [u8; OTHER_BYTES]) -> Other {
        let key = match self {
            Self::Chop(number) => [CHOP_KEYS, number],
            Self::Sound(track, number) => [SOUND_KEYS + track.number(), number],
            Self::Hit(track, hit, part) => {
                let second = u8::from(part == SoundPart::Second);
                [
                    SOUND_KEYS + track.number(),
                    FIRST_HIT + hit.number() * HIT_KEYS + second,
                ]
            }
            Self::Effect(EffectPart::Kind(track, slot)) => {
                [INSERT_KEYS + track.number(), slot.number() * SLOT_KEYS]
            }
            Self::Effect(EffectPart::Values(track, slot, third)) => [
                INSERT_KEYS + track.number(),
                slot.number() * SLOT_KEYS + 1 + third as u8,
            ],
            Self::Effect(EffectPart::Sends) => [SEND_KEYS, 0],
            Self::Setting(Setting::Tempo) => [SETTING_KEYS, 0],
            Self::Setting(Setting::Mode) => [SETTING_KEYS, 1],
            Self::Setting(Setting::Recording) => [SETTING_KEYS, 2],
            Self::Modulation(track, part) => {
                let [first, second] = part.to_bytes();
                [
                    MODULATION_KEYS + track.number() * Part::CODES + first,
                    second,
                ]
            }
        };
        Other::new(u16::from_be_bytes(key), value)
    }

    pub(crate) fn from_number(key: u16) -> Option<Self> {
        let [group, number] = key.to_be_bytes();
        Some(match group {
            CHOP_KEYS => Self::Chop(number),
            SOUND_KEYS..INSERT_KEYS => {
                let track = TrackIndex::new(group - SOUND_KEYS).ok()?;
                let is_kit = Session::kind(track) == TrackKind::Drums;
                match number.checked_sub(FIRST_HIT).filter(|_| is_kit) {
                    None => Self::Sound(track, number),
                    Some(number) => {
                        let part = SoundPart::ALL.get(usize::from(number % HIT_KEYS))?;
                        Self::Hit(track, HitIndex::new(number / HIT_KEYS)?, *part)
                    }
                }
            }
            INSERT_KEYS..SEND_KEYS => {
                let track = TrackIndex::new(group - INSERT_KEYS).ok()?;
                let slot = InsertIndex::new(number / SLOT_KEYS).ok()?;
                Self::Effect(match number % SLOT_KEYS {
                    0 => EffectPart::Kind(track, slot),
                    1 => EffectPart::Values(track, slot, Third::First),
                    2 => EffectPart::Values(track, slot, Third::Second),
                    _ => EffectPart::Values(track, slot, Third::Last),
                })
            }
            SEND_KEYS => Self::Effect(EffectPart::Sends),
            SETTING_KEYS => Self::Setting(match number {
                0 => Setting::Tempo,
                1 => Setting::Mode,
                2 => Setting::Recording,
                _ => return None,
            }),
            MODULATION_KEYS.. => {
                let code = group - MODULATION_KEYS;
                let track = TrackIndex::new(code / Part::CODES).ok()?;
                Self::Modulation(track, Part::from_bytes([code % Part::CODES, number])?)
            }
            _ => return None,
        })
    }
}

/// The settings of the sequencer that the undo restores.
#[derive(Clone, Copy, Debug)]
struct Settings {
    tempo: Tempo,
    mode: (Root, Mode),
    recording: RecordSettings,
}

impl Settings {
    const fn of(sequencer: &Sequencer) -> Self {
        Self {
            tempo: sequencer.tempo(),
            mode: sequencer.mode(),
            recording: sequencer.record_settings(),
        }
    }

    fn restore(self, sequencer: &mut Sequencer) {
        sequencer.command(Command::Tempo(self.tempo));
        sequencer.command(Command::Mode(self.mode.0, self.mode.1));
        sequencer.command(Command::RecordSettings(self.recording));
    }

    fn to_bytes(self, setting: Setting) -> [u8; OTHER_BYTES] {
        let mut bytes = [0; OTHER_BYTES];
        [bytes[0], bytes[1], bytes[2]] = match setting {
            Setting::Tempo => {
                let [low, high] = self.tempo.hundredths().to_le_bytes();
                [low, high, 0]
            }
            Setting::Mode => [self.mode.0.semitones(), self.mode.1 as u8, 0],
            Setting::Recording => [self.recording.to_bits(), 0, 0],
        };
        bytes
    }

    /// Takes an old value, and returns the present one.
    fn exchange(&mut self, setting: Setting, bytes: [u8; OTHER_BYTES]) -> [u8; OTHER_BYTES] {
        let present = self.to_bytes(setting);
        let [first, second, ..] = bytes;
        match setting {
            Setting::Tempo => {
                let tempo = Tempo::new(u16::from_le_bytes([first, second]));
                self.tempo = tempo.unwrap_or(self.tempo);
            }
            Setting::Mode => {
                let mode = Mode::ALL.get(usize::from(second)).copied();
                self.mode = Root::new(first).ok().zip(mode).unwrap_or(self.mode);
            }
            Setting::Recording => {
                self.recording = RecordSettings::from_bits(first).unwrap_or(self.recording);
            }
        }
        debug_assert_eq!(
            self.to_bytes(setting),
            bytes,
            "the undo keeps only what existed"
        );
        present
    }
}

fn to_bytes(value: Norm) -> [u8; OTHER_BYTES] {
    bytes_of(value.steps().to_le_bytes())
}

fn part_to_bytes(values: [Norm; PART_VALUES]) -> [u8; OTHER_BYTES] {
    let mut bytes = [0; OTHER_BYTES];
    for (bytes, value) in bytes.as_chunks_mut().0.iter_mut().zip(values) {
        *bytes = value.steps().to_le_bytes();
    }
    bytes
}

fn part_from_bytes(bytes: [u8; OTHER_BYTES]) -> [Norm; PART_VALUES] {
    let mut steps = bytes.as_chunks().0.iter();
    [(); PART_VALUES].map(|()| {
        let steps = steps.next().copied().unwrap_or_default();
        Norm::saturating(u16::from_le_bytes(steps))
    })
}

/// Replaces the value with this number in the sound of a track, and returns the old one.
fn replace_value(
    (chops, sounds): (&mut Chops, &mut Sounds),
    track: TrackIndex,
    number: u8,
    value: Norm,
) -> Option<Norm> {
    if Session::kind(track) == TrackKind::Sampler {
        chop::replace(chops, ChopValue::from_number(number), value)
    } else {
        sounds.replace(track, number, value)
    }
}

/// What the undo restores beside the song.
struct Parts<'a> {
    chops: &'a mut Chops,
    sounds: &'a mut Sounds,
    effects: &'a mut Effects,
    modulation: &'a mut Modulation,
    settings: Settings,
    /// The first value of a drum hit that a step has changed.
    restored: &'a mut Option<u8>,
}

impl Parts<'_> {
    /// Puts back what the undo kept, and returns what it replaces.
    fn exchange(&mut self, other: Other) -> [u8; OTHER_BYTES] {
        let old = match UndoKey::from_number(other.key()) {
            Some(UndoKey::Chop(number)) => {
                let present = self.chops.get(number);
                let old = chop::from_bytes(other.value());
                let old = old.zip(present);
                let old = old.map(|(old, present)| old.with_settings(present.settings()));
                let set = self.chops.set(number, old);
                present.map(chop::to_bytes).filter(|_| set.is_ok())
            }
            Some(UndoKey::Sound(track, number)) => {
                let [low, high, ..] = other.value();
                let value = Norm::saturating(u16::from_le_bytes([low, high]));
                replace_value((self.chops, self.sounds), track, number, value).map(to_bytes)
            }
            Some(UndoKey::Hit(_, hit, part)) => {
                let values = part_from_bytes(other.value());
                let old = self.sounds.kit_mut().replace_part((hit, part), values);
                *self.restored = self
                    .restored
                    .or_else(|| part.first_change(hit, old, values));
                Some(part_to_bytes(old))
            }
            Some(UndoKey::Modulation(track, part)) => {
                self.modulation.exchange((track, part), other.value())
            }
            Some(UndoKey::Setting(setting)) => Some(self.settings.exchange(setting, other.value())),
            Some(UndoKey::Effect(part)) => Some(self.effects.exchange(part, other.value())),
            None => None,
        };
        debug_assert!(old.is_some(), "the undo keeps only what existed");
        old.unwrap_or(other.value())
    }
}

#[cfg(test)]
mod tests {
    use vave_mod::{InsertIndex, MacroIndex, ModulatorKind, SlotIndex, Source};
    use vave_seq::{Key as Root, Mode, RecordSettings, Tempo, TrackIndex};

    use super::{Chops, Effects, Modulation, Session, Sounds};
    use crate::{
        effects::{Effect, EffectKind},
        modulators::Destination,
        sound::{HitIndex, with_engine, with_type},
    };

    fn change(session: &mut Session, [what, number, value, detents]: [u8; 4]) {
        let detents = detents.cast_signed() / 8;
        let [track, slot] = [number % 4, number / 4 % 4];
        let track = TrackIndex::new(track).unwrap();
        let of_modulator = SlotIndex::new(slot).unwrap();
        let of_macro = MacroIndex::new(slot).unwrap();
        let slot = InsertIndex::new(slot % 3).unwrap();
        let [drums, sampler, .., synthesizer] =
            [0, 1, 2, 3].map(|track| TrackIndex::new(track).unwrap());
        let hit = HitIndex::new(number % 2).unwrap();
        let sources = [
            Source::Slot(of_modulator),
            Source::Macro(of_macro),
            Source::KeyTracking,
        ];
        let source = sources[usize::from(what / 16 % 3)];
        match what % 13 {
            0 | 1 => session.turn_sound(drums, value % 32, detents),
            2 => session
                .choose_sound(drums, hit, |present| with_engine(present, detents))
                .map(|_| ()),
            3 => session
                .choose_sound(drums, hit, |present| with_type(present, detents))
                .map(|_| ()),
            4 => session.turn_sound(synthesizer, value, detents),
            5 => {
                let kind = EffectKind::ALL.get(usize::from(value % 8)).copied();
                session.set_effect(track, slot, Effect::new(kind))
            }
            6 => session.turn_send(value % 6, detents),
            7 => {
                let kind = ModulatorKind::ALL[usize::from(value) % ModulatorKind::ALL.len()];
                session.set_modulator_kind(track, of_modulator, kind)
            }
            8 => session.turn_sound(sampler, value, detents),
            9 => session.turn_tempo(detents),
            10 => match number % 4 {
                3 => session.turn_recording(value % 3, detents),
                0 => session.turn_key(detents),
                1 => session.turn_mode(detents),
                _ => session.turn_seed(detents),
            },
            11 => session.turn_macro(track, of_macro, detents).map(|_| ()),
            _ => session
                .turn_assignment(
                    track,
                    source,
                    (Destination::of_instrument(value % 40), None),
                    detents,
                )
                .map(|_| ()),
        }
        .unwrap();
    }

    type Values = (Tempo, (Root, Mode), RecordSettings, u32);

    fn state(session: &Session) -> (Sounds, Chops, Effects, Modulation, Values) {
        (
            session.sounds.clone(),
            session.chops.clone(),
            session.effects,
            session.modulation.clone(),
            (
                session.tempo(),
                session.mode(),
                session.record_settings(),
                session.seed(),
            ),
        )
    }

    #[test]
    fn a_step_comes_back_whole_whatever_it_holds() {
        let mut random = 1_u32;
        for _ in 0..300 {
            let mut session = Session::new();
            let mut states = [(); 4].map(|()| state(&session));
            for next in states.iter_mut().skip(1) {
                for _ in 0..12 {
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let mixed = random ^ (random >> 16);
                    change(&mut session, mixed.wrapping_mul(0x9E37_79B1).to_be_bytes());
                }
                session.end_step();
                *next = state(&session);
            }
            for expected in states.iter().rev().skip(1) {
                session.go_back(false);
                assert!(state(&session) == *expected, "undo");
            }
            for expected in states.iter().skip(1) {
                session.go_back(true);
                assert!(state(&session) == *expected, "redo");
            }
        }
    }
}
