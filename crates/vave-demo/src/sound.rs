use core::{fmt, mem};

use static_cell::{ConstStaticCell, StaticCell};
use vave_dsp::{
    drums::metal::{LOOP_SAMPLES, Loops},
    reverb::Reverb,
};
use vave_engine::{
    Cores, Fault, OneCore, Recording, StereoBlock, Track, TrackAudio,
    mixer::{DELAY_SAMPLES, Echoes, MixerChange, Performance},
};
use vave_mod::{Patch, SLOTS};
use vave_project::ProjectFlash;
use vave_seq::{BLOCK_FRAMES, BlockOutput, EditError, TRACKS, TrackIndex};
use vave_ui::{Effects, Interface, Mixer, Modulation, Session, Sounds};

use crate::{
    breaks,
    changes::{self, Behind, Changes, Screens},
    cores::{FIRST_TRACKS, Job, Shared},
    keeper::Keeper,
    recorded,
    shown::ShownParameters,
};

/// A sample of 24 bits for the left and the right channel.
pub type Frame = [i32; 2];

/// The voices of the pads, which [`Sound::drop_voice`] takes away one by one.
pub(crate) const PAD_VOICES: u8 = 4;
const PADS: u8 = 3;
const _: () = assert!(
    FIRST_TRACKS <= PADS as usize,
    "the second processor plays the pads"
);

/// Everything that a [`Sound`] keeps outside of the stack.
///
/// A program holds it in a static and lends it to one [`Sound`]. All of its bytes are zero at
/// first, apart from the tracks, so an image does not store them.
pub struct Memory {
    mixer: StaticCell<vave_engine::mixer::Mixer>,
    patches: StaticCell<[Patch; TRACKS]>,
    changes: StaticCell<[Changes; TRACKS]>,
    tracks: [ConstStaticCell<Track>; TRACKS],
    events: StaticCell<BlockOutput>,
    effects: StaticCell<Effects>,
    mixed: ConstStaticCell<StereoBlock>,
    loops: ConstStaticCell<[i16; LOOP_SAMPLES]>,
    delay: ConstStaticCell<[i16; DELAY_SAMPLES]>,
    reverb: ConstStaticCell<[i16; Reverb::LINE_SAMPLES]>,
    recorded: StaticCell<[Recording<'static>; recorded::COUNT]>,
}

impl fmt::Debug for Memory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Memory").finish_non_exhaustive()
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

impl Memory {
    /// Creates the memory, which a constant or a static holds without a temporary
    /// copy on the stack. A static with it takes the whole size of the tracks in an image.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a constant or a static holds the value without a copy on the stack"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self::with([const { Track::new() }; TRACKS])
    }

    /// Creates the memory with these values in the place of the tracks, for a program that
    /// wants a static of zeros, which takes no room in its image.
    ///
    /// A [`Sound`] makes the tracks new before it reads them, so the values have no other effect.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a constant or a static holds the value without a copy on the stack"
    )]
    #[must_use]
    pub const fn with(tracks: [Track; TRACKS]) -> Self {
        let [first, second, third, fourth] = tracks;
        Self {
            patches: StaticCell::new(),
            changes: StaticCell::new(),
            tracks: [
                ConstStaticCell::new(first),
                ConstStaticCell::new(second),
                ConstStaticCell::new(third),
                ConstStaticCell::new(fourth),
            ],
            mixer: StaticCell::new(),
            events: StaticCell::new(),
            effects: StaticCell::new(),
            mixed: ConstStaticCell::new(StereoBlock::SILENT),
            loops: ConstStaticCell::new([0; _]),
            delay: ConstStaticCell::new([0; _]),
            reverb: ConstStaticCell::new([0; _]),
            recorded: StaticCell::new(),
        }
    }
}

