use core::{fmt, mem};

use static_cell::{ConstStaticCell, StaticCell};
use vave_dsp::{SAMPLE_RATE, TICK_FRAMES};
use vave_engine::{
    Recording, SAMPLER, SYNTHESIZER, TrackReport, context::TickContext, sampler::Sampler,
    synthesizer::Synthesizer,
};
use vave_mod::{ModuleDescriptor, Norm, Patch, PatchChange, Place, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, EditError, Event, MELODIC_EFFECTS, NoteStart, TRACKS, TickIndex,
    TrackIndex,
};
use vave_ui::{HitIndex, Interface, KitSound, ProjectMemory, Session, Sounds, SynthesizerSound};

use crate::{
    breaks,
    bus::{Bus, Lines},
    drums::{Hit, KIT, Recipe},
    recorded,
};

/// A sample of 24 bits for the left and the right channel.
pub type Frame = [i32; 2];

const TICK: usize = TICK_FRAMES as usize;

/// Stretches the bars of a break to the tempo of the song by their speed.
const FOLLOWS_TEMPO: [(u8, Norm); 1] = [(0, Norm::for_choice(1, 2))];

type Module = (Place, &'static ModuleDescriptor);
/// The modules of a synthesizer track.
const MELODIC: [Module; 2] = [
    (Place::NoteEffects, &MELODIC_EFFECTS),
    (Place::Instrument, &SYNTHESIZER),
];

/// Everything that a [`Sound`] keeps outside of the stack.
///
/// A program holds it in a static and lends it to one [`Sound`]. All of its bytes are zero at
/// first, so an image does not store them.
pub struct Memory {
    patches: StaticCell<[Patch; TRACKS]>,
    output: StaticCell<BlockOutput>,
    chops: StaticCell<TrackModulation>,
    modulations: [StaticCell<TrackModulation>; 2],
    lines: ConstStaticCell<Lines>,
    kit: StaticCell<[Hit; KIT.len()]>,
    recorded: StaticCell<[Recording<'static>; recorded::COUNT]>,
    sampler: StaticCell<Sampler>,
    synthesizers: [StaticCell<Synthesizer>; 2],
    bus: StaticCell<Bus>,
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
    /// copy on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            patches: StaticCell::new(),
            output: StaticCell::new(),
            chops: StaticCell::new(),
            modulations: [const { StaticCell::new() }; 2],
            lines: ConstStaticCell::new(Lines::new()),
            kit: StaticCell::new(),
            recorded: StaticCell::new(),
            sampler: StaticCell::new(),
            synthesizers: [const { StaticCell::new() }; 2],
            bus: StaticCell::new(),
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
fn hits<const COUNT: usize>(
    cell: &'static StaticCell<[Hit; COUNT]>,
    recipes: [Recipe; COUNT],
) -> &'static mut [Hit; COUNT] {
    let mut seeds = 1..;
    cell.init_with(|| recipes.map(|recipe| Hit::new(recipe, seeds.next().unwrap_or_default())))
}

#[inline(never)]
fn patches(cell: &'static StaticCell<[Patch; TRACKS]>) -> &'static mut [Patch; TRACKS] {
    cell.init_with(|| [const { Patch::new() }; TRACKS])
}

#[inline(never)]
fn modulation(cell: &'static StaticCell<TrackModulation>) -> &'static mut TrackModulation {
    cell.init_with(TrackModulation::new)
}

#[inline(never)]
fn output(cell: &'static StaticCell<BlockOutput>) -> &'static mut BlockOutput {
    cell.init_with(BlockOutput::new)
}

#[inline(never)]
fn sampler(cell: &'static StaticCell<Sampler>, patch: &Patch) -> &'static mut Sampler {
    cell.init_with(|| Sampler::new(patch))
}

#[inline(never)]
fn synthesizer(cell: &'static StaticCell<Synthesizer>, patch: &Patch) -> &'static mut Synthesizer {
    let synthesizer = cell.init_with(|| Synthesizer::EMPTY);
    synthesizer.follow(patch);
    synthesizer
}

#[inline(never)]
fn bus(cell: &'static StaticCell<Bus>, lines: &'static mut Lines) -> &'static mut Bus {
    cell.init_with(|| Bus::new(lines))
}

#[derive(Debug)]
struct Chopped {
    modulation: &'static mut TrackModulation,
    sampler: &'static mut Sampler,
}

#[derive(Debug)]
struct Melodic {
    modulation: &'static mut TrackModulation,
    synthesizer: &'static mut Synthesizer,
    voices: u8,
}

/// The four tracks and the mixer.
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
    patches: &'static mut [Patch; TRACKS],
    output: &'static mut BlockOutput,
    kit: &'static mut [Hit; KIT.len()],
    breaks: &'static [Recording<'static>],
    chopped: Chopped,
    melodic: [Melodic; 2],
    /// The values that the instruments have at present.
    sounds: Sounds,
    bus: &'static mut Bus,
    has_refused: bool,
    /// Whether the meters skip the next block, so that they fall at half the rate.
    skips_meters: bool,
}

impl Sound {
    /// Creates the sounds of the demo project. If the file with the breaks is another one, the
    /// sampler has none, and [`take_refusal`](Self::take_refusal) tells it.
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
        Self::with(memory, breaks.unwrap_or_default(), breaks.is_none())
    }

    /// Creates the sounds of the demo project with the breaks of the firmware. `data` is the
    /// content of their file. Returns `None` if it is another one.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `memory`.
    #[must_use]
    pub fn with_breaks(memory: &'static Memory, data: &'static [u8]) -> Option<Self> {
        Some(Self::with(memory, read(memory, data)?, false))
    }

    #[inline(never)]
    fn with(
        memory: &'static Memory,
        breaks: &'static [Recording<'static>],
        has_refused: bool,
    ) -> Self {
        let patches = patches(&memory.patches);
        let chops = modulation(&memory.chops);
        let [bass, pads] = memory.modulations.each_ref().map(modulation);
        let [_, chop_patch, melodic_patches @ ..] = patches;
        let mut is_set = true;
        is_set &= set_up(
            chops,
            chop_patch,
            &[(Place::Instrument, &SAMPLER)],
            &FOLLOWS_TEMPO,
        );
        let sounds = Sounds::new();
        for ((modulation, patch), track) in [&mut *bass, &mut *pads]
            .into_iter()
            .zip(melodic_patches)
            .zip(TrackIndex::all().skip(2))
        {
            is_set &= set_up(modulation, patch, &MELODIC, &[]);
            if let Some(sound) = sounds.synthesizer(track) {
                is_set &= shape(modulation, patch, sound);
            }
        }
        let [bass_cell, pad_cell] = &memory.synthesizers;
        let melodic = [(bass, bass_cell, 1), (pads, pad_cell, 4)];
        Self {
            kit: hits(&memory.kit, KIT),
            has_refused: has_refused || !is_set,
            breaks,
            chopped: Chopped {
                sampler: sampler(&memory.sampler, chops.patch()),
                modulation: chops,
            },
            melodic: melodic.map(|(modulation, cell, voices)| Melodic {
                synthesizer: synthesizer(cell, modulation.patch()),
                modulation,
                voices,
            }),
            sounds,
            bus: bus(&memory.bus, memory.lines.take()),
            patches,
            output: output(&memory.output),
            skips_meters: false,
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
        session.set_breaks(sound.breaks());
        let filled = vave_ui::fill_with_demo(session);
        (sound, filled)
    }

    /// Returns the breaks for [`Session::set_breaks`](vave_ui::Session::set_breaks).
    #[must_use]
    pub const fn breaks(&self) -> &'static [Recording<'static>] {
        self.breaks
    }

    /// Fills a new session with the demo as the first of four projects, whose changes are
    /// not lost without a question.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_demo::{Breaks, ComputedBreaks, Memory, Sound};
    /// use vave_ui::{Interface, ProjectMemory, Session};
    ///
    /// static MEMORY: Memory = Memory::new();
    /// static BREAKS: ComputedBreaks = ComputedBreaks::new();
    /// let sound = Sound::new(&MEMORY, Breaks::Computed(&BREAKS));
    /// let mut session = Session::new();
    /// let (mut interface, mut projects) = (Interface::new(), ProjectMemory::new());
    /// sound.set_up(&mut session, &mut interface, &mut projects)?;
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`EditError`] if the demo does not fit into a song.
    pub fn set_up(
        &self,
        session: &mut Session,
        interface: &mut Interface,
        projects: &mut ProjectMemory,
    ) -> Result<(), EditError> {
        session.set_breaks(self.breaks);
        vave_ui::fill_with_demo(session)?;
        projects.offer(interface, session);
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

    /// Sets the volume of both channels, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.bus.set_volume(volume);
    }

    /// Gives the memory of the delay and the reverb to something else that runs in place of
    /// these sounds. They play without both effects from then on, and the next call returns nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_demo::{Breaks, ComputedBreaks, Memory, Sound};
    ///
    /// static MEMORY: Memory = Memory::new();
    /// static BREAKS: ComputedBreaks = ComputedBreaks::new();
    /// let mut sound = Sound::new(&MEMORY, Breaks::Computed(&BREAKS));
    /// assert!(sound.take_lines().is_some());
    /// assert!(sound.take_lines().is_none());
    /// ```
    pub const fn take_lines(&mut self) -> Option<&'static mut Lines> {
        self.bus.take_lines()
    }

    /// Takes a voice away from the pads, down to one, when the sound does not finish
    /// in time.
    pub fn drop_voice(&mut self) {
        let [_, pads] = &mut self.melodic;
        pads.voices = pads.voices.saturating_sub(1).max(1);
        pads.synthesizer.limit_voices(pads.voices, pads.modulation);
    }

    /// Replaces `frames` with the next ones, and moves the song and its meters on.
    ///
    /// The function works in blocks of [`BLOCK_FRAMES`] frames, and leaves a rest that
    /// is smaller as it was. It is safe to call in the audio path.
    pub fn render(&mut self, session: &mut Session, frames: &mut [Frame]) {
        for block in frames.as_chunks_mut::<{ BLOCK_FRAMES as usize }>().0 {
            session.next_block(self.patches, self.output);
            self.bus.follow(session.mixer());
            if self.chopped.sampler.chops_mut() != session.chops() {
                self.chopped.sampler.chops_mut().clone_from(session.chops());
            }
            if self.sounds != *session.sounds() {
                self.follow_sounds(session.sounds());
            }
            let tempo = f32::from(session.tempo().hundredths()) / (100.0 * 60.0 * SAMPLE_RATE);
            for (tick, frames) in TickIndex::all().zip(block.as_chunks_mut::<TICK>().0) {
                self.render_tick(tick, tempo);
                let [left, right] = self.bus.finish();
                for ((frame, left), right) in frames.iter_mut().zip(left).zip(right) {
                    *frame = [to_sample(left), to_sample(right)];
                }
            }
            if self.skips_meters {
                self.bus.show_peaks(session);
            }
            self.skips_meters = !self.skips_meters;
        }
    }

    #[inline(never)]
    fn follow_sounds(&mut self, sounds: &Sounds) {
        let tracks = TrackIndex::all().zip(&mut *self.patches).skip(2);
        for (melodic, (track, patch)) in self.melodic.iter_mut().zip(tracks) {
            if let Some(sound) = sounds.synthesizer(track)
                && self.sounds.synthesizer(track) != Some(sound)
            {
                self.has_refused |= !shape(melodic.modulation, patch, sound);
            }
        }
        if self.sounds.kit() != sounds.kit() {
            for ((number, recipe), hit) in HitIndex::all().zip(&KIT).zip(&mut *self.kit) {
                if !sounds.kit().is_same_hit(self.sounds.kit(), number) {
                    hit.shape(recipe, number, sounds.kit());
                }
            }
        }
        self.sounds.clone_from(sounds);
    }

    fn render_tick(&mut self, tick: TickIndex, tempo: f32) {
        for (number, track) in TrackIndex::all().enumerate() {
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            let events = self.output.events(track, tick);
            match number {
                0 => {
                    for note in starts(events) {
                        start_hit(self.kit, self.sounds.kit(), note);
                    }
                    for hit in &mut *self.kit {
                        hit.add(&mut left, &mut right);
                    }
                }
                1 => {
                    let breaks = self.breaks;
                    self.has_refused |= !self.chopped.take(events, breaks);
                    self.chopped.modulation.tick(self.output.position(tick));
                    self.chopped.render(breaks, tempo, &mut left, &mut right);
                }
                _ => {
                    if let Some(melodic) = self.melodic.get_mut(number - 2) {
                        self.has_refused |= !melodic.take(events);
                        melodic.modulation.tick(self.output.position(tick));
                        melodic.render(&mut left, &mut right);
                    }
                }
            }
            self.bus.add(track, &mut left, &mut right);
        }
    }
}

