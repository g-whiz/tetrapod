use vave_mod::Patch;

use crate::{
    BLOCK_FRAMES, BlockOutput, Click, ClipId, ClipIndex, ClipPosition, Clock, Frame, Frames,
    InboxFull, Key, Launch, LiveNote, Mode, Note, NoteSource, PULSES_PER_QUARTER, Scene,
    SceneIndex, Song, SongTime, TRACKS, Tempo, TickIndex, TrackIndex,
    live::{Action, Inbox},
    output::TrackOutput,
    playing::{Fill, Playing},
    recording::{RecordSettings, RecordStatus, Recorded, Recorder},
    status::{Status, TrackStatus},
    track::{Context, LaneRefresh, Pulse, Shared, Track, Waiting, WaitingMode},
};

/// The multiple of a time in the song for which a launch waits.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the choice, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaunchQuantization {
    /// A launch waits for nothing.
    Off,
    /// A sixteenth note.
    Sixteenth,
    /// A quarter note.
    Quarter,
    /// A bar, which has 4 quarter notes.
    Bar,
    /// Two bars.
    TwoBars,
    /// Four bars.
    FourBars,
}

impl LaunchQuantization {
    const fn pulses(self) -> u32 {
        const QUARTER: u32 = PULSES_PER_QUARTER as u32;
        match self {
            Self::Off => 1,
            Self::Sixteenth => QUARTER / 4,
            Self::Quarter => QUARTER,
            Self::Bar => 4 * QUARTER,
            Self::TwoBars => 8 * QUARTER,
            Self::FourBars => 16 * QUARTER,
        }
    }
}

/// What the song does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Transport {
    Stopped,
    /// The clicks before the song play, at times before its start.
    CountIn,
    Playing,
}

/// A command of the user, which takes effect at the start of the next block.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Plays the song from its beginning, together with every waiting launch.
    ///
    /// If the song does not play yet and a track records, a bar of clicks comes before
    /// it, unless the [`RecordSettings`] leave it out.
    Start,
    /// Stops playback and ends the notes of the clips. Notes that the user holds
    /// go on until a second stop. During a count-in, the song does not begin, and the
    /// take is over without a note.
    Stop,
    /// Sets the tempo.
    Tempo(Tempo),
    /// Sets the key and the mode of the project, until a scene sets others.
    Mode(Key, Mode),
    /// Presses the fill switch.
    PressFill,
    /// Releases the fill switch.
    ReleaseFill,
    /// Sets the time for which later launches wait.
    Quantization(LaunchQuantization),
    /// Starts or stops the clip of a track, in place of a launch that waits there.
    Launch(TrackIndex, Launch),
    /// Takes back the launch that waits on a track, if there is one.
    ///
    /// The track goes on as if nothing had been launched. A launch that this one
    /// had replaced does not come back. The key and the mode of a scene still
    /// wait.
    CancelLaunch(TrackIndex),
    /// Records the notes that the user plays on a track into the clip that it plays.
    ///
    /// Nothing is recorded while the song is stopped or the track plays no clip.
    /// The command begins a new take, also while another one runs, and ends the notes
    /// of the earlier one that the user still holds. A take is one step of the undo.
    Record(TrackIndex),
    /// Ends the recording. The notes that the user still holds are recorded until
    /// their release. During a count-in, it does the same as [`Stop`](Self::Stop).
    EndRecording,
    /// Sets how notes are recorded, also for the take that runs. A sequencer begins
    /// with [`RecordSettings::DEFAULT`].
    RecordSettings(RecordSettings),
    /// Launches what a scene holds for every track, and its key and mode. The
    /// index only names the scene in the [`Status`].
    Scene(SceneIndex, Scene),
    /// Takes back everything that waits from scenes: their launches, the key, and
    /// the mode.
    ///
    /// A launch that a track got by itself, in place of that of a scene, still
    /// waits.
    CancelScene,
}