/// The memory of the computed breaks, which a program without the recordings of the firmware
/// holds in a static beside [`Memory`]. All of its bytes are zero at first.
pub struct ComputedBreaks {
    first: ConstStaticCell<breaks::Data>,
    second: ConstStaticCell<breaks::Data>,
    room: ConstStaticCell<breaks::Line>,
    recordings: StaticCell<[Recording<'static>; breaks::COUNT]>,
}

impl fmt::Debug for ComputedBreaks {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ComputedBreaks")
            .finish_non_exhaustive()
    }
}

impl Default for ComputedBreaks {
    fn default() -> Self {
        Self::new()
    }
}

impl ComputedBreaks {
    /// Creates the memory, which a constant or a static holds without a temporary
    /// copy on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            first: ConstStaticCell::new(breaks::EMPTY),
            second: ConstStaticCell::new(breaks::EMPTY),
            room: ConstStaticCell::new([0.0; _]),
            recordings: StaticCell::new(),
        }
    }

    #[inline(never)]
    fn compute(&'static self) -> Option<&'static [Recording<'static>]> {
        let line = self.room.take();
        let [first, second] = breaks::PATTERNS;
        let first = breaks::compute(first, self.first.take(), line).ok()?;
        let second = breaks::compute(second, self.second.take(), line).ok()?;
        Some(self.recordings.init([first, second]))
    }
}

