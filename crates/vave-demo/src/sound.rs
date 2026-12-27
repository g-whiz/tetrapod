use core::{fmt, mem};

use static_cell::{ConstStaticCell, StaticCell};
use vave_dsp::TICK_FRAMES;
use vave_engine::{
    Recording, SAMPLER, SYNTHESIZER, TrackReport, context::TickContext, sampler::Sampler,
    synthesizer::Synthesizer,
};
use vave_mod::{ModuleDescriptor, Norm, Patch, PatchChange, Place, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, EditError, Event, MELODIC_EFFECTS, NoteStart, TRACKS, TickIndex,
    TrackIndex,
};
use vave_ui::{Session, fill_with_demo};

use crate::{
    breaks,
    bus::{Bus, Lines, ReverbLine},
    drums::{Hit, KIT, Recipe},
};

/// A sample of 24 bits for the left and the right channel.
pub type Frame = [i32; 2];

const TICK: usize = TICK_FRAMES as usize;
/// The numbers of a closed and an open hi-hat in the kit.
const HATS: (usize, usize) = (3, 4);

/// Settings of the synthesizer, as numbers of parameters with their values.
type Settings = [(u8, Norm); 11];

type Module = (Place, &'static ModuleDescriptor);
/// The modules of a synthesizer track.
const MELODIC: [Module; 2] = [
    (Place::NoteEffects, &MELODIC_EFFECTS),
    (Place::Instrument, &SYNTHESIZER),
];

type Breaks = [Recording<'static>; breaks::COUNT];

const fn settings(
    second: (u8, u16),
    [cutoff, resonance]: [u16; 2],
    times: [u16; 4],
    voices: u8,
    level: u16,
) -> Settings {
    let [attack, decay, sustain, release] = times;
    [
        (0, Norm::for_choice(0, 2)),
        (2, Norm::for_choice(second.0, 2)),
        (4, Norm::saturating(second.1)),
        (8, Norm::saturating(cutoff)),
        (9, Norm::saturating(resonance)),
        (10, Norm::saturating(attack)),
        (11, Norm::saturating(decay)),
        (12, Norm::saturating(sustain)),
        (13, Norm::saturating(release)),
        (14, Norm::for_choice(voices - 1, 4)),
        (19, Norm::saturating(level)),
    ]
}

/// A saw with a pulse an octave below, through a filter at 700 Hz.
const BASS: Settings = settings(
    (1, 8_192),
    [16_866, 8_217],
    [463, 6_130, 19_661, 2_538],
    1,
    28_399,
);
/// Two saws that are slightly apart, with a slow attack, through a filter at 1,800 Hz.
const PADS: Settings = settings(
    (0, 16_439),
    [21_345, 2_516],
    [5_181, 10_362, 26_214, 9_268],
    4,
    24_030,
);

/// Everything that a [`Sound`] keeps outside of the stack.
///
/// A program holds it in a static and lends it to one [`Sound`].
pub struct Memory {
    patches: StaticCell<[Patch; TRACKS]>,
    output: StaticCell<BlockOutput>,
    bass: StaticCell<TrackModulation>,
    pads: StaticCell<TrackModulation>,
    chops: StaticCell<TrackModulation>,
    lines: ConstStaticCell<Lines>,
    kit: StaticCell<[Hit; KIT.len()]>,
    first_break: ConstStaticCell<breaks::Data>,
    second_break: ConstStaticCell<breaks::Data>,
    room: ConstStaticCell<breaks::Line>,
    breaks: StaticCell<Breaks>,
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
            bass: StaticCell::new(),
            pads: StaticCell::new(),
            chops: StaticCell::new(),
            lines: ConstStaticCell::new(Lines::new()),
            kit: StaticCell::new(),
            first_break: ConstStaticCell::new(breaks::EMPTY),
            second_break: ConstStaticCell::new(breaks::EMPTY),
            room: ConstStaticCell::new([0.0; _]),
            breaks: StaticCell::new(),
            sampler: StaticCell::new(),
            synthesizers: [const { StaticCell::new() }; 2],
            bus: StaticCell::new(),
        }
    }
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
fn output(cell: &'static StaticCell<BlockOutput>) -> &'static mut BlockOutput {
    cell.init_with(BlockOutput::new)
}

#[inline(never)]
fn modulation(cell: &'static StaticCell<TrackModulation>) -> &'static mut TrackModulation {
    cell.init_with(TrackModulation::new)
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
/// use vave_demo::{Memory, Sound};
/// use vave_ui::Session;
///
/// static MEMORY: Memory = Memory::new();
/// let (mut sound, mut session) = (Sound::new(&MEMORY), Session::new());
/// let mut frames = [[1; 2]; 128];
/// sound.render(&mut session, &mut frames);
/// assert_eq!(frames, [[0; 2]; 128]);
/// ```
#[derive(Debug)]
pub struct Sound {
    patches: &'static mut [Patch; TRACKS],
    output: &'static mut BlockOutput,
    kit: &'static mut [Hit; KIT.len()],
    breaks: Option<&'static Breaks>,
    chopped: Chopped,
    melodic: [Melodic; 2],
    bus: &'static mut Bus,
    has_refused: bool,
    /// Whether the meters skip the next block, so that they fall at half the rate.
    skips_meters: bool,
}

impl Sound {
    /// Creates the sounds of the demo project.
    ///
    /// # Panics
    ///
    /// Panics if another value has already used `memory`.
    #[must_use]
    pub fn new(memory: &'static Memory) -> Self {
        let patches = patches(&memory.patches);
        let bass = modulation(&memory.bass);
        let pads = modulation(&memory.pads);
        let chops = modulation(&memory.chops);
        let [_, chop_patch, bass_patch, pad_patch] = patches;
        let [bass_cell, pad_cell] = &memory.synthesizers;
        let is_bass_set = set_up(bass, bass_patch, &MELODIC, &BASS);
        let are_pads_set = set_up(pads, pad_patch, &MELODIC, &PADS);
        let are_chops_set = set_up(chops, chop_patch, &[(Place::Instrument, &SAMPLER)], &[]);
        let breaks = compute_breaks(memory);
        let melodic = [(bass, bass_cell, 1), (pads, pad_cell, 4)];
        Self {
            kit: hits(&memory.kit, KIT),
            has_refused: !(is_bass_set && are_pads_set && are_chops_set && breaks.is_some()),
            breaks,
            chopped: Chopped {
                sampler: memory.sampler.init(Sampler::new(chops.patch())),
                modulation: chops,
            },
            melodic: melodic.map(|(modulation, cell, voices)| Melodic {
                synthesizer: synthesizer(cell, modulation.patch()),
                modulation,
                voices,
            }),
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
    /// Panics if another value has already used `memory`.
    pub fn with_demo(
        memory: &'static Memory,
        session: &mut Session,
    ) -> (Self, Result<(), EditError>) {
        let sound = Self::new(memory);
        session.set_breaks(sound.breaks());
        let filled = fill_with_demo(session);
        (sound, filled)
    }

    /// Returns the breaks for [`Session::set_breaks`](vave_ui::Session::set_breaks).
    #[must_use]
    pub fn breaks(&self) -> &'static [Recording<'static>] {
        self.breaks.map_or(&[], |breaks| breaks)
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

    /// Gives the memory of the reverb to something else that runs in place of these sounds.
    /// They play without a reverb from then on, and the next call returns nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_demo::{Memory, Sound};
    ///
    /// static MEMORY: Memory = Memory::new();
    /// let mut sound = Sound::new(&MEMORY);
    /// assert!(sound.take_reverb_line().is_some());
    /// assert!(sound.take_reverb_line().is_none());
    /// ```
    pub const fn take_reverb_line(&mut self) -> Option<&'static mut ReverbLine> {
        self.bus.take_reverb_line()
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
            for (tick, frames) in TickIndex::all().zip(block.as_chunks_mut::<TICK>().0) {
                self.render_tick(tick);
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

    fn render_tick(&mut self, tick: TickIndex) {
        for (number, track) in TrackIndex::all().enumerate() {
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            let events = self.output.events(track, tick);
            match number {
                0 => {
                    for note in starts(events) {
                        start_hit(self.kit, usize::from(note.number().number()), note);
                    }
                    for hit in &mut *self.kit {
                        hit.add(&mut left, &mut right);
                    }
                }
                1 => {
                    let breaks = self.breaks.map_or(&[][..], |breaks| breaks);
                    self.has_refused |= !self.chopped.take(events, breaks);
                    self.chopped.modulation.tick(self.output.position(tick));
                    self.chopped.render(breaks, &mut left, &mut right);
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

fn starts(events: impl Iterator<Item = Event>) -> impl Iterator<Item = NoteStart> {
    events.filter_map(|event| match event {
        Event::NoteStart(note) => Some(note),
        _ => None,
    })
}

fn start_hit(hits: &mut [Hit], number: usize, note: NoteStart) {
    let (closed, open) = HATS;
    if number == closed
        && let Some(open) = hits.get_mut(open)
    {
        open.choke();
    }
    if let Some(hit) = hits.get_mut(number) {
        hit.start(note);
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

#[inline(never)]
fn compute_breaks(memory: &'static Memory) -> Option<&'static Breaks> {
    let line = memory.room.take();
    let [first, second] = &breaks::PATTERNS;
    let first = breaks::compute(first, memory.first_break.take(), line).ok()?;
    let second = breaks::compute(second, memory.second_break.take(), line).ok()?;
    Some(memory.breaks.init([first, second]))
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
        left: &mut [f32; TICK],
        right: &mut [f32; TICK],
    ) {
        let context = TickContext::new(self.modulation, breaks, 0.0);
        let mut report = TrackReport::new();
        self.sampler.render(&context, &mut report, left, right);
        self.sampler.finish_tick(self.modulation);
    }
}

impl Melodic {
    /// Returns whether the instrument accepted every change.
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
