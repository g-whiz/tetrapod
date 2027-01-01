use core::{array::from_fn, fmt, mem};

use static_cell::{ConstStaticCell, StaticCell};
use vave_dsp::{
    drums::metal::{LOOP_SAMPLES, Loops},
    reverb::Reverb,
};
use vave_engine::{
    BlockCosts, CorePart, Cores, Division, Fault, OneCore, Recording, ReverbPlace,
    SYNTHESIZER_VOICES, StereoBlock, Track, TrackAudio,
    mixer::{DELAY_SAMPLES, Echoes, Lines, MixerChange, Performance},
    overload::patch_cost,
};
use vave_mod::{Patch, SLOTS};
use vave_project::ProjectFlash;
use vave_seq::{BLOCK_FRAMES, BlockOutput, EditError, TRACKS, TrackIndex};
use vave_ui::{Effects, Interface, Mixer, Modulation, Session, Sounds};

use crate::{
    breaks,
    changes::{self, Behind, Changes, Screens},
    cores::{Job, Shared, TracksWork},
    keeper::Keeper,
    recorded,
    shown::ShownParameters,
};

/// A sample of 24 bits for the left and the right channel.
pub type Frame = [i32; 2];

/// The voices of the pads, which [`Sound::drop_voice`] takes away one by one.
#[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
const PAD_VOICES: u8 = SYNTHESIZER_VOICES as u8;
const PADS: u8 = 3;

/// The tracks that one processor can render in time beside the mixer.
const TRACKS_ALONE: usize = 2;

/// How a new [`Sound`] divides its blocks between two processors.
///
/// Every block has the same division, because the one by the patches missed a limit that was set
/// for its gain on the unit. As a constant, it keeps the code of the other way out of the image.
const DIVIDING: Dividing = Dividing::Always(Division::FIXED);

/// How a [`Sound`] divides its blocks between two processors.
#[expect(
    clippy::exhaustive_enums,
    reason = "a program chooses one of the only two ways"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dividing {
    /// Every block in the same way.
    Always(Division),
    /// In the way whose block ends first if all voices of the present patches sound. It stays
    /// until a patch or a chop changes.
    ByPatches,
}

/// The last division by the patches.
#[derive(Clone, Copy, Debug)]
struct KeptDivision {
    division: Division,
    /// Whether a patch has changed since then.
    has_old_patch: bool,
    has_stretched_chop: bool,
    has_two_chops: bool,
}

/// What is silent for good because the second processor was lost.
#[derive(Clone, Copy, Debug)]
struct Losses {
    is_alone: bool,
    tracks: [bool; TRACKS],
    reverb: bool,
}

impl Losses {
    const NONE: Self = Self {
        is_alone: false,
        tracks: [false; TRACKS],
        reverb: false,
    };

    /// Marks what the lost processor had borrowed and may have left half written. If the first
    /// one cannot render the other tracks in time, it gives up the last ones too.
    fn add(&mut self, tracks: [bool; TRACKS], reverb: bool) {
        self.is_alone = true;
        self.reverb |= reverb;
        for (is_silent, is_lost) in self.tracks.iter_mut().zip(tracks) {
            *is_silent |= is_lost;
        }
        let playing = self.tracks.iter().filter(|is_silent| !**is_silent).count();
        let others = self.tracks.iter_mut().rev();
        let others = others.filter(|is_silent| !**is_silent);
        for is_silent in others.take(playing.saturating_sub(TRACKS_ALONE)) {
            *is_silent = true;
        }
    }