/// Gives a track an instrument with these settings, and returns whether it accepted
/// all of them.
fn set_up(
    modulation: &mut TrackModulation,
    patch: &mut Patch,
    modules: &[Module],
    settings: &[(u8, Norm)],
) -> bool {
    let mut is_accepted = true;
    let mut apply = |modulation: &mut TrackModulation, change: PatchChange| {
        is_accepted &= modulation.apply(&change).is_ok() && patch.apply(&change).is_ok();
    };
    for &(place, module) in modules {
        apply(modulation, PatchChange::Module(place, Some(module)));
    }
    for &(number, value) in settings {
        if let Some(parameter) = modulation.patch().parameter(Place::Instrument, number) {
            apply(modulation, PatchChange::Base(parameter, value));
        }
    }
    is_accepted
}

/// Gives a synthesizer the values of a sound, and returns whether it accepted all of them.
fn shape(modulation: &mut TrackModulation, patch: &mut Patch, sound: &SynthesizerSound) -> bool {
    let mut is_accepted = true;
    for (number, value) in sound.parameters() {
        if let Some(parameter) = patch.parameter(Place::Instrument, number)
            && patch.base(parameter) != value
        {
            let change = PatchChange::Base(parameter, value);
            is_accepted &= modulation.apply(&change).is_ok() && patch.apply(&change).is_ok();
        }
    }
    is_accepted
}

