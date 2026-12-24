use core::hint::black_box;

use vave_dsp::drums::metal::Loops;
use vave_engine::{
    KIT, Recording, SampleFormat, TrackReport,
    context::TickContext,
    kit::{Kit, model_descriptor},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, SLOTS,
    Scope, SlotIndex, SongPosition, Source, TrackModulation,
};
use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, TICKS, Tuning};

use super::{BLOCKS, Block, TICK};
use crate::{Digest, Event, Memory, bits, dsp::THREE_BIT_SAMPLES, load::Stage, memory::Lent};

/// The hits that sound at once.
const HITS: usize = 4;

/// The number of blocks from one start of all hits to the next, as in the full load.
const BLOCKS_PER_BEAT: u32 = 4;

/// The entries of `Sample` with the dearest models.
const SNARE: u8 = 71;
const CYMBAL: u8 = 77;

/// The number of entries of `Sample`.
const SOUNDS: u8 = 81;

/// The distance between the numbers of the same parameter of two hits.
const PER_HIT: u8 = 16;

/// The parameters of each hit that move in every tick when all connections are used.
const MOVED: [u8; 8] = [1, 2, 3, 4, 8, 9, 10, 11];

/// The brightness and the decay of each hit, which move in a usual patch.
const USUAL: [u8; 2] = [2, 9];

const SAMPLE_RATE: f32 = 22_050.0;

/// A kit with its modulation and the block that it renders, which are too large for the
/// stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    modulation: TrackModulation,
    kit: Kit,
    block: Block,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            kit: Kit::new(),
            block: Block::SILENT,
        }
    }
}

/// Plays the dearest models while eight parameters of each hit move.
pub(super) fn run_models(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, [CYMBAL, SNARE, SNARE, SNARE], &MOVED, emit);
}

/// Plays the same hits while two parameters of each move.
pub(super) fn run_plain(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, [CYMBAL, SNARE, SNARE, SNARE], &USUAL, emit);
}

/// Plays four hits of a recording and a tone while eight parameters of each move.
pub(super) fn run_recordings(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, [0; HITS], &MOVED, emit);
}

/// Starts four hits at once that all replace a sounding one the second time. Before them
/// comes a block that no event reports, because the first tick of a new patch costs more than
/// any other.
fn run(memory: &mut Memory, sounds: [u8; HITS], moved: &[u8], emit: &mut dyn FnMut(Event)) {
    let Lent { state, line, .. } = memory.start::<State>();
    set_up(&mut state.modulation, sounds, moved);
    let (Some(loops), Some(recording)) = (line.first_chunk_mut(), recording()) else {
        return;
    };
    let context = (Loops::new(loops), &[recording][..]);
    render_block(state, context, &mut |_| {});
    for block in 0..BLOCKS {
        if block % BLOCKS_PER_BEAT == 0 {
            start_hits(state, block);
        }
        render_block(state, context, emit);
    }
}

#[inline(never)]
fn recording() -> Option<Recording<'static>> {
    let data = black_box(&THREE_BIT_SAMPLES);
    Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, 4040, 1).ok()
}

#[inline(never)]
fn set_up(modulation: &mut TrackModulation, sounds: [u8; HITS], moved: &[u8]) {
    change(
        modulation,
        PatchChange::Module(Place::Instrument, Some(&KIT)),
    );
    let kinds = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Random,
    ];
    for (slot, kind) in SlotIndex::all().zip(kinds.into_iter().cycle()) {
        let modulator = Modulator::new(kind, Scope::Track);
        change(modulation, PatchChange::Slot(slot, Some(modulator)));
    }
    for (hit, sound) in (0..).zip(sounds) {
        let first = PER_HIT * hit;
        set(modulation, first, Norm::for_choice(sound, SOUNDS));
        for number in 1..PER_HIT {
            if let Some(descriptor) = model_descriptor(sound, number) {
                set(modulation, first + number, descriptor.default_value());
            }
        }
    }
    connect(modulation, moved);
}

fn set(modulation: &mut TrackModulation, number: u8, value: Norm) {
    if let Some(parameter) = modulation.patch().parameter(Place::Instrument, number) {
        change(modulation, PatchChange::Base(parameter, value));
    }
}

fn change(modulation: &mut TrackModulation, change: PatchChange) {
    let result = modulation.apply(black_box(&change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
}

/// Moves the parameters `moved` of each hit, with one connection for each.
fn connect(modulation: &mut TrackModulation, moved: &[u8]) {
    let targets = (0_u8..4).flat_map(|hit| moved.iter().map(move |number| PER_HIT * hit + number));
    for (place, number) in ConnectionIndex::all().zip(targets) {
        if let Some(target) = modulation.patch().parameter(Place::Instrument, number)
            && let Some(slot) = SlotIndex::all().nth(usize::from(place.number()) % SLOTS)
            && let Ok(amount) = Amount::new(black_box(1500))
        {
            let connection = Connection::new(Source::Slot(slot), target, amount);
            change(modulation, PatchChange::Connection(place, Some(connection)));
        }
    }
}

/// Starts the hits in the first frames of the next block.
fn start_hits(
    State {
        modulation, kit, ..
    }: &mut State,
    block: u32,
) {
    for hit in (0_u8..).take(HITS) {
        if let (Ok(frame), Ok(number)) = (Frame::new(hit), NoteNumber::new(hit)) {
            let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
            let count = block + u32::from(hit);
            let note = NoteStart::new(frame, NoteId::new(hit.into()), number, pitch, count);
            kit.note_on(note, modulation);
        }
    }
}

#[inline(never)]
fn render_block(
    State {
        modulation,
        kit,
        block,
    }: &mut State,
    (loops, recordings): (Loops<'_>, &[Recording<'_>]),
    emit: &mut dyn FnMut(Event),
) {
    let Block { left, right } = block;
    let mut report = TrackReport::new();
    let (lefts, _) = left.as_chunks_mut::<TICK>();
    let (rights, _) = right.as_chunks_mut::<TICK>();
    emit(Event::BlockStart);
    for (left, right) in lefts.iter_mut().zip(rights).take(TICKS) {
        modulation.tick(SongPosition::START);
        emit(Event::StageEnd(Stage::Modulation));
        let context = TickContext::new(modulation, recordings, 0.0).with_loops(loops);
        kit.render(&context, &mut report, left, right);
        kit.finish_tick(modulation);
        emit(Event::StageEnd(Stage::Drums));
    }
    let mut digest = Digest::new();
    for sample in left.iter().chain(&*right) {
        digest.add(bits(*sample));
    }
    emit(Event::Result(digest.value()));
}