/// Plays the clips of a [`Song`] and the notes of the user, block by block.
///
/// [`next_block`](Self::next_block) fills a [`BlockOutput`] with the events of
/// all tracks. Each note that starts there ends exactly once, with the same
/// identifier, in the same block or a later one.
///
/// Playback is stopped at first, and no track plays a clip. Everything except
/// [`new`](Self::new) allocates nothing, has a bounded cost, and is safe to call
/// in the audio path.
///
/// A note of a clip plays up to half a step before or after its step, by its
/// micro-timing. Each of its repeats is a note of its own in the output. The
/// repeats end with the note, for example when the same number starts again.
///
/// # Examples
///
/// ```
/// use vave_mod::Patch;
/// use vave_seq::{
///     BlockOutput, ClipId, ClipIndex, ClipStep, Command, Edit, Event, Launch, Note, NoteLength,
///     NoteNumber, Pitch, Sequencer, Song, TickIndex, TrackIndex,
/// };
///
/// let mut song = Song::new();
/// let (track, clip) = (TrackIndex::new(0)?, ClipIndex::new(0)?);
/// let kick = Pitch::Note(NoteNumber::new(36)?);
/// let note = Note::new(ClipStep::new(0)?, NoteLength::new(240)?, kick);
/// song.apply(&Edit::Note(ClipId::new(track, clip), note))?;
///
/// let patches = [const { Patch::new() }; 4];
/// let mut sequencer = Sequencer::new();
/// sequencer.command(Command::Launch(track, Launch::Start(clip)));
/// sequencer.command(Command::Start);
///
/// let mut output = BlockOutput::new();
/// sequencer.next_block(&song, &patches, &mut output);
/// let events = output.events(track, TickIndex::new(0)?);
/// let starts = events.filter(|event| matches!(event, Event::NoteStart(_)));
/// assert_eq!(starts.count(), 1);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Sequencer {
    tracks: [Track; TRACKS],
    inbox: Inbox,
    clock: Clock,
    /// The time at the start of the next block. It goes on while playback is
    /// stopped.
    time: SongTime,
    /// The first frame of the next block.
    block_start: Frames,
    mode: (Key, Mode),
    waiting_mode: Option<WaitingMode>,
    quantization: LaunchQuantization,
    fill: Fill,
    live_count: u32,
    recorder: Recorder,
    sent_seed: Option<u32>,
    refresh: LaneRefresh,
    transport: Transport,
    has_jumped: bool,
    /// Whether the last block already reached the pulse at the start of the next
    /// one.
    has_played_pulse: bool,
}

impl Default for Sequencer {
    fn default() -> Self {
        Self::new()
    }
}

