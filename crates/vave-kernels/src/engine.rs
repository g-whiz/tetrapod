use core::hint::black_box;

use vave_engine::{SYNTHESIZER, TrackReport, context::TickContext, synthesizer::Synthesizer};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place, SLOTS,
    Scope, SlotIndex, Source, TrackModulation,
};
use vave_seq::{
    BLOCK_FRAMES, Event as TrackEvent, Frames, Level, LiveNote, MELODIC_EFFECTS, NoteNumber,
    NoteSource, Pitch, TickIndex, TrackIndex,
};

use crate::{Digest, Event, Kernel, Memory, bits, load::Stage, sequencer};

pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_instrument("synthesizer", |memory, emit| run(memory, VOICES, emit)),
    Kernel::from_instrument("synthesizer-unison", |memory, emit| run(memory, 1, emit)),
];

const BLOCKS: u32 = 8;

/// The number of blocks from one chord to the next, as in the full load.
const BLOCKS_PER_CHORD: u32 = 4;

const VOICES: u8 = 4;

/// The number of the parameter that lets one note play all voices.
const UNISON: u8 = 21;
const TICK: usize = vave_dsp::TICK_FRAMES as usize;
const BLOCK: usize = BLOCK_FRAMES as usize;

/// The parameters with a value for each voice.
const VOICE_PARAMETERS: [u8; 9] = [1, 3, 4, 5, 6, 8, 9, 19, 20];

/// The times and the sustain level of the envelope, and the time of the glide.
const TRACK_PARAMETERS: [u8; 5] = [10, 11, 12, 13, 16];

/// Values that differ from the defaults: a pulse beside the saw, and a long glide that
/// settles.
const SETTINGS: [(u8, Norm); 4] = [
    (2, Norm::ONE),
    (16, Norm::HALF),
    (17, Norm::ONE),
    (9, Norm::saturating(12_000)),
];

/// A synthesizer and the block that it renders, which are too large for the stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    synthesizer: Option<Synthesizer>,
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            synthesizer: None,
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
        }
    }
}

/// Plays chords of `notes` notes, or a note in unison if this is 1. Before them comes a block
/// that no event reports, because the first tick of a new patch costs more than any other.
fn run(memory: &mut Memory, notes: u8, emit: &mut dyn FnMut(Event)) {
    const EMPTY: TrackModulation = TrackModulation::new();
    let modulation = &mut memory.engine.track;
    *modulation = EMPTY;
    memory.sequencer.reset();
    set_up(modulation, &mut memory.sequencer);
    if notes == 1
        && let Some(unison) = modulation.patch().parameter(Place::Instrument, UNISON)
    {
        let item = PatchChange::Base(unison, Norm::ONE);
        change(modulation, &mut memory.sequencer, item);
    }
    create(&mut memory.synthesizer.synthesizer, modulation);
    memory.sequencer.next_block();
    render_block(
        &mut memory.synthesizer,
        modulation,
        &memory.sequencer,
        &mut |_| {},
    );
    for block in 0..BLOCKS {
        if block % BLOCKS_PER_CHORD == 0 {
            play_chord(&mut memory.sequencer, block, notes);
        }
        memory.sequencer.next_block();
        render_block(&mut memory.synthesizer, modulation, &memory.sequencer, emit);
    }
}

/// Makes the synthesizer in a function of its own, so that its copy on the stack is gone
/// before a block is rendered.
#[inline(never)]
fn create(synthesizer: &mut Option<Synthesizer>, modulation: &TrackModulation) {
    *synthesizer = Some(Synthesizer::new(modulation.patch()));
}

#[inline(never)]
fn set_up(modulation: &mut TrackModulation, state: &mut sequencer::State) {
    let mut apply = |item| change(modulation, state, item);
    apply(PatchChange::Module(
        Place::NoteEffects,
        Some(&MELODIC_EFFECTS),
    ));
    apply(PatchChange::Module(Place::Instrument, Some(&SYNTHESIZER)));
    let kinds = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Random,
    ];
    for (slot, kind) in SlotIndex::all().zip(kinds.into_iter().cycle()) {
        let modulator = Modulator::new(kind, Scope::Voice);
        apply(PatchChange::Slot(slot, Some(modulator)));
    }
    for (number, value) in SETTINGS {
        if let Some(parameter) = modulation.patch().parameter(Place::Instrument, number) {
            change(modulation, state, PatchChange::Base(parameter, value));
        }
    }
    connect(modulation, state);
}