fn starts(events: impl Iterator<Item = Event>) -> impl Iterator<Item = NoteStart> {
    events.filter_map(|event| match event {
        Event::NoteStart(note) => Some(note),
        _ => None,
    })
}

/// Starts a hit, and ends the others in its choke group. A note without a hit is silent.
fn start_hit(hits: &mut [Hit], kit: &KitSound, note: NoteStart) {
    let Some(number) = HitIndex::new(note.number().number()) else {
        return;
    };
    let group = kit.choke_group(number);
    for (other, hit) in HitIndex::all().zip(hits) {
        if other == number {
            hit.start(note);
        } else if group.is_some() && kit.choke_group(other) == group {
            hit.choke();
        }
    }
}

/// Passes on what does not start or end a note, and returns whether it was accepted.
fn follow(modulation: &mut TrackModulation, event: Event) -> bool {
    match event {
        Event::Patch(change) => return modulation.apply(&change).is_ok(),
        Event::Jump(position) => modulation.set_position(position),
        Event::ClipStart(start) => modulation.start_clip(start.origin()),
        Event::Segment(lane, segment) => modulation.set_segment(lane, segment),
        Event::NoteStart(_) | Event::NoteEnd(_) => {}
    }
    true
}

fn read(memory: &'static Memory, data: &'static [u8]) -> Option<&'static [Recording<'static>]> {
    let recordings = recorded::read(data)?;
    Some(memory.recorded.init(recordings))
}