impl Sequencer {
    /// Creates a sequencer that is stopped, at 120 BPM, in the chromatic mode of C,
    /// with launches that wait for the next bar.
    ///
    /// A constant or a static holds the result without the temporary copies that
    /// a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tracks: [const { Track::new() }; TRACKS],
            inbox: Inbox::new(),
            clock: Clock::new(Tempo::DEFAULT),
            time: SongTime::START,
            block_start: Frames::new(0),
            mode: (Key::C, Mode::Chromatic),
            waiting_mode: None,
            quantization: LaunchQuantization::Bar,
            fill: Fill::Released,
            live_count: 0,
            recorder: Recorder::new(),
            sent_seed: None,
            refresh: LaneRefresh::NONE,
            transport: Transport::Stopped,
            has_jumped: false,
            has_played_pulse: false,
        }
    }

    /// Makes the sequencer like a [new](Self::new) one where it lies, without a copy of all of
    /// it on the stack.
    #[inline(never)]
    pub fn start_anew(&mut self) {
        let Self {
            tracks,
            inbox,
            clock,
            time,
            block_start,
            mode,
            waiting_mode,
            quantization,
            fill,
            live_count,
            recorder,
            sent_seed,
            refresh,
            transport,
            has_jumped,
            has_played_pulse,
        } = self;
        for track in tracks {
            *track = Track::new();
        }
        *inbox = Inbox::new();
        *clock = Clock::new(Tempo::DEFAULT);
        *time = SongTime::START;
        *block_start = Frames::new(0);
        *mode = (Key::C, Mode::Chromatic);
        *waiting_mode = None;
        *quantization = LaunchQuantization::Bar;
        *fill = Fill::Released;
        *live_count = 0;
        *recorder = Recorder::new();
        *sent_seed = None;
        *refresh = LaneRefresh::NONE;
        *transport = Transport::Stopped;
        *has_jumped = false;
        *has_played_pulse = false;
    }

    /// Takes a command.
    pub fn command(&mut self, command: Command) {
        match command {
            Command::Start => self.start(),
            Command::Stop => self.stop(),
            Command::Tempo(tempo) => {
                if tempo != self.clock.tempo() {
                    self.clock.set_tempo(tempo);
                    self.refresh.has_new_tempo = true;
                }
            }
            Command::Mode(key, mode) => self.mode = (key, mode),
            Command::PressFill => self.fill = Fill::Held,
            Command::ReleaseFill => self.fill = Fill::Released,
            Command::Quantization(quantization) => self.quantization = quantization,
            Command::Launch(track, launch) => self.launch(track, launch, None),
            Command::CancelLaunch(track) => {
                if let Some(track) = self.tracks.get_mut(track.position()) {
                    track.waiting = None;
                }
            }
            Command::Record(track) => self.recorder.begin(track, self.next_pulse()),
            Command::EndRecording if self.transport == Transport::CountIn => self.stop(),
            Command::EndRecording => self.recorder.end(),
            Command::RecordSettings(settings) => self.recorder.set_settings(settings),
            Command::Scene(index, scene) => {
                for track in TrackIndex::all() {
                    self.launch(track, scene.launch(track), Some(index));
                }
                if let Some((key, mode)) = scene.mode() {
                    self.waiting_mode = Some(WaitingMode {
                        time: self.launch_time(),
                        mode: (key, mode),
                        scene: index,
                    });
                }
            }
            Command::CancelScene => {
                for track in &mut self.tracks {
                    track.waiting.take_if(|launch| launch.scene.is_some());
                }
                self.waiting_mode = None;
            }
        }
    }

    /// Takes a note that the user starts on a track.
    ///
    /// The note starts one block after its arrival, at the same frame of the
    /// block. If it arrived earlier, it starts at the first frame of the next
    /// block, and if it seems to arrive after the end of the last block, at the
    /// last frame. The caller passes the messages in the order of their arrival.
    /// One that seems older than the message before it plays together with that
    /// one.
    ///
    /// The older note of the same source ends, also when the new one does not
    /// start because the block has no room for it.
    ///
    /// # Errors
    ///
    /// Returns [`InboxFull`] when 32 messages already wait for a block.
    pub fn note_on(
        &mut self,
        track: TrackIndex,
        note: LiveNote,
        arrival: Frames,
    ) -> Result<(), InboxFull> {
        self.inbox.push(arrival, Action::Start(track, note))
    }

    /// Takes the end of a note, on whichever track it sounds.
    ///
    /// An end for a source that sounds nowhere does nothing.
    ///
    /// # Errors
    ///
    /// Returns [`InboxFull`] when 32 messages already wait for a block.
    pub fn note_off(&mut self, source: NoteSource, arrival: Frames) -> Result<(), InboxFull> {
        self.inbox.push(arrival, Action::End(source))
    }

    /// Ends every note of a track at the start of the next block, and drops the
    /// starts that still wait for it.
    ///
    /// Later messages and later steps of a clip start notes again.
    pub fn release_all(&mut self, track: TrackIndex) {
        self.inbox.remove_starts(track);
        let now = self.next_pulse();
        self.recorder.release(now, |on, _| on == track);
        if let Some(track) = self.tracks.get_mut(track.position()) {
            track.notes.release_all();
        }
    }

    /// Makes the next block send every lane of a track again.
    ///
    /// The caller does this whenever the engine loads a whole patch with
    /// [`TrackModulation::load`](vave_mod::TrackModulation::load), which forgets the
    /// movements. The next call of [`next_block`](Self::next_block) reads the new
    /// patch. The engine loads it before the events of that block, or after the fade of
    /// an instrument that sounds, and keeps the movements until then. Each lane then
    /// moves as if nothing had been loaded.
    pub fn resend_lanes(&mut self, track: TrackIndex) {
        if let Some(track) = self.tracks.get_mut(track.position()) {
            track.resend_lanes();
        }
    }

    /// Stops playback, ends every note, forgets which clips play and wait, and
    /// goes to the start of the song.
    ///
    /// The caller does this after it has loaded a song. The tempo, the key, the mode,
    /// the launch quantization, and the [`RecordSettings`] stay.
    pub fn reset(&mut self) {
        TrackIndex::all().for_each(|track| self.release_all(track));
        self.inbox.clear();
        self.recorder.clear();
        for track in &mut self.tracks {
            track.playing = None;
            track.waiting = None;
            track.scene = None;
        }
        self.waiting_mode = None;
        self.fill = Fill::Released;
        self.transport = Transport::Stopped;
        self.refresh.is_cleared = true;
        self.jump_to_start();
    }

    /// Computes the events of the next block.
    ///
    /// `patches` hold the note effects of the tracks and the lanes that the engine
    /// knows. The caller applies [`BlockOutput::patch_changes`] to them before the
    /// next call.
    pub fn next_block(&mut self, song: &Song, patches: &[Patch; TRACKS], output: &mut BlockOutput) {
        output.clear();
        if self.sent_seed != Some(song.seed()) {
            self.sent_seed = Some(song.seed());
            output.set_seed(song.seed());
        }
        let block = self.clock.next_block();
        let has_jumped = core::mem::take(&mut self.has_jumped);
        if has_jumped {
            output.set_jump(block.position(self.time));
        }
        let is_beginning = match self.transport {
            Transport::Stopped => false,
            Transport::CountIn => {
                let last_pulse = self.time.plus(block.last_pulse());
                last_pulse.pulses_since(SongTime::START) >= 0
            }
            Transport::Playing => has_jumped,
        };
        if is_beginning {
            self.transport = Transport::Playing;
            self.tracks.iter_mut().for_each(Track::restart);
        }

        let mut playback = Playback {
            shared: Shared {
                song,
                block,
                start: self.time,
                mode: self.mode,
                waiting_mode: self.waiting_mode,
                fill: self.fill,
                refresh: core::mem::replace(&mut self.refresh, LaneRefresh::NONE),
                transport: self.transport,
            },
            patches,
            output,
            message: 0,
            frame: Frame::FIRST,
        };
        let mut pulse = u32::from(self.has_played_pulse);
        for tick in TickIndex::all() {
            let time = block.tick(self.time, tick);
            playback.output.set_position(tick, time.position());
            let first_pulse = self.time.plus(pulse);
            for (track, context, output) in playback.tracks(&mut self.tracks) {
                track.move_lanes(&context, (tick, time), first_pulse, output);
            }
            while let Some(frame) = block.frame(pulse).filter(|frame| frame.tick() == tick) {
                self.play_messages(&mut playback, pulse, frame.number());
                self.play_pulse(&mut playback, pulse, frame);
                pulse += 1;
            }
            self.play_messages(&mut playback, pulse, tick.end());
        }
        for (track, output) in self.tracks.iter_mut().zip(output.tracks_mut()) {
            track.notes.finish_block(output);
        }

        self.inbox.clear();
        self.has_played_pulse = block.last_pulse() == block.pulses();
        self.time = self.time.plus(block.pulses());
        self.block_start = self.block_start.plus(BLOCK_FRAMES.into());
    }

    /// Returns the tempo. The function is safe to call in the audio path, and costs less than
    /// [`status`](Self::status).
    #[must_use]
    pub const fn tempo(&self) -> Tempo {
        self.clock.tempo()
    }

    /// Returns the key and the mode of the project, or those that a scene has set since.
    #[must_use]
    pub const fn mode(&self) -> (Key, Mode) {
        self.mode
    }

    /// Returns what plays and what waits, as a value that a screen can keep.
    ///
    /// It describes the start of the next block with the clips as the last block
    /// read them. `patches` are those of [`next_block`](Self::next_block), whose
    /// note effects decide which notes a track plays. The function has a small,
    /// bounded cost and is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::Patch;
    /// use vave_seq::{
    ///     BlockOutput, ClipIndex, Command, Launch, LaunchQuantization, Sequencer, Song, TrackIndex,
    /// };
    ///
    /// let (song, patches) = (Song::new(), [const { Patch::new() }; 4]);
    /// let (mut sequencer, mut output) = (Sequencer::new(), BlockOutput::new());
    /// let (track, clip) = (TrackIndex::new(0)?, ClipIndex::new(0)?);
    /// sequencer.command(Command::Launch(track, Launch::Start(clip)));
    /// sequencer.command(Command::Start);
    /// // A bar at 120 BPM lasts 690 blocks.
    /// for _ in 0..345 {
    ///     sequencer.next_block(&song, &patches, &mut output);
    /// }
    /// sequencer.command(Command::Quantization(LaunchQuantization::Bar));
    /// sequencer.command(Command::Launch(track, Launch::Stop));
    ///
    /// let status = sequencer.status(&patches).track(track);
    /// let position = status.position().ok_or("the clip does not play")?;
    /// assert_eq!((status.clip(), position.step().number()), (Some(clip), 8));
    /// assert_eq!(sequencer.position(track), Some(position));
    /// assert_eq!(status.waiting(), Launch::Stop);
    /// assert!(status.pulses_until_launch().is_some_and(|pulses| pulses <= 1_920));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn status<'a>(&self, patches: impl IntoIterator<Item = &'a Patch>) -> Status {
        let mut tracks = [TrackStatus::EMPTY; TRACKS];
        for ((status, track), patch) in tracks.iter_mut().zip(&self.tracks).zip(patches) {
            let waiting = track.waiting.filter(|_| self.is_running());
            *status = TrackStatus {
                clip: track.playing.map(|playing| playing.clip),
                position: self.position_on(track),
                scene: track.scene,
                scale: track.scale(patch, self.mode),
                waiting: track.launch(),
                waiting_scene: track.waiting.and_then(|launch| launch.scene),
                pulses_until_launch: waiting
                    .map(|launch| launch.time.pulses_since(self.time).max(0).cast_unsigned()),
            };
        }
        Status {
            tracks,
            waiting_mode: self.waiting_mode.map(|waiting| waiting.scene),
            tempo: self.clock.tempo(),
            quantization: self.quantization,
            recording: self.recording(),
            record_settings: self.recorder.settings(),
            is_running: self.is_running(),
        }
    }

    /// Returns what live notes do to the clips, as
    /// [`Status::recording`](crate::Status::recording) does, without the work for the rest of the
    /// status.
    #[must_use]
    pub fn recording(&self) -> RecordStatus {
        let Some(on) = self.recorder.target() else {
            return RecordStatus::Off;
        };
        let has_clip = self.track(on).is_some_and(|track| track.playing.is_some());
        match self.transport {
            Transport::CountIn => RecordStatus::CountIn(on, self.beats_until_start()),
            Transport::Playing if has_clip && !self.has_jumped => RecordStatus::Recording(on),
            Transport::Playing | Transport::Stopped => RecordStatus::Waiting(on),
        }
    }

    /// Returns the settings of the last [`Command::RecordSettings`].
    #[must_use]
    pub const fn record_settings(&self) -> RecordSettings {
        self.recorder.settings()
    }

    /// Returns whether [`History::undo_recorded`](crate::History::undo_recorded) has notes to
    /// drop that the song does not have yet.
    #[must_use]
    pub fn has_recorded_notes(&self) -> bool {
        self.recorder.has_notes()
    }

    /// Returns the number of beats of the count-in that are not over.
    fn beats_until_start(&self) -> u8 {
        let pulses = SongTime::START.pulses_since(self.time).max(1);
        let beats = pulses.cast_unsigned().div_ceil(PULSES_PER_QUARTER.into());
        u8::try_from(beats).unwrap_or(u8::MAX)
    }

    /// Returns whether the song plays, or a count-in before it.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        !matches!(self.transport, Transport::Stopped)
    }

    /// Returns the time at the start of the next block, which goes on while the song is
    /// stopped. The function is safe to call in the audio path.
    #[must_use]
    pub const fn time(&self) -> SongTime {
        self.time
    }

    /// Returns the place in its clip that a track plays, as
    /// [`TrackStatus::position`](crate::TrackStatus::position) does, without the work for the
    /// rest of the status.
    #[must_use]
    pub fn position(&self, track: TrackIndex) -> Option<ClipPosition> {
        self.position_on(self.track(track)?)
    }

    fn position_on(&self, track: &Track) -> Option<ClipPosition> {
        Some(self.playing_on(track)?.position(self.time))
    }

    /// Returns the clip that plays on a track, or `None` before the first block after a start.
    fn playing_on<'track>(&self, track: &'track Track) -> Option<&'track Playing> {
        let is_playing = self.transport == Transport::Playing && !self.has_jumped;
        track.playing.as_ref().filter(|_| is_playing)
    }

    /// Returns which pass of each group of 4 the playing clip of a track is in, counted from 0
    /// like the bits of a [`PassSet`](crate::PassSet).
    ///
    /// When an early note of the first step sounds before the end of the clip, it already
    /// belongs to the next pass.
    #[must_use]
    pub fn pass(&self, track: TrackIndex) -> Option<u8> {
        Some(self.playing_on(self.track(track)?)?.pass(self.time))
    }

    /// Returns whether a note of a clip plays in the present pass, by its condition and its
    /// chance. The result is `false` while the track does not play the clip.
    ///
    /// The fill switch counts as it is now, also for a note that has already started.
    #[must_use]
    pub fn plays(&self, song: &Song, clip: ClipId, note: Note) -> bool {
        let track = self.track(clip.track());
        let playing = track.and_then(|track| self.playing_on(track));
        playing.is_some_and(|playing| {
            playing.clip == clip.clip()
                && playing.plays(note, self.time, clip, (song.seed(), self.fill))
        })
    }

    /// Returns the clip that a track plays, or that the next start would play if no
    /// launch waits.
    #[must_use]
    pub fn clip(&self, track: TrackIndex) -> Option<ClipIndex> {
        self.track(track)?.playing.map(|playing| playing.clip)
    }

    /// Returns what a waiting launch will do on a track.
    #[must_use]
    pub fn waiting(&self, track: TrackIndex) -> Launch {
        self.track(track).map_or(Launch::Keep, Track::launch)
    }

    /// Returns how many notes and repeats of a track did not start, because too many
    /// others started in the same block.
    #[must_use]
    pub fn refused_starts(&self, track: TrackIndex) -> u32 {
        self.track(track).map_or(0, |track| track.notes.refused())
    }

    /// Returns how many notes of a track ended early, because a new one started
    /// while the largest number sounded.
    #[must_use]
    pub fn stolen_notes(&self, track: TrackIndex) -> u32 {
        self.track(track).map_or(0, |track| track.notes.stolen())
    }

    /// Returns how many recorded notes are missing in the clips, because a clip, a
    /// step, or the pool was full, or too many notes waited for
    /// [`History::store_recorded`](crate::History::store_recorded).
    #[must_use]
    pub const fn lost_notes(&self) -> u32 {
        self.recorder.lost()
    }

    /// Takes the next recorded note whose place in its clip has passed, or whose clip
    /// does not play.
    pub(crate) fn take_recorded(&mut self) -> Option<Recorded> {
        let now = self.next_pulse();
        let (tracks, transport) = (&self.tracks, self.transport);
        self.recorder.take(|recording| {
            let track = tracks.get(recording.clip.track().position());
            !recording.is_early
                || match transport {
                    Transport::Stopped => true,
                    Transport::CountIn => false,
                    Transport::Playing => {
                        track.is_none_or(|track| track.has_passed(recording, now))
                    }
                }
        })
    }

    /// Forgets the recorded notes that the song does not have yet. Returns the number of
    /// the take and the clip of the last one, or `None` if there is none.
    pub(crate) fn drop_recorded(&mut self) -> Option<(u16, ClipId)> {
        self.recorder.drop_notes(|_| true)
    }

    pub(crate) const fn count_lost_note(&mut self) {
        self.recorder.count_lost();
    }

    /// Lets the track forget the note whose place a recorded one has taken.
    pub(crate) fn forget_note(&mut self, clip: ClipId, note: Note) {
        if let Some(track) = self.tracks.get_mut(clip.track().position()) {
            track.forget_note(clip.clip(), note);
        }
    }

    fn track(&self, track: TrackIndex) -> Option<&Track> {
        self.tracks.get(track.position())
    }

    fn start(&mut self) {
        self.finish_recorded();
        let has_count_in = self.transport != Transport::Playing
            && self.recorder.target().is_some()
            && self.recorder.settings().has_count_in();
        for track in &mut self.tracks {
            track.notes.release_sequenced();
            track.notes.forget_chord();
            if let Some(waiting) = &mut track.waiting {
                waiting.time = SongTime::START;
            }
        }
        if let Some(waiting) = &mut self.waiting_mode {
            waiting.time = SongTime::START;
        }
        self.jump_to_start();
        self.transport = Transport::Playing;
        if has_count_in {
            self.transport = Transport::CountIn;
            self.time = SongTime::START.minus(LaunchQuantization::Bar.pulses());
        }
    }

    fn stop(&mut self) {
        self.finish_recorded();
        self.recorder.end();
        if self.is_running() {
            for track in &mut self.tracks {
                track.notes.release_sequenced();
            }
            self.transport = Transport::Stopped;
            self.refresh.is_cleared = true;
        } else {
            TrackIndex::all().for_each(|track| self.release_all(track));
        }
    }

    /// Ends the recorded notes that the user holds. Those from a count-in are gone,
    /// because the clip has not begun.
    fn finish_recorded(&mut self) {
        if self.transport == Transport::CountIn {
            self.recorder.drop_early();
        }
        self.recorder.finish(self.next_pulse());
    }

    const fn jump_to_start(&mut self) {
        self.time = SongTime::START;
        self.has_played_pulse = false;
        self.has_jumped = true;
        self.live_count = 0;
        self.sent_seed = None;
    }

    fn launch(&mut self, track: TrackIndex, launch: Launch, scene: Option<SceneIndex>) {
        let clip = match launch {
            Launch::Keep => return,
            Launch::Stop => None,
            Launch::Start(clip) => Some(clip),
        };
        let time = self.launch_time();
        if let Some(track) = self.tracks.get_mut(track.position()) {
            track.waiting = Some(Waiting { time, clip, scene });
        }
    }

    /// Returns the first pulse that has not played.
    const fn next_pulse(&self) -> SongTime {
        self.time.plus(if self.has_played_pulse { 1 } else { 0 })
    }

    /// Returns the next time for a launch at which no pulse has played yet.
    fn launch_time(&self) -> SongTime {
        if self.transport == Transport::CountIn {
            return SongTime::START;
        }
        let now = self.next_pulse();
        now.next_multiple(SongTime::START, self.quantization.pulses())
    }

    /// Plays the messages that lie before the frame `end` of the block. `pulse` is the
    /// number of the next pulse to play.
    fn play_messages(&mut self, playback: &mut Playback<'_>, pulse: u32, end: u8) {
        while let Some(message) = self.inbox.get(playback.message) {
            let frame = message.arrival.since(self.block_start);
            let frame = Frame::nearest(frame.saturating_add(BLOCK_FRAMES.into()));
            let frame = frame.max(playback.frame);
            if frame.number() >= end {
                break;
            }
            playback.message += 1;
            playback.frame = frame;
            let source = match message.action {
                Action::Start(_, note) => note.source(),
                Action::End(source) => source,
            };
            let mut tracks = playback.tracks(&mut self.tracks);
            if let Some((track, _, output)) =
                tracks.find(|(track, ..)| track.notes.has_source(source))
            {
                track.notes.advance_to(frame, output);
                match message.action {
                    Action::Start(..) => track.notes.end_source(source, frame, output),
                    Action::End(_) => track.notes.release(source, frame, output),
                }
            }
            drop(tracks);
            if self.recorder.has_held_notes() {
                let now = playback.shared.time_before(pulse);
                self.recorder.release(now, |_, held| held == source);
            }
            let Action::Start(on, note) = message.action else {
                continue;
            };
            let count = self.live_count;
            self.live_count = count.wrapping_add(1);
            let mut tracks = playback.tracks(&mut self.tracks);
            if let Some((track, context, output)) = tracks.nth(on.position()) {
                track.notes.advance_to(frame, output);
                let recorder = (&mut self.recorder, pulse);
                track.play_live(&context, note, (frame, count), recorder, output);
            }
        }
    }

    /// Returns whether each beat has a click.
    fn has_clicks(&self) -> bool {
        match self.transport {
            Transport::Stopped => false,
            Transport::CountIn => true,
            Transport::Playing => {
                self.recorder.target().is_some() && self.recorder.settings().has_metronome()
            }
        }
    }

    fn play_pulse(&mut self, playback: &mut Playback<'_>, pulse: u32, frame: Frame) {
        playback.frame = frame;
        let pulse = Pulse {
            time: playback.shared.start.plus(pulse),
            count: playback.shared.block.first_pulse().wrapping_add(pulse),
            frame,
        };
        let new_mode = self.waiting_mode.take_if(|waiting| {
            playback.shared.plays_clips() && pulse.time.pulses_since(waiting.time) >= 0
        });
        if let Some(waiting) = new_mode {
            self.mode = waiting.mode;
            playback.shared.mode = self.mode;
        }
        if pulse.time.pulse() == 0 && self.has_clicks() {
            let is_accented = pulse.time.quarter().is_multiple_of(4);
            playback.output.set_click(Click::new(frame, is_accented));
        }
        if playback.shared.plays_clips() && pulse.time == SongTime::START {
            playback.output.set_song_start(frame.tick());
        }
        for (track, context, output) in playback.tracks(&mut self.tracks) {
            track.play_pulse(&context, pulse, output);
        }
    }
}

/// The progress of [`Sequencer::next_block`].
struct Playback<'a> {
    shared: Shared<'a>,
    patches: &'a [Patch; TRACKS],
    output: &'a mut BlockOutput,
    /// The number of messages that this block has taken from the inbox.
    message: usize,
    /// The frame that the notes have reached.
    frame: Frame,
}

impl Playback<'_> {
    /// Returns every track with what it reads and writes.
    fn tracks<'b>(
        &'b mut self,
        tracks: &'b mut [Track; TRACKS],
    ) -> impl Iterator<Item = (&'b mut Track, Context<'b>, &'b mut TrackOutput)> {
        let shared = &self.shared;
        let places = TrackIndex::all().zip(self.patches);
        tracks
            .iter_mut()
            .zip(places)
            .zip(self.output.tracks_mut())
            .map(move |((state, (track, patch)), output)| {
                let context = Context {
                    shared,
                    patch,
                    track,
                };
                (state, context, output)
            })
    }
}