fn change(modulation: &mut TrackModulation, state: &mut sequencer::State, change: PatchChange) {
    let result = modulation.apply(black_box(&change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
    let [patch, ..] = &mut state.patches;
    let _is_accepted = patch.apply(&change).is_ok();
}

/// Moves every parameter that a modulator can move, with all connections of the track, of
/// which half may go to parameters of the voices.
fn connect(modulation: &mut TrackModulation, state: &mut sequencer::State) {
    let of_voices = VOICE_PARAMETERS.into_iter().cycle().take(16);
    let targets = of_voices.chain(TRACK_PARAMETERS.into_iter().cycle());
    for (place, number) in ConnectionIndex::all().zip(targets) {
        if let Some(target) = modulation.patch().parameter(Place::Instrument, number)
            && let Some(slot) = SlotIndex::all().nth(usize::from(place.number()) % SLOTS)
            && let Ok(amount) = Amount::new(black_box(1500))
        {
            let connection = Connection::new(Source::Slot(slot), target, amount);
            let item = PatchChange::Connection(place, Some(connection));
            change(modulation, state, item);
        }
    }
}

/// Presses this number of keys at the start of the next block, whose notes take over all
/// voices.
fn play_chord(state: &mut sequencer::State, block: u32, notes: u8) {
    let start = block * u32::from(BLOCK_FRAMES);
    let is_first = block == 0;
    for key in 0..notes {
        let number = NoteNumber::new(if is_first { 45 } else { 57 } + 4 * key);
        if let (Ok(track), Ok(number)) = (TrackIndex::new(0), number) {
            let source = NoteSource::Key(key + if is_first { 0 } else { VOICES });
            let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
            let arrival = Frames::new(start + u32::from(key));
            let _is_full = state.sequencer.note_on(track, note, arrival).is_err();
        }
    }
}

#[inline(never)]
fn render_block(
    State {
        synthesizer,
        left,
        right,
    }: &mut State,
    modulation: &mut TrackModulation,
    state: &sequencer::State,
    emit: &mut dyn FnMut(Event),
) {
    let (Ok(track), Some(synthesizer)) = (TrackIndex::new(0), synthesizer) else {
        return;
    };
    let mut report = TrackReport::new();
    let (lefts, _) = left.as_chunks_mut::<TICK>();
    let (rights, _) = right.as_chunks_mut::<TICK>();
    emit(Event::BlockStart);
    for ((tick, left), right) in TickIndex::all().zip(lefts).zip(rights) {
        for event in state.output.events(track, tick) {
            match event {
                TrackEvent::NoteStart(start) => {
                    synthesizer.note_on(start, modulation);
                }
                TrackEvent::NoteEnd(end) => synthesizer.note_off(end, modulation),
                TrackEvent::Patch(change) => {
                    let _is_accepted = modulation.apply(&change).is_ok();
                }
                TrackEvent::Jump(position) => modulation.set_position(position),
                TrackEvent::ClipStart(start) => modulation.start_clip(start.origin()),
                TrackEvent::Segment(lane, segment) => modulation.set_segment(lane, segment),
            }
        }
        modulation.tick(state.output.position(tick));
        emit(Event::StageEnd(Stage::Modulation));
        let context = TickContext::new(modulation, &[], 0.0);
        synthesizer.render(&context, &mut report, left, right);
        synthesizer.finish_tick(modulation);
        emit(Event::StageEnd(Stage::Synthesizer));
    }
    let mut digest = Digest::new();
    for sample in left.iter().chain(&*right) {
        digest.add(bits(*sample));
    }
    emit(Event::Result(digest.value()));
}