impl Chopped {
    /// Returns whether the sampler accepted every change.
    fn take(&mut self, events: impl Iterator<Item = Event>, breaks: &[Recording<'_>]) -> bool {
        let mut is_accepted = true;
        for event in events {
            match event {
                Event::NoteStart(start) => {
                    self.sampler.note_on(start, breaks, self.modulation);
                }
                Event::NoteEnd(end) => self.sampler.note_off(end, self.modulation),
                event => is_accepted &= follow(self.modulation, event),
            }
        }
        is_accepted
    }

    fn render(
        &mut self,
        breaks: &[Recording<'_>],
        quarter_notes_per_frame: f32,
        left: &mut [f32; TICK],
        right: &mut [f32; TICK],
    ) {
        let context = TickContext::new(self.modulation, breaks, quarter_notes_per_frame);
        let mut report = TrackReport::new();
        self.sampler.render(&context, &mut report, left, right);
        self.sampler.finish_tick(self.modulation);
    }
}

impl Melodic {
    /// Returns whether the instrument accepted every change.
    #[inline(never)]
    fn take(&mut self, events: impl Iterator<Item = Event>) -> bool {
        let mut is_accepted = true;
        for event in events {
            match event {
                Event::NoteStart(start) => {
                    self.synthesizer.note_on(start, self.modulation);
                }
                Event::NoteEnd(end) => self.synthesizer.note_off(end, self.modulation),
                event => is_accepted &= follow(self.modulation, event),
            }
        }
        is_accepted
    }

    fn render(&mut self, left: &mut [f32; TICK], right: &mut [f32; TICK]) {
        let context = TickContext::new(self.modulation, &[], 0.0);
        let mut report = TrackReport::new();
        self.synthesizer.render(&context, &mut report, left, right);
        self.synthesizer.finish_tick(self.modulation);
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