/// Where the breaks of the sampler come from.
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a program chooses one of the only two sources"
)]
pub enum Breaks {
    /// Two breaks that are computed into this memory, which takes some time.
    Computed(&'static ComputedBreaks),
    /// The recordings of the firmware. The value is the content of their file, which this
    /// crate does not hold, and which the sampler reads in place.
    Recorded(&'static [u8]),
}

#[inline(never)]
fn patches(cell: &'static StaticCell<[Patch; TRACKS]>) -> &'static mut [Patch; TRACKS] {
    cell.init_with(|| [const { Patch::new() }; TRACKS])
}

#[inline(never)]
fn changes(cell: &'static StaticCell<[Changes; TRACKS]>) -> &'static mut [Changes; TRACKS] {
    cell.init_with(|| [Changes::NONE; TRACKS])
}

#[inline(never)]
fn track(cell: &'static ConstStaticCell<Track>) -> &'static mut Track {
    let track = cell.take();
    track.start_anew();
    track
}

#[inline(never)]
fn mixer(
    cell: &'static StaticCell<vave_engine::mixer::Mixer>,
) -> &'static mut vave_engine::mixer::Mixer {
    cell.init_with(vave_engine::mixer::Mixer::new)
}

#[inline(never)]
fn events(cell: &'static StaticCell<BlockOutput>) -> &'static mut BlockOutput {
    cell.init_with(BlockOutput::new)
}

fn read(memory: &'static Memory, data: &'static [u8]) -> Option<&'static [Recording<'static>]> {
    let recordings = recorded::read(data)?;
    Some(memory.recorded.init(recordings))
}

/// The parts of the sound engine that a [`Sound`] has used, for something else that plays with
/// them.
#[expect(
    clippy::exhaustive_structs,
    reason = "whoever takes the parts takes all of them"
)]
#[derive(Debug)]
pub struct Parts {
    /// The four tracks.
    pub tracks: [&'static mut Track; TRACKS],
    /// The mixer of the engine.
    pub mixer: &'static mut vave_engine::mixer::Mixer,
    /// The events of a block.
    pub events: &'static mut BlockOutput,
    /// The finished loops of the metal oscillators.
    pub loops: Loops<'static>,
    /// The samples of the delay.
    pub delay: &'static mut [i16; DELAY_SAMPLES],
    /// The samples of the reverb.
    pub reverb: &'static mut [i16; Reverb::LINE_SAMPLES],
}

/// The four tracks and the mixer of the sound engine, which play a [`Session`].
///
/// # Examples
///
/// ```
/// use vave_demo::{Breaks, ComputedBreaks, Memory, Sound};
/// use vave_ui::Session;
///
/// static MEMORY: Memory = Memory::new();
/// static BREAKS: ComputedBreaks = ComputedBreaks::new();
/// let mut sound = Sound::new(&MEMORY, Breaks::Computed(&BREAKS));
/// let mut session = Session::new();
/// let mut frames = [[1; 2]; 128];
/// sound.render(&mut session, &mut frames);
/// assert_eq!(frames, [[0; 2]; 128]);
/// ```
#[derive(Debug)]
pub struct Sound {
    parts: Parts,
    /// The patches as the tracks have them, apart from their changes in the present block.
    patches: &'static mut [Patch; TRACKS],
    changes: &'static mut [Changes; TRACKS],
    mixed: &'static mut StereoBlock,
    breaks: &'static [Recording<'static>],
    /// The values of the screens that the patches follow.
    sounds: Sounds,
    mixer: Mixer,
    effects: &'static mut Effects,
    performance: Performance,
    /// The numbers of the last changes of the modulators that the patches follow.
    modulation_changes: [u32; TRACKS],
    /// What some values have not reached yet in the patch of each track.
    behind: [Behind; TRACKS],
    pad_voices: u8,
    has_refused: bool,
    /// The refused changes that the tracks have counted.
    refusals: u32,
    /// The number of tracks that sound, which falls to [`FIRST_TRACKS`] for good when the
    /// second processor is lost.
    playing: usize,
    peaks: [f32; TRACKS],
    /// Whether the meters skip the next block, so that they fall at half the rate.
    skips_meters: bool,
    /// The parameters whose values the tracks report in the present block.
    shown: [ShownParameters; TRACKS],
}

impl Sound {
    /// Creates the sounds of the demo project. If the file with the breaks is another one, the
    /// sampler has none, and [`take_refusal`](Self::take_refusal) tells it.
    ///
    /// It takes far longer than a block.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `memory` or the memory of `breaks`.
    #[must_use]
    pub fn new(memory: &'static Memory, breaks: Breaks) -> Self {
        let breaks = match breaks {
            Breaks::Computed(computed) => computed.compute(),
            Breaks::Recorded(data) => read(memory, data),
        };
        let events = events(&memory.events);
        Self::with(memory, events, breaks.unwrap_or_default(), breaks.is_none())
    }

    /// Creates the sounds of the demo project with the breaks of the firmware. `data` is the
    /// content of their file. Returns `None` if it is another one.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `memory`.
    #[must_use]
    pub fn with_breaks(memory: &'static Memory, data: &'static [u8]) -> Option<Self> {
        let breaks = read(memory, data)?;
        Some(Self::with(memory, events(&memory.events), breaks, false))
    }

    /// `events` comes from the caller, because filling it needs more stack than the frame of
    /// this function leaves.
    #[inline(never)]
    fn with(
        memory: &'static Memory,
        events: &'static mut BlockOutput,
        breaks: &'static [Recording<'static>],
        has_refused: bool,
    ) -> Self {
        let (sounds, mixer_of_session) = (Sounds::new(), Mixer::default());
        let effects = memory.effects.init_with(Effects::default);
        let screens = Screens {
            sounds: &sounds,
            mixer: &mixer_of_session,
            effects,
            modulation: const { &Modulation::new() },
        };
        let patches = patches(&memory.patches);
        let mut is_set = true;
        for (index, patch) in TrackIndex::all().zip(&mut *patches) {
            is_set &= changes::set_up(patch, index, screens, PAD_VOICES);
        }
        let mut sound = Self {
            parts: Parts {
                tracks: memory.tracks.each_ref().map(track),
                mixer: mixer(&memory.mixer),
                events,
                loops: Loops::new(memory.loops.take()),
                delay: memory.delay.take(),
                reverb: memory.reverb.take(),
            },
            patches,
            changes: changes(&memory.changes),
            mixed: memory.mixed.take(),
            breaks,
            sounds,
            mixer: mixer_of_session,
            effects,
            performance: Performance::NONE,
            modulation_changes: [0; TRACKS],
            behind: [Behind::NOTHING; TRACKS],
            pad_voices: PAD_VOICES,
            has_refused: has_refused || !is_set,
            refusals: 0,
            playing: TRACKS,
            peaks: [0.0; TRACKS],
            skips_meters: false,
            shown: [ShownParameters::NONE; TRACKS],
        };
        sound.load();
        sound
    }

    /// Lets each track take its whole patch, which takes too long for a block that is heard.
    #[inline(never)]
    fn load(&mut self) {
        let Self { parts, patches, .. } = self;
        let tracks = parts.tracks.iter_mut().zip(&**patches);
        for (index, (track, patch)) in TrackIndex::all().zip(tracks) {
            let input = vave_engine::TrackInput::new(index, parts.events, patch, &[]);
            track.render(&input.with_load());
        }
    }

    /// Creates the sounds, and gives `session` their breaks and the demo song. The song is not
    /// whole if the second value is an error.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `memory` or the memory of `breaks`.
    pub fn with_demo(
        memory: &'static Memory,
        breaks: Breaks,
        session: &mut Session,
    ) -> (Self, Result<(), EditError>) {
        let sound = Self::new(memory, breaks);
        session.set_breaks(sound.breaks);
        let filled = vave_ui::fill_with_demo(session);
        (sound, filled)
    }

    /// Returns the breaks for [`Session::set_breaks`](vave_ui::Session::set_breaks).
    #[must_use]
    pub const fn breaks(&self) -> &'static [Recording<'static>] {
        self.breaks
    }