    /// Returns the tracks that play, each with its number.
    fn playing<T>(self, tracks: &[T; TRACKS]) -> impl Iterator<Item = (usize, &T)> {
        let tracks = tracks.iter().zip(self.tracks).enumerate();
        tracks.filter_map(|(number, (track, is_silent))| (!is_silent).then_some((number, track)))
    }
}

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
    losses: Losses,
    kept: KeptDivision,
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
            is_set &= changes::set_up(patch, index, screens);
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
            losses: Losses::NONE,
            kept: KeptDivision {
                division: Division::FIXED,
                has_old_patch: true,
                has_stretched_chop: false,
                has_two_chops: false,
            },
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

    /// Returns whether the second processor was lost, so some tracks or the reverb are silent for
    /// good.
    #[must_use]
    pub const fn is_alone(&self) -> bool {
        self.losses.is_alone
    }

    /// Returns the tracks that are silent for good because the second processor was lost.
    pub fn lost_tracks(&self) -> impl Iterator<Item = TrackIndex> {
        let tracks = TrackIndex::all().zip(self.losses.tracks);
        tracks.filter_map(|(track, is_lost)| is_lost.then_some(track))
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

    /// Takes a voice away when the sound does not finish in time.
    ///
    /// A sampler in which two chops sound gives up its second voice first. Otherwise the pads lose
    /// one, down to one.
    pub fn drop_voice(&mut self) {
        let mut tracks = self.parts.tracks.iter_mut().zip(self.losses.tracks);
        if tracks.any(|(track, is_lost)| !is_lost && track.drop_voice()) {
            return;
        }
        self.pad_voices = self.pad_voices.saturating_sub(1).max(1);
    }

    /// Replaces `frames` with the next ones, and moves the song and its meters on.
    ///
    /// The function works in blocks of [`BLOCK_FRAMES`] frames, and leaves a rest that
    /// is smaller as it was. It is safe to call in the audio path.
    pub fn render(&mut self, session: &mut Session, frames: &mut [Frame]) {
        self.render_on(&mut OneCore, session, frames);
    }

    /// Does what [`render`](Self::render) does with two processors. The output has the same bits.
    ///
    /// If the second processor is lost, everything that it had borrowed in that block is silent
    /// from this block on, which are some tracks, the reverb, or both. `cores` is not asked again.
    /// Of the other tracks, the first two at most play on.
    pub fn render_on(
        &mut self,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        session: &mut Session,
        frames: &mut [Frame],
    ) {
        self.render_divided(DIVIDING, cores, session, frames);
    }

    /// Does what [`render_on`](Self::render_on) does, and divides each block as `dividing` says.
    /// The way changes no bit of the output, and each call may have another one.
    #[inline]
    pub fn render_divided(
        &mut self,
        dividing: Dividing,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        session: &mut Session,
        frames: &mut [Frame],
    ) {
        for block in frames.as_chunks_mut::<{ BLOCK_FRAMES as usize }>().0 {
            self.follow(session);
            session.next_block(self.patches, self.parts.events);
            let division = self.division(dividing, session);
            self.render_tracks(cores, session, division);
            self.mix(cores, session, division);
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
        if self.pad_voices < PAD_VOICES
            && let Some(pads) = self.parts.tracks.get_mut(usize::from(PADS))
        {
            pads.limit_voices(self.pad_voices);
        }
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
            let wanted = Screens {
                sounds: &self.sounds,
                mixer: &self.mixer,
                effects: self.effects,
                modulation: session.modulation(),
            };
            self.has_refused |= !changes::follow(patch, changes, track, wanted, behind);
        }
    }

    /// Returns the division of the next block, whose changes the patches already have.
    #[inline]
    fn division(&mut self, dividing: Dividing, session: &Session) -> Division {
        if self.losses.is_alone {
            return const { Division::new([false; TRACKS], ReverbPlace::First) };
        }
        match dividing {
            Dividing::Always(division) => division,
            Dividing::ByPatches => self.division_by_patches(session),
        }
    }

    #[inline(never)]
    fn division_by_patches(&mut self, session: &Session) -> Division {
        let has_stretched = session.chops().has_stretched();
        let has_two = session.chops().can_overlap();
        let mut changes = self.changes.iter();
        let is_new = self.kept.has_old_patch
            || self.kept.has_stretched_chop != has_stretched
            || self.kept.has_two_chops != has_two
            || changes.any(|changes| !changes.list().is_empty());
        if is_new {
            let costs = self.patches.each_ref();
            let costs = costs.map(|patch| patch_cost(patch, session.chops()));
            self.kept = KeptDivision {
                division: Division::best(&BlockCosts::of_tracks(costs)),
                has_old_patch: false,
                has_stretched_chop: has_stretched,
                has_two_chops: has_two,
            };
        }
        self.kept.division
    }

    fn render_tracks(
        &mut self,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        session: &Session,
        division: Division,
    ) {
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
        let playing = self.parts.tracks.iter_mut().zip(self.losses.tracks);
        let mut playing = playing.map(|(track, is_lost)| (!is_lost).then_some(&mut **track));
        let tracks = from_fn(|_| playing.next().flatten());
        let reverb = self.parts.mixer.reverb_work(self.parts.reverb);
        let parts = division.share(tracks, (!self.losses.reverb).then_some(reverb));
        let CorePart {
            tracks: list,
            reverb: mut own,
        } = parts.first;
        let mut here = TracksWork { list, shared };
        let mut here = || {
            here.run();
            if let Some(reverb) = &mut own {
                reverb.run();
            }
        };
        let Some(CorePart {
            tracks: list,
            reverb,
        }) = parts.second
        else {
            here();
            return;
        };
        let is_reverb_lent = reverb.is_some();
        let mut there = Job {
            tracks: Some(TracksWork { list, shared }),
            reverb,
        };
        if !cores.join(here, &mut there) {
            self.losses.add(division.are_second(), is_reverb_lent);
        }
    }

    /// Adds the tracks and both effects, and renders the reverb if the tracks have not waited for
    /// it. What a lost processor has left may be half written, so nothing reads its tracks or its
    /// echoes again.
    fn mix(
        &mut self,
        cores: &mut impl for<'job> Cores<Job<'job>>,
        session: &Session,
        division: Division,
    ) {
        static SILENT: TrackAudio = TrackAudio::SILENT;

        let Parts {
            tracks,
            mixer,
            events,
            delay,
            reverb,
            ..
        } = &mut self.parts;
        let mut audio = [&SILENT; TRACKS];
        let mut refusals = 0_u32;
        for (number, track) in self.losses.playing(tracks) {
            if let Some(place) = audio.get_mut(number) {
                *place = track.audio();
            }
            let report = track.report();
            refusals = refusals.saturating_add(report.count(Fault::RefusedChange));
            if let Some(index) = TrackIndex::all().nth(number)
                && let Some(peak) = self.peaks.get_mut(number)
                && session.mixer().is_heard(index)
            {
                let [left, right] = report.peaks();
                *peak = peak.max(left).max(right);
            }
        }
        self.has_refused |= refusals > self.refusals;
        self.refusals = refusals;
        let performance = &self.performance;
        let mut lines = Lines::new(delay, reverb);
        let (mut sum, mut reverb) = mixer.works(&mut lines);
        let mut sum = || sum.run(audio, performance, events);
        if division.reverb() != ReverbPlace::SecondBesideSum || self.losses.reverb {
            sum();
        } else if self.losses.is_alone {
            reverb.run();
            sum();
        } else {
            let mut there = Job {
                tracks: None,
                reverb: Some(reverb),
            };
            if !cores.join(sum, &mut there) {
                self.losses.add([false; TRACKS], true);
            }
        }
        let echoes = if self.losses.reverb {
            Echoes::Lost
        } else {
            Echoes::Rendered
        };
        mixer.end(events, echoes, self.mixed);
    }

    /// Does what a finished block leads to.
    fn finish(&mut self, session: &mut Session) {
        let tracks = self.parts.tracks.iter().zip(self.losses.tracks);
        for ((index, (track, is_lost)), shown) in TrackIndex::all().zip(tracks).zip(&self.shown) {
            if is_lost {
                session.set_modulator_positions(index, [None; SLOTS]);
                session.set_shown_values(index, []);
            } else {
                let report = track.report();
                session.set_modulator_positions(index, *report.modulators());
                session.set_shown_values(index, shown.values(report.shown()));
            }
        }
        for (index, patch) in TrackIndex::all().zip(&mut *self.patches) {
            for change in self.parts.events.patch_changes(index) {
                self.kept.has_old_patch = true;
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

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::{boxed::Box, vec::Vec};

    use vave_seq::{ClipIndex, Command, Edit, Launch, LaunchQuantization, SceneIndex};
    use vave_ui::Time;

    use super::*;
    use crate::{
        changes::Modules,
        random_play::{Random, play},
    };

    struct Song {
        sound: Sound,
        /// Two projects, of which one is open.
        projects: Vec<(Session, Interface)>,
    }

    impl Song {
        /// Returns the demo as it plays, with these launches in its first scenes.
        fn new(launches: &[[Launch; TRACKS]]) -> Self {
            let breaks = Breaks::Computed(Box::leak(Box::new(ComputedBreaks::new())));
            let sound = Sound::new(Box::leak(Box::new(Memory::new())), breaks);
            let project = |_| {
                let mut session = Session::new();
                session.set_breaks(sound.breaks);
                vave_ui::fill_with_demo(&mut session).unwrap();
                for (scene, launches) in SceneIndex::all().zip(launches) {
                    for (track, launch) in TrackIndex::all().zip(launches) {
                        session.edit(&Edit::Launch(scene, track, *launch)).unwrap();
                    }
                }
                session.command(Command::Quantization(LaunchQuantization::Off));
                session.command(Command::Start);
                (session, Interface::new())
            };
            let projects = (0..2).map(project).collect();
            Self { sound, projects }
        }
    }

    fn launch(random: &mut Random) -> Launch {
        let clip = u8::try_from(random.below(3)).unwrap();
        let start = Launch::Start(ClipIndex::new(clip).unwrap());
        random.of(&[start, start, start, Launch::Stop])
    }

    /// One of two equal songs compares its patches with all values of the screens in each block,
    /// and both get the same controls. Clips and scenes start in the blocks in which knobs turn.
    #[test]
    fn a_turn_beside_a_launch_gives_the_same_bits_as_a_look_at_all_values() {
        let mut random = Random::new(3);
        let time = Time::from_millis(0);
        let launches = [(); 4].map(|()| [(); TRACKS].map(|()| launch(&mut random)));
        let mut songs = [Song::new(&launches), Song::new(&launches)];
        let scenes = SceneIndex::all().map(|index| *songs[0].projects[0].0.song().scene(index));
        let scenes = scenes.take(launches.len()).collect::<Vec<_>>();
        let (mut open, mut both, mut full, mut heard) = (0, 0_u32, 0_u32, false);
        for _ in 0..8_000 {
            if random.below(100) == 0 {
                open = 1 - open;
            }
            let mut events = Vec::new();
            for _ in 0..random.below(3) {
                play(&mut random, &mut |event| events.push(event));
            }
            let command = match random.below(8) {
                0 => {
                    let index = u8::try_from(random.below(4)).unwrap();
                    let track = TrackIndex::new(index).unwrap();
                    Some(Command::Launch(track, launch(&mut random)))
                }
                1 => {
                    let index = SceneIndex::new(u8::try_from(random.below(4)).unwrap());
                    let index = index.unwrap();
                    Some(Command::Scene(index, scenes[usize::from(index.number())]))
                }
                _ => None,
            };
            let results = songs.each_mut().map(|Song { sound, projects }| {
                let (session, interface) = &mut projects[open];
                for event in &events {
                    interface.handle(*event, session, time);
                }
                if let Some(command) = command {
                    session.command(command);
                }
                let mut frames = [[0; 2]; BLOCK_FRAMES as usize];
                sound.render(session, &mut frames);
                (
                    frames,
                    sound
                        .changes
                        .each_ref()
                        .map(|changes| changes.list().to_vec()),
                )
            });
            songs[1].sound.behind = [Behind {
                modules: Modules::ALL,
                modulators: true,
            }; TRACKS];
            let [turned, looked] = results;
            assert_eq!(turned.1, looked.1);
            assert!(turned.0 == looked.0, "the blocks differ");
            assert_eq!(songs[0].sound.patches, songs[1].sound.patches);
            heard |= turned.0 != [[0; 2]; BLOCK_FRAMES as usize];
            full += u32::from(turned.1.iter().any(|changes| changes.len() >= 20));
            let has_turn = turned.1.iter().any(|changes| !changes.is_empty());
            both += u32::from(has_turn && command.is_some());
        }
        assert!(
            heard && both > 200 && full > 20,
            "{both} blocks with a change and a launch, {full} with a full list"
        );
    }
}
