mod live;
mod modulation;
mod parts;

pub use parts::SessionParts;

use vave_engine::{
    Recording,
    chops::{Chop, ChopLength, Chops},
    kit::{HitEngine, HitType, choice_of},
};
use vave_mod::{Descriptor, InsertIndex, ModulatorPosition, Norm, Patch, Place, SLOTS};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Changed, ClipId, ClipIndex, ClipPosition, ClipView, Command, Edit,
    EditError, Frames, History, HistoryError, Key as MusicalKey, Launch, LaunchQuantization, Level,
    LiveNote, Mode, NoteNumber, NoteSource, OTHER_BYTES, Other, PULSES_PER_QUARTER, Pitch,
    Sequencer, Song, Status, TRACKS, Tempo, TrackIndex,
};

use crate::{
    Effects, Key, Mixer, Modulation, Sounds, Strip,
    chop::{self, ChopValue},
    effects::{Effect, EffectPart, Third},
    live::Live,
    mixer::FULL,
    modulators::Part,
    notes,
    sound::{self, HitIndex, PART_VALUES, SoundPart},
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

/// What a project keeps of a [`Session`]. No screen changes its key and mode yet, so
/// these are not a part of it.
#[derive(Clone, Debug)]
pub(crate) struct Content {
    pub(crate) song: Song,
    mixer: Mixer,
    chops: Chops,
    sounds: Sounds,
    modulation: Modulation,
    effects: Effects,
    playback: Playback,
}

/// How a project plays.
#[derive(Clone, Copy, Debug)]
struct Playback {
    tempo: Tempo,
    mode: (MusicalKey, Mode),
    quantization: LaunchQuantization,
}

impl Playback {
    /// The settings of a new sequencer.
    const START: Self = Self {
        tempo: Tempo::DEFAULT,
        mode: (MusicalKey::C, Mode::Chromatic),
        quantization: LaunchQuantization::Bar,
    };
}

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
            playback: Playback::START,
        }
    }
}

/// An open project: its song, the sequencer that plays it, and its mixer.
#[derive(Clone, Debug)]
pub struct Session {
    song: Song,
    history: History,
    sequencer: Sequencer,
    /// The key and the mode of the project. A scene can change those of the sequencer.
    mode: (MusicalKey, Mode),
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
            mode: Playback::START.mode,
            mixer: Mixer::START,
            breaks: None,
            chops: Chops::new(),
            sounds: Sounds::new(),
            modulation: Modulation::new(),
            modulation_changes: [0; TRACKS],
            modulator_positions: [[None; SLOTS]; TRACKS],
            live: Live::new(),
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
            mode,
            mixer,
            breaks,
            chops,
            sounds,
            modulation,
            modulation_changes,
            modulator_positions,
            live,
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
        *mode = Playback::START.mode;
        *mixer = Mixer::START;
        *breaks = None;
        *chops = Chops::new();
        sounds.clone_from(const { &Sounds::new() });
        modulation.copy_from(const { &Modulation::new() });
        *modulation_changes = [0; TRACKS];
        *modulator_positions = [[None; SLOTS]; TRACKS];
        live.start_anew();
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
                let chop = self.chops.get(number).map(chop::in_time);
                let set = self.chops.set(number, chop);
                debug_assert!(set.is_ok(), "the number is that of a chop");
            }
        }
    }

    /// Puts one bar of the breaks on each of the first 11 places, the quarters of the first
    /// bar on the next 4, and its first half on the last one. Returns `false` and changes
    /// nothing if the breaks have another number of bars.
    pub(crate) fn place_bars(&mut self) -> bool {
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
            let set = chop.and_then(|chop| chops.set(number, Some(chop::in_time(chop))));
            debug_assert!(set.is_ok(), "a quarter of a bar is long enough");
        }
        self.chops = chops;
        self.history.clear();
        self.changes = self.changes.wrapping_add(1);
        self.is_unsaved = true;
        true
    }

    /// Writes the project to `content`. Its temporary values leave the stack before the
    /// caller goes on.
    #[inline(never)]
    pub(crate) fn copy_to(&self, content: &mut Content) {
        let status = self.status(NO_SOUND);
        content.song.clone_from(&self.song);
        content.mixer = self.mixer.without_throws();
        content.chops.clone_from(&self.chops);
        content.sounds.clone_from(&self.sounds);
        content.modulation.copy_from(&self.modulation);
        content.effects = self.effects;
        content.playback = Playback {
            tempo: status.tempo(),
            mode: self.mode,
            quantization: status.quantization(),
        };
    }

    /// Stops playback and replaces the project, by an empty one if there is no content.
    /// The breaks stay. Its temporary values leave the stack before the caller goes on.
    #[inline(never)]
    pub(crate) fn open(&mut self, content: Option<&Content>) {
        self.sequencer.reset();
        self.history.clear();
        let playback = if let Some(content) = content {
            self.song.clone_from(&content.song);
            self.mixer = content.mixer;
            self.chops.clone_from(&content.chops);
            self.sounds.clone_from(&content.sounds);
            self.modulation.copy_from(&content.modulation);
            self.effects = content.effects;
            content.playback
        } else {
            self.clear_project();
            Playback::START
        };
        self.finish_opening(playback.commands());
    }

    /// Returns whether the project differs from what was saved or opened last. An undo
    /// counts as another change.
    pub(crate) const fn is_unsaved(&self) -> bool {
        self.is_unsaved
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
            self.history.can_undo(&self.song)
        }
    }

    /// Takes back the last step. Returns what it changed, or `None` if there is none.
    pub(crate) fn undo(&mut self) -> Option<Changed> {
        self.changes = self.changes.wrapping_add(1);
        let Self {
            history,
            song,
            chops,
            sounds,
            effects,
            modulation,
            restored,
            ..
        } = self;
        *restored = None;
        let changed = history.undo(song, |other| {
            exchange((chops, sounds, effects, modulation), other, restored)
        });
        self.count_modulation_changes();
        self.is_unsaved |= changed.is_some();
        changed
    }

    /// Does the last step again that was taken back.
    pub(crate) fn redo(&mut self) -> Option<Changed> {
        self.changes = self.changes.wrapping_add(1);
        let Self {
            history,
            song,
            chops,
            sounds,
            effects,
            modulation,
            restored,
            ..
        } = self;
        *restored = None;
        let changed = history.redo(song, |other| {
            exchange((chops, sounds, effects, modulation), other, restored)
        });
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
        let playing = self.sequencer.clip(clip.track());
        (playing == Some(clip.clip()))
            .then(|| self.sequencer.position(clip.track()))
            .flatten()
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
    /// A part of the modulators of a track.
    Modulation(TrackIndex, Part),
}