    /// Fills a new session with the demo as the first of four projects, whose changes are
    /// not lost without a question. The flash of `projects` is erased.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_demo::{Breaks, ComputedBreaks, Keeper, KeeperMemory, Memory, RamFlash, Sound};
    /// use vave_ui::{Interface, Session};
    ///
    /// static MEMORY: Memory = Memory::new();
    /// static BREAKS: ComputedBreaks = ComputedBreaks::new();
    /// let sound = Sound::new(&MEMORY, Breaks::Computed(&BREAKS));
    /// let mut session = Session::new();
    /// let mut interface = Interface::new();
    /// let (mut flash, mut memory) = (Box::new(RamFlash::new()), Box::new(KeeperMemory::new()));
    /// let mut keeper = Keeper::new(&mut *flash, &mut memory);
    /// sound.set_up(&mut session, &mut interface, &mut keeper)?;
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`EditError`] if the demo does not fit into a song.
    pub fn set_up<F: ProjectFlash>(
        &self,
        session: &mut Session,
        interface: &mut Interface,
        projects: &mut Keeper<'_, F>,
    ) -> Result<(), EditError> {
        session.set_breaks(self.breaks);
        vave_ui::fill_with_demo(session)?;
        let saved = projects.offer_as_first(interface, session);
        debug_assert!(saved.is_ok(), "the demo fits into a project");
        interface.set_asks_to_save(true);
        Ok(())
    }

    /// Returns whether an instrument has refused a setting since the last call.
    pub const fn take_refusal(&mut self) -> bool {
        mem::replace(&mut self.has_refused, false)
    }

    /// Returns the sound of each track.
    #[must_use]
    pub const fn patches(&self) -> &[Patch; TRACKS] {
        self.patches
    }

    /// Returns whether the second processor was lost, so the synthesizers and the reverb are
    /// silent for good.
    #[must_use]
    pub const fn is_alone(&self) -> bool {
        self.playing == FIRST_TRACKS
    }

    /// Returns the tracks that are silent without the second processor.
    pub fn tracks_of_second_processor() -> impl Iterator<Item = TrackIndex> {
        TrackIndex::all().skip(FIRST_TRACKS)
    }

    /// Sets the volume of both channels, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.apply_to_mixer(changes::volume(volume));
    }

    fn apply_to_mixer(&mut self, change: MixerChange) {
        self.has_refused |= self.parts.mixer.apply(change).is_err();
    }

    /// Gives the parts of the engine to something else that plays with them.
    #[must_use]
    pub fn into_parts(self) -> Parts {
        self.parts
    }

    /// Takes a voice away from the pads, down to one, when the sound does not finish
    /// in time.
    pub fn drop_voice(&mut self) {
        self.pad_voices = self.pad_voices.saturating_sub(1).max(1);
        if let Some(behind) = self.behind.get_mut(usize::from(PADS)) {
            behind.modules.instrument = true;
        }
    }

    /// Replaces `frames` with the next ones, and moves the song and its meters on.
    ///
    /// The function works in blocks of [`BLOCK_FRAMES`] frames, and leaves a rest that
    /// is smaller as it was. It is safe to call in the audio path.
    pub fn render(&mut self, session: &mut Session, frames: &mut [Frame]) {
        self.render_on(&mut OneCore, session, frames);
    }

    /// Does what [`render`](Self::render) does with two processors. The drums, the sampler, and
    /// the mixer stay on this one, apart from the reverb. The output has the same bits.
    ///
    /// If the second processor is lost, both synthesizers and the reverb are silent from
    /// this block on, and `cores` is not asked again. The drums, the sampler, and the delay
    /// play on.
    pub fn render_on(
        &mut self,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        session: &mut Session,
        frames: &mut [Frame],
    ) {
        for block in frames.as_chunks_mut::<{ BLOCK_FRAMES as usize }>().0 {
            self.follow(session);
            session.next_block(self.patches, self.parts.events);
            self.render_tracks(cores, session);
            self.mix(session);
            let channels = self.mixed.left().iter().zip(self.mixed.right());
            for (frame, (left, right)) in block.iter_mut().zip(channels) {
                *frame = [to_sample(*left), to_sample(*right)];
            }
            self.finish(session);
        }
    }

    /// Passes the values of the screens on that have changed.
    fn follow(&mut self, session: &Session) {
        self.changes.iter_mut().for_each(Changes::clear);
        if self.mixer != *session.mixer() {
            let old = mem::replace(&mut self.mixer, *session.mixer());
            self.performance = changes::performance(&self.mixer);
            for (number, value) in changes::mutes(session.mixer()) {
                self.apply_to_mixer(MixerChange::new(number, value));
            }
            for (track, behind) in TrackIndex::all().zip(&mut self.behind) {
                behind.modules.channel |= old.strip(track) != self.mixer.strip(track);
            }
        }
        if self.sounds != *session.sounds() {
            let new = session.sounds();
            for (track, behind) in TrackIndex::all().zip(&mut self.behind) {
                behind.modules.instrument |= !new.is_same_track(&self.sounds, track);
            }
            self.sounds.clone_from(new);
        }
        let changes = session.modulation_changes().iter();
        let seen = changes.zip(&mut self.modulation_changes);
        for ((new, seen), behind) in seen.zip(&mut self.behind) {
            behind.modulators |= new != seen;
            *seen = *new;
        }
        if *self.effects != *session.effects() {
            let old = mem::replace(self.effects, *session.effects());
            for change in changes::sends(session.effects()) {
                self.apply_to_mixer(change);
            }
            for (track, behind) in TrackIndex::all().zip(&mut self.behind) {
                behind.modules.inserts |= !old.is_same_track(self.effects, track);
            }
        }
        let patches = self.patches.iter_mut().zip(&mut *self.changes);
        for ((track, behind), (patch, changes)) in
            TrackIndex::all().zip(&mut self.behind).zip(patches)
        {
            if *behind == Behind::NOTHING {
                continue;
            }
            let voices = if track.number() == PADS {
                self.pad_voices
            } else {
                PAD_VOICES
            };
            let wanted = Screens {
                sounds: &self.sounds,
                mixer: &self.mixer,
                effects: self.effects,
                modulation: session.modulation(),
            };
            self.has_refused |= !changes::follow(patch, changes, track, wanted, voices, behind);
        }
    }

    fn render_tracks(&mut self, cores: &mut impl for<'job> Cores<Job<'job>>, session: &Session) {
        let tracks = TrackIndex::all().zip(&*self.patches);
        for (shown, (track, patch)) in self.shown.iter_mut().zip(tracks) {
            *shown = ShownParameters::of(patch, session.shown_parameters(track));
        }
        let shared = Shared {
            events: self.parts.events,
            patches: self.patches,
            changes: self.changes,
            chops: session.chops(),
            recordings: self.breaks,
            loops: self.parts.loops,
            shown: &self.shown,
        };
        let is_alone = self.is_alone();
        let [drums, sampler, bass, pads] = &mut self.parts.tracks;
        let mut here = || {
            shared.render(0, drums);
            shared.render(1, sampler);
        };
        if is_alone {
            here();
            return;
        }
        let mut there = Job {
            tracks: [bass, pads],
            shared,
            reverb: self.parts.mixer.reverb_work(self.parts.reverb),
        };
        if !cores.join(here, &mut there) {
            self.playing = FIRST_TRACKS;
        }
    }

    /// Adds the tracks and both effects. What a lost processor has left may be half written, so
    /// nothing reads its tracks or its echoes again.
    fn mix(&mut self, session: &Session) {
        static SILENT: TrackAudio = TrackAudio::SILENT;

        let is_alone = self.is_alone();
        let Parts {
            tracks,
            mixer,
            events,
            delay,
            ..
        } = &mut self.parts;
        let echoes = if is_alone {
            Echoes::Lost
        } else {
            Echoes::Rendered
        };
        let mut audio = [&SILENT; TRACKS];
        let mut refusals = 0_u32;
        let places = audio.iter_mut().zip(&mut self.peaks);
        for (index, ((place, peak), track)) in
            TrackIndex::all().zip(places.zip(tracks.iter().take(self.playing)))
        {
            *place = track.audio();
            let report = track.report();
            refusals = refusals.saturating_add(report.count(Fault::RefusedChange));
            if session.mixer().is_heard(index) {
                let [left, right] = report.peaks();
                *peak = peak.max(left).max(right);
            }
        }
        self.has_refused |= refusals > self.refusals;
        self.refusals = refusals;
        let performance = &self.performance;
        mixer.finish(audio, performance, events, delay, echoes, self.mixed);
    }

    /// Does what a finished block leads to.
    fn finish(&mut self, session: &mut Session) {
        let tracks = self.parts.tracks.iter().take(self.playing);
        for ((index, track), shown) in TrackIndex::all().zip(tracks).zip(&self.shown) {
            let report = track.report();
            session.set_modulator_positions(index, *report.modulators());
            session.set_shown_values(index, shown.values(report.shown()));
        }
        for lost in TrackIndex::all().skip(self.playing) {
            session.set_modulator_positions(lost, [None; SLOTS]);
            session.set_shown_values(lost, []);
        }
        for (index, patch) in TrackIndex::all().zip(&mut *self.patches) {
            for change in self.parts.events.patch_changes(index) {
                self.has_refused |= patch.apply(&change).is_err();
            }
        }
        if self.skips_meters {
            for (index, peak) in TrackIndex::all().zip(&mut self.peaks) {
                session.set_peak(index, mem::take(peak));
            }
        }
        self.skips_meters = !self.skips_meters;
    }
}

/// Returns a sample with 24 bits. The limiter keeps its input below 1.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the limited sample stays inside 24 bits"
)]
fn to_sample(value: f32) -> i32 {
    (value * 8_388_607.0) as i32
}
