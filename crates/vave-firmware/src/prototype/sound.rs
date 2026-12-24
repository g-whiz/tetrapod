//! Plays the four tracks of a session.

use fm1::audio::Block;
use static_cell::{ConstStaticCell, StaticCell};
use vave_dsp::TICK_FRAMES;
use vave_engine::{SYNTHESIZER, TrackReport, context::TickContext, synthesizer::Synthesizer};
use vave_mod::{Norm, Patch, PatchChange, Place, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Event, MELODIC_EFFECTS, NoteStart, TRACKS, TickIndex, TrackIndex,
};
use vave_ui::Session;

use crate::{
    drums::{BREAK, CHOPS, Hit, KIT, Recipe},
    mixer::Bus,
};

const BLOCKS: usize = 2;
/// The number of frames that the output takes at once.
pub(crate) const FRAMES: usize = BLOCKS * BLOCK_FRAMES as usize;
/// The samples that the output takes at once.
pub(crate) type Samples = Block<FRAMES>;

const TICK: usize = TICK_FRAMES as usize;
/// The numbers of a closed and an open hi-hat in the kit.
const HATS: (usize, usize) = (3, 4);

/// Settings of the synthesizer, as numbers of parameters with their values.
type Settings = [(u8, Norm); 11];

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

/// The parts that are too large for the stack, even for a moment.
struct Memory {
    patches: [Patch; TRACKS],
    output: BlockOutput,
    modulations: [TrackModulation; 2],
}

static MEMORY: ConstStaticCell<Memory> = ConstStaticCell::new(Memory {
    patches: [const { Patch::new() }; TRACKS],
    output: BlockOutput::new(),
    modulations: [const { TrackModulation::new() }; 2],
});

static KIT_HITS: StaticCell<[Hit; KIT.len()]> = StaticCell::new();
static BREAK_HITS: StaticCell<[Hit; BREAK.len()]> = StaticCell::new();
static SYNTHESIZERS: [StaticCell<Synthesizer>; 2] = [const { StaticCell::new() }; 2];
static BUS: StaticCell<Bus> = StaticCell::new();

// Each of these functions keeps its temporary copies off the stack of its caller.
#[inline(never)]
fn hits<const COUNT: usize>(
    cell: &'static StaticCell<[Hit; COUNT]>,
    recipes: [Recipe; COUNT],
) -> &'static mut [Hit; COUNT] {
    let mut seeds = 1..;
    cell.init_with(|| recipes.map(|recipe| Hit::new(recipe, seeds.next().unwrap_or_default())))
}

#[inline(never)]
fn synthesizer(cell: &'static StaticCell<Synthesizer>, patch: &Patch) -> &'static mut Synthesizer {
    cell.init_with(|| Synthesizer::new(patch))
}

#[inline(never)]
fn bus() -> &'static mut Bus {
    BUS.init_with(Bus::new)
}

struct Melodic {
    modulation: &'static mut TrackModulation,
    synthesizer: &'static mut Synthesizer,
    voices: u8,
}

pub(crate) struct Sound {
    patches: &'static mut [Patch; TRACKS],
    output: &'static mut BlockOutput,
    kit: &'static mut [Hit; KIT.len()],
    chops: &'static mut [Hit; BREAK.len()],
    melodic: [Melodic; 2],
    bus: &'static mut Bus,
}

impl Sound {
    pub(crate) fn new() -> Self {
        let Memory {
            patches,
            output,
            modulations: [bass, pads],
        } = MEMORY.take();
        let [_, _, bass_patch, pad_patch] = patches;
        let [bass_cell, pad_cell] = &SYNTHESIZERS;
        set_up(bass, bass_patch, BASS);
        set_up(pads, pad_patch, PADS);
        let melodic = [(bass, bass_cell, 1), (pads, pad_cell, 4)];
        Self {
            kit: hits(&KIT_HITS, KIT),
            chops: hits(&BREAK_HITS, BREAK),
            melodic: melodic.map(|(modulation, cell, voices)| Melodic {
                synthesizer: synthesizer(cell, modulation.patch()),
                modulation,
                voices,
            }),
            bus: bus(),
            patches,
            output,
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        self.bus.set_volume(volume);
    }

    /// Takes a voice away from the pads, because the sound does not finish in time.
    pub(crate) fn drop_voice(&mut self) {
        let [_, pads] = &mut self.melodic;
        pads.voices = pads.voices.saturating_sub(1).max(1);
        pads.synthesizer.limit_voices(pads.voices, pads.modulation);
    }

    pub(crate) fn render(&mut self, session: &mut Session, block: &mut Samples) {
        let (blocks, _) = block.as_chunks_mut::<{ BLOCK_FRAMES as usize }>();
        for block in blocks {
            session.next_block(self.patches, self.output);
            self.bus.follow(session.mixer());
            for (tick, frames) in TickIndex::all().zip(block.as_chunks_mut::<TICK>().0) {
                self.render_tick(tick);
                let [left, right] = self.bus.finish();
                for ((frame, left), right) in frames.iter_mut().zip(left).zip(right) {
                    *frame = [to_sample(left), to_sample(right)];
                }
            }
        }
        self.bus.show_peaks(session);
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
                    for note in starts(events) {
                        let chop = CHOPS.get(usize::from(note.number().number()));
                        for hit in chop.into_iter().flatten().flatten() {
                            start_hit(self.chops, *hit, note);
                        }
                    }
                    for hit in &mut *self.chops {
                        hit.add(&mut left, &mut right);
                    }
                }
                _ => {
                    if let Some(melodic) = self.melodic.get_mut(number - 2) {
                        melodic.take(events);
                        melodic.modulation.tick(self.output.position(tick));
                        melodic.render(&mut left, &mut right);
                    }
                }
            }
            self.bus.add(track, &mut left, &mut right);
        }
    }
}

/// Gives a track a synthesizer with these settings.
fn set_up(modulation: &mut TrackModulation, patch: &mut Patch, settings: Settings) {
    let mut apply = |modulation: &mut TrackModulation, change: PatchChange| {
        if modulation.apply(&change).is_err() || patch.apply(&change).is_err() {
            crate::emulator_log::write_line("vave-prototype: a setting is refused");
        }
    };
    for (place, module) in [
        (Place::NoteEffects, &MELODIC_EFFECTS),
        (Place::Instrument, &SYNTHESIZER),
    ] {
        apply(modulation, PatchChange::Module(place, Some(module)));
    }
    for (number, value) in settings {
        if let Some(parameter) = modulation.patch().parameter(Place::Instrument, number) {
            apply(modulation, PatchChange::Base(parameter, value));
        }
    }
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

impl Melodic {
    fn take(&mut self, events: impl Iterator<Item = Event>) {
        for event in events {
            match event {
                Event::NoteStart(start) => {
                    self.synthesizer.note_on(start, self.modulation);
                }
                Event::NoteEnd(end) => self.synthesizer.note_off(end, self.modulation),
                Event::Patch(change) => {
                    if self.modulation.apply(&change).is_err() {
                        crate::emulator_log::write_line("vave-prototype: a change is refused");
                    }
                }
                Event::Jump(position) => self.modulation.set_position(position),
                Event::ClipStart(start) => self.modulation.start_clip(start.origin()),
                Event::Segment(lane, segment) => self.modulation.set_segment(lane, segment),
            }
        }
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