/// The first half of the keys of what belongs to the chops, to the sound of the first track, to
/// its insert effects, to the delay and the reverb, and to the modulators of the first track.
const CHOP_KEYS: u8 = 0;
const SOUND_KEYS: u8 = 1;
const INSERT_KEYS: u8 = 5;
const SEND_KEYS: u8 = 9;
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
            MODULATION_KEYS.. => {
                let code = group - MODULATION_KEYS;
                let track = TrackIndex::new(code / Part::CODES).ok()?;
                Self::Modulation(track, Part::from_bytes([code % Part::CODES, number])?)
            }
            _ => return None,
        })
    }
}

fn to_bytes(value: Norm) -> [u8; OTHER_BYTES] {
    let mut bytes = [0; OTHER_BYTES];
    [bytes[0], bytes[1]] = value.steps().to_le_bytes();
    bytes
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

/// Puts back what the undo kept, and returns what it replaces. `restored` keeps the first value
/// of a drum hit that this changes.
fn exchange(
    (chops, sounds, effects, modulation): (&mut Chops, &mut Sounds, &mut Effects, &mut Modulation),
    other: Other,
    restored: &mut Option<u8>,
) -> [u8; OTHER_BYTES] {
    let old = match UndoKey::from_number(other.key()) {
        Some(UndoKey::Chop(number)) => {
            let present = chops.get(number);
            let old = chop::from_bytes(other.value());
            let old = old.zip(present);
            let old = old.map(|(old, present)| old.with_settings(present.settings()));
            let set = chops.set(number, old);
            present.map(chop::to_bytes).filter(|_| set.is_ok())
        }
        Some(UndoKey::Sound(track, number)) => {
            let [low, high, ..] = other.value();
            let value = Norm::saturating(u16::from_le_bytes([low, high]));
            replace_value((chops, sounds), track, number, value).map(to_bytes)
        }
        Some(UndoKey::Hit(_, hit, part)) => {
            let values = part_from_bytes(other.value());
            let old = sounds.kit_mut().replace_part((hit, part), values);
            *restored = restored.or_else(|| part.first_change(hit, old, values));
            Some(part_to_bytes(old))
        }
        Some(UndoKey::Modulation(track, part)) => modulation.exchange((track, part), other.value()),
        Some(UndoKey::Effect(part)) => Some(effects.exchange(part, other.value())),
        None => None,
    };
    debug_assert!(old.is_some(), "the undo keeps only what existed");
    old.unwrap_or(other.value())
}

#[cfg(test)]
mod tests {
    use vave_mod::{InsertIndex, SlotIndex};
    use vave_seq::TrackIndex;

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
        let slot = InsertIndex::new(slot % 3).unwrap();
        let [drums, sampler, .., synthesizer] =
            [0, 1, 2, 3].map(|track| TrackIndex::new(track).unwrap());
        let hit = HitIndex::new(number % 2).unwrap();
        match what % 10 {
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
            7 => session
                .turn_modulator_kind(track, of_modulator, detents)
                .map(|_| ()),
            8 => session.turn_sound(sampler, value, detents),
            _ => session
                .turn_assignment(
                    track,
                    of_modulator,
                    (Destination::of_instrument(value % 40), None),
                    detents,
                )
                .map(|_| ()),
        }
        .unwrap();
    }

    fn state(session: &Session) -> (Sounds, Chops, Effects, Modulation) {
        (
            session.sounds.clone(),
            session.chops.clone(),
            session.effects,
            session.modulation.clone(),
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
                session.undo();
                assert!(state(&session) == *expected, "undo");
            }
            for expected in states.iter().skip(1) {
                session.redo();
                assert!(state(&session) == *expected, "redo");
            }
        }
    }
}
