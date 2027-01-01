mod endings;
mod inserts;
pub(crate) mod kit;
pub(crate) mod mixer;
mod plan;
mod sampler;
pub(crate) mod song;
mod waveform;

use core::hint::black_box;

use vave_engine::{
    Recording, SYNTHESIZER, TickBuffer, TrackReport, context::TickContext, overload::TrackPlan,
    sampler::Sampler, synthesizer::Synthesizer,
};
use vave_mod::{
    Amount, CONNECTIONS, Connection, ConnectionIndex, Modulator, ModulatorKind, ModuleDescriptor,
    Norm, PatchChange, Place, SLOTS, SlotIndex, Source, TrackModulation,
};
use vave_seq::{
    BLOCK_FRAMES, Event as TrackEvent, Frames, Level, LiveNote, MELODIC_EFFECTS, NoteEnd,
    NoteNumber, NoteSource, NoteStart, Pitch, TickIndex, TrackIndex,
};

use crate::{Digest, Event, Kernel, Memory, bits, load::Stage, sequencer};

use song::Share;

pub(crate) use inserts::State as InsertState;

pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_state(
        "synthesizer",
        |memory, emit| run(memory, &SET_UP, VOICES, emit),
        (80, 0xef93_0181_4430_5055),
    ),
    Kernel::from_state(
        "synthesizer-unison",
        |memory, emit| run(memory, &SET_UP, 1, emit),
        (80, 0x0943_b68c_d439_f3fd),
    ),
    Kernel::from_state(
        "synthesizer-plain",
        |memory, emit| run(memory, &PLAIN, VOICES, emit),
        (80, 0xf338_105f_000a_55b4),
    ),
    Kernel::from_state(
        "synthesizer-saws",
        |memory, emit| run(memory, &SAWS, VOICES, emit),
        (80, 0x75c4_3c39_7bd2_3f58),
    ),
    Kernel::from_state(
        "synthesizer-triangles",
        |memory, emit| run(memory, &TRIANGLES, VOICES, emit),
        (80, 0xe3b6_e88e_0137_89ef),
    ),
    Kernel::from_state(
        "synthesizer-pulses",
        |memory, emit| run(memory, &PULSES, VOICES, emit),
        (80, 0xd24d_b8d3_68cf_52a1),
    ),
    Kernel::from_state(
        "synthesizer-sines",
        |memory, emit| run(memory, &SINES, VOICES, emit),
        (80, 0xaf60_da3a_e9f8_50d5),
    ),
    Kernel::from_state(
        "synthesizer-noises",
        |memory, emit| run(memory, &NOISES, VOICES, emit),
        (80, 0xa728_7262_dfbb_6380),
    ),
    Kernel::from_state(
        "synthesizer-low-6",
        |memory, emit| run(memory, &LOW_6, VOICES, emit),
        (80, 0x62d7_387a_645f_e7cb),
    ),
    Kernel::from_state(
        "synthesizer-low-24",
        |memory, emit| run(memory, &LOW_24, VOICES, emit),
        (80, 0x5466_39d2_5e00_817c),
    ),
    Kernel::from_state(
        "synthesizer-high-24",
        |memory, emit| run(memory, &HIGH_24, VOICES, emit),
        (80, 0xdd14_975a_a48d_fcf0),
    ),
    Kernel::from_state(
        "synthesizer-endings",
        endings::run,
        (162, 0x29ab_5942_a651_eeb2),
    ),
    Kernel::from_state("sampler", sampler::run, (80, 0xd96d_56cc_1686_e13d)),
    Kernel::from_state(
        "sampler-plain",
        sampler::run_plain,
        (80, 0x6812_d742_7e21_c93e),
    ),
    Kernel::from_state(
        "sampler-tail",
        sampler::run_tail,
        (80, 0x41d5_38c0_5b7f_d92e),
    ),
    Kernel::from_state(
        "sampler-ending",
        sampler::run_ending,
        (121, 0x73f1_9477_d9f2_3b08),
    ),
    Kernel::from_state(
        "sampler-stretch",
        sampler::run_stretch,
        (80, 0xf397_009f_0c29_4aac),
    ),
    Kernel::from_state(
        "sampler-stretch-plain",
        sampler::run_stretch_plain,
        (80, 0x375d_5a8a_3e5c_2d35),
    ),
    Kernel::from_state(
        "sampler-stretch-alone",
        sampler::run_stretch_alone,
        (80, 0xeeda_08e7_a12e_7e9b),
    ),
    Kernel::from_state(
        "sampler-pair",
        sampler::run_pair,
        (80, 0x2dc9_142e_eebc_18fe),
    ),
    Kernel::from_state(
        "sampler-stretch-pair",
        sampler::run_stretch_pair,
        (80, 0x96c0_c9ac_73aa_c25f),
    ),
    Kernel::from_state(
        "sampler-stretch-pair-tail",
        sampler::run_stretch_pair_tail,
        (80, 0x7770_c67e_253d_bf28),
    ),
    Kernel::from_state("inserts", inserts::run, (240, 0xa6fd_2d80_5f1a_4b92)),
    Kernel::from_state(
        "insert-none",
        |memory, emit| inserts::run_single(memory, &inserts::NONE, emit),
        (20, 0xdb0d_8096_967d_55e2),
    ),
    Kernel::from_state(
        "insert-filter",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_FILTER, emit),
        (20, 0x1690_533f_7bbb_5992),
    ),
    Kernel::from_state(
        "insert-filter-mixed",
        |memory, emit| inserts::run_single(memory, &inserts::FILTER_MIXED, emit),
        (20, 0x0a63_51a8_677d_f7c4),
    ),
    Kernel::from_state(
        "insert-filter-low-6",
        |memory, emit| inserts::run_single(memory, &inserts::LOW_6, emit),
        (20, 0x478b_d96d_c92a_e48f),
    ),
    Kernel::from_state(
        "insert-filter-low-24",
        |memory, emit| inserts::run_single(memory, &inserts::LOW_24, emit),
        (20, 0x5e26_8fbc_6aeb_865b),
    ),
    Kernel::from_state(
        "insert-filter-high-24",
        |memory, emit| inserts::run_single(memory, &inserts::HIGH_24, emit),
        (20, 0xe0ff_c960_d4d5_775a),
    ),
    Kernel::from_state(
        "insert-distortion",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_DISTORTION, emit),
        (20, 0x0766_cd7d_bc4a_618c),
    ),
    Kernel::from_state(
        "insert-distortion-tube",
        |memory, emit| inserts::run_single(memory, &inserts::TUBE, emit),
        (20, 0xae74_ae09_e39c_dd47),
    ),
    Kernel::from_state(
        "insert-distortion-hard",
        |memory, emit| inserts::run_single(memory, &inserts::HARD, emit),
        (20, 0x7f3f_5c10_0837_79a1),
    ),
    Kernel::from_state(
        "insert-distortion-fold",
        |memory, emit| inserts::run_single(memory, &inserts::FOLD, emit),
        (20, 0x7f3f_5c10_0837_79a1),
    ),
    Kernel::from_state(
        "insert-distortion-sine-fold",
        |memory, emit| inserts::run_single(memory, &inserts::SINE_FOLD, emit),
        (20, 0x3303_865d_1b22_fa3c),
    ),
    Kernel::from_state(
        "insert-distortion-rectify",
        |memory, emit| inserts::run_single(memory, &inserts::RECTIFY, emit),
        (20, 0xb44b_5ce7_6642_2042),
    ),
    Kernel::from_state(
        "insert-distortion-bits",
        |memory, emit| inserts::run_single(memory, &inserts::BITS, emit),
        (20, 0xbb5a_77d2_977b_2ef9),
    ),
    Kernel::from_state(
        "insert-distortion-rate",
        |memory, emit| inserts::run_single(memory, &inserts::RATE, emit),
        (20, 0xeae5_914d_13c0_94cf),
    ),
    Kernel::from_state(
        "insert-distortion-bias",
        |memory, emit| inserts::run_single(memory, &inserts::BIASED, emit),
        (20, 0x8951_8d26_e6a3_8176),
    ),
    Kernel::from_state(
        "insert-distortion-tone",
        |memory, emit| inserts::run_single(memory, &inserts::TILTED, emit),
        (20, 0x1254_eb28_b063_2328),
    ),
    Kernel::from_state(
        "insert-distortion-mix",
        |memory, emit| inserts::run_single(memory, &inserts::MIXED, emit),
        (20, 0x5499_3c86_db48_bfa4),
    ),
    Kernel::from_state(
        "insert-distortion-moving",
        |memory, emit| inserts::run_single(memory, &inserts::DISTORTION_MOVING, emit),
        (20, 0x5d60_880d_fe90_1e7e),
    ),
    Kernel::from_state(
        "insert-eq-at-rest",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_EQ_AT_REST, emit),
        (20, 0x3436_904b_3e8c_669f),
    ),
    Kernel::from_state(
        "insert-eq",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_EQ, emit),
        (20, 0xcdee_117d_da6c_9a19),
    ),
    Kernel::from_state(
        "insert-eq-steep-at-rest",
        |memory, emit| inserts::run_single(memory, &inserts::STEEP_EQ_AT_REST, emit),
        (20, 0xd8a0_21fb_1c13_c25b),
    ),
    Kernel::from_state(
        "insert-eq-steep",
        |memory, emit| inserts::run_single(memory, &inserts::STEEP_EQ, emit),
        (20, 0x88a7_4fbc_dde0_3b61),
    ),
    Kernel::from_state(
        "insert-compressor",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_COMPRESSOR, emit),
        (20, 0xbcc6_6c0b_48d9_1964),
    ),
    Kernel::from_state(
        "insert-gate",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_GATE, emit),
        (20, 0xdb0d_8096_967d_55e2),
    ),
    Kernel::from_state(
        "insert-ring-modulator",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_RING_MODULATOR, emit),
        (20, 0x926d_f262_e3c4_97b7),
    ),
    Kernel::from_state("waveform", waveform::run, (33, 0x512c_b617_817f_5d56)),
    Kernel::from_state("kit-models", kit::run_models, (82, 0x1b8c_1f4c_b654_9ac7)),
    Kernel::from_state("kit-plain", kit::run_plain, (82, 0x8824_0b8f_99cf_54cd)),
    Kernel::from_state(
        "kit-recordings",
        kit::run_recordings,
        (82, 0x1884_af9c_e87d_39f8),
    ),
    Kernel::from_state(
        "kit-recordings-4-bit",
        kit::run_four_bit,
        (82, 0xcd54_c056_34b9_cc97),
    ),
    Kernel::from_state("voice-plan", plan::run, (48, 0x4e5b_7ed1_1324_9ebc)),
    Kernel::from_state(
        "voice-plan-quiet",
        plan::run_quiet,
        (48, 0x9fb9_7756_a260_4775),
    ),
    Kernel::from_state("mixer", mixer::run, (336, 0x86b2_7dd3_aa37_3e6f)),
    Kernel::from_state(
        "song-slowest",
        |memory, emit| song::run(memory, &song::SLOWEST, Share::Both, emit),
        (80, 0x807b_aa6b_f459_4867),
    ),
    Kernel::from_state(
        "song-slowest-cpu0",
        |memory, emit| song::run(memory, &song::SLOWEST, Share::Cpu0, emit),
        (32, 0xe60a_d339_cb29_af15),
    ),
    Kernel::from_state(
        "song-slowest-cpu1",
        |memory, emit| song::run(memory, &song::SLOWEST, Share::Cpu1, emit),
        (64, 0xd619_23b5_7157_c487),
    ),
    Kernel::from_state(
        "song-tracking",
        |memory, emit| song::run(memory, &song::TRACKING, Share::Both, emit),
        (80, 0x526c_0e45_9754_010b),
    ),
    Kernel::from_state(
        "song-busy",
        |memory, emit| song::run(memory, &song::BUSY, Share::Both, emit),
        (80, 0x856f_ff4c_028e_425d),
    ),
    Kernel::from_state(
        "song-busy-cpu0",
        |memory, emit| song::run(memory, &song::BUSY, Share::Cpu0, emit),
        (32, 0x6cd7_dbf7_d88e_9226),
    ),
    Kernel::from_state(
        "song-busy-cpu1",
        |memory, emit| song::run(memory, &song::BUSY, Share::Cpu1, emit),
        (64, 0x2f4a_c808_cb86_00d1),
    ),
    Kernel::from_state(
        "song-load",
        |memory, emit| song::run(memory, &song::LOAD, Share::Both, emit),
        (80, 0xce28_9fb9_ccc7_58df),
    ),
    Kernel::from_state(
        "song-drums",
        |memory, emit| song::run(memory, &song::DRUMS, Share::Both, emit),
        (80, 0xe540_8004_a1f5_7b16),
    ),
    Kernel::from_state(
        "song-drums-cpu0",
        |memory, emit| song::run(memory, &song::DRUMS, Share::Cpu0, emit),
        (32, 0x5cc9_834b_ead9_c120),
    ),
    Kernel::from_state(
        "song-drums-cpu1",
        |memory, emit| song::run(memory, &song::DRUMS, Share::Cpu1, emit),
        (64, 0x808d_5f25_54ae_a8f6),
    ),
];

const BLOCKS: u32 = 8;

/// The number of blocks from one chord to the next, as in the full load.
const BLOCKS_PER_CHORD: u32 = 4;

const VOICES: u8 = 4;

/// The number of the parameter that lets one note play all voices.
const UNISON: u8 = 21;
const TICK: usize = vave_dsp::TICK_FRAMES as usize;
const BLOCK: usize = BLOCK_FRAMES as usize;

/// What a kernel sets in the patch of its track.
struct SetUp {
    module: &'static ModuleDescriptor,
    modulators: &'static [ModulatorKind],
    /// The number of connections. They use one slot after another.
    connections: usize,
    /// The parameters with a value for each voice.
    voice_parameters: &'static [u8],
    /// The other parameters that a modulator can move.
    track_parameters: &'static [u8],
    /// Values that differ from the defaults.
    settings: &'static [(u8, Norm)],
}

/// A modulator of each kind.
const EVERY_MODULATOR: [ModulatorKind; SLOTS] = [
    ModulatorKind::Lfo,
    ModulatorKind::Envelope,
    ModulatorKind::Steps,
    ModulatorKind::Random,
];

/// A pulse beside a triangle, and a long glide that settles. The parameters of the track are
/// the times and the sustain level of the envelope, and the time of the glide.
const SET_UP: SetUp = SetUp {
    module: &SYNTHESIZER,
    modulators: &EVERY_MODULATOR,
    connections: CONNECTIONS,
    voice_parameters: &[1, 3, 4, 5, 6, 8, 9, 19, 20],
    track_parameters: &[10, 11, 12, 13, 16],
    settings: &[
        (1, Norm::HALF),
        (2, PULSE),
        (3, Norm::HALF),
        (16, Norm::HALF),
        (17, Norm::ONE),
        (9, Norm::saturating(12_000)),
    ],
};

/// The chords of a usual patch: an LFO moves the width of the pulse, and an
/// envelope opens the filter.
const PLAIN: SetUp = SetUp {
    module: &SYNTHESIZER,
    modulators: &[ModulatorKind::Lfo, ModulatorKind::Envelope],
    connections: 2,
    voice_parameters: &[3, 8],
    track_parameters: &[],
    settings: &[(2, PULSE), (3, Norm::HALF), (9, Norm::saturating(12_000))],
};

/// The same with both oscillators at one shape. The width of the first one moves, except in a
/// rising saw.
const SAWS: SetUp = SetUp {
    connections: 1,
    voice_parameters: &[8],
    settings: &[
        (0, Norm::for_choice(1, 4)),
        (1, Norm::ONE),
        (2, Norm::for_choice(1, 4)),
        (3, Norm::ONE),
        (9, Norm::saturating(12_000)),
    ],
    ..PLAIN
};

const TRIANGLES: SetUp = SetUp {
    connections: 2,
    voice_parameters: &[8, 1],
    settings: &[
        (0, Norm::for_choice(1, 4)),
        (1, Norm::HALF),
        (2, Norm::for_choice(1, 4)),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
    ],
    ..PLAIN
};

const PULSES: SetUp = SetUp {
    connections: 2,
    voice_parameters: &[8, 1],
    settings: &[
        (0, PULSE),
        (1, Norm::HALF),
        (2, PULSE),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
    ],
    ..PLAIN
};

const SINES: SetUp = SetUp {
    connections: 2,
    voice_parameters: &[8, 1],
    settings: &[
        (0, Norm::for_choice(0, 4)),
        (1, Norm::HALF),
        (2, Norm::for_choice(0, 4)),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
    ],
    ..PLAIN
};

const NOISES: SetUp = SetUp {
    connections: 2,
    voice_parameters: &[8, 1],
    settings: &[
        (0, Norm::for_choice(3, 4)),
        (1, Norm::HALF),
        (2, Norm::for_choice(3, 4)),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
    ],
    ..PLAIN
};

/// The same with a filter of another slope.
const LOW_6: SetUp = SetUp {
    settings: &[
        (2, PULSE),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
        (7, Norm::for_choice(0, FILTERS)),
    ],
    ..PLAIN
};

const LOW_24: SetUp = SetUp {
    settings: &[
        (2, PULSE),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
        (7, Norm::for_choice(2, FILTERS)),
    ],
    ..PLAIN
};

const HIGH_24: SetUp = SetUp {
    settings: &[
        (2, PULSE),
        (3, Norm::HALF),
        (9, Norm::saturating(12_000)),
        (7, Norm::for_choice(6, FILTERS)),
    ],
    ..PLAIN
};

/// The entry of the list of shapes for a pulse.
const PULSE: Norm = Norm::for_choice(2, 4);

/// The entries of the list of filters that the synthesizer has.
const FILTERS: u8 = 7;

/// An instrument as a track plays it.
trait Instrument {
    const STAGE: Stage;

    fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    );

    fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation);

    fn follow_plan(&mut self, plan: TrackPlan, modulation: &mut TrackModulation);

    fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    );

    fn finish_tick(&mut self, modulation: &mut TrackModulation);
}

impl Instrument for Synthesizer {
    const STAGE: Stage = Stage::Synthesizer;

    fn note_on(&mut self, start: NoteStart, _: &[Recording<'_>], modulation: &mut TrackModulation) {
        self.note_on(start, modulation);
    }

    fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        self.note_off(end, modulation);
    }

    fn follow_plan(&mut self, plan: TrackPlan, modulation: &mut TrackModulation) {
        self.follow_plan(plan, modulation);
    }

    fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        self.render(context, report, left, right);
    }

    fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        self.finish_tick(modulation);
    }
}

/// A track with its song, the instruments, and the block that they render. They are too
/// large for the stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    modulation: TrackModulation,
    sequencer: sequencer::State,
    synthesizer: Option<Synthesizer>,
    sampler: Option<Sampler>,
    block: Block,
}

/// Both channels of a block.
#[derive(Clone, Debug)]
struct Block {
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}

impl Block {
    const SILENT: Self = Self {
        left: [0.0; BLOCK],
        right: [0.0; BLOCK],
    };
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            sequencer: sequencer::State::new(),
            synthesizer: None,
            sampler: None,
            block: Block::SILENT,
        }
    }
}

/// Plays chords of `notes` notes, or a note in unison if this is 1. Before them comes a
/// block that no event reports, because the first tick of a new patch costs more than any
/// other.
fn run(memory: &mut Memory, kind: &SetUp, notes: u8, emit: &mut dyn FnMut(Event)) {
    let State {
        modulation,
        sequencer,
        synthesizer,
        block,
        ..
    } = memory.start().state;
    set_up(kind, modulation, sequencer);
    if notes == 1
        && let Some(unison) = modulation.patch().parameter(Place::Instrument, UNISON)
    {
        let item = PatchChange::Base(unison, Norm::ONE);
        change(modulation, sequencer, item);
    }
    let synthesizer = create(synthesizer, modulation);
    sequencer.next_block();
    render_block(
        synthesizer,
        &[],
        None,
        block,
        modulation,
        sequencer,
        &mut |_| {},
    );
    for number in 0..BLOCKS {
        if number % BLOCKS_PER_CHORD == 0 {
            play_chord(sequencer, number, notes);
        }
        sequencer.next_block();
        render_block(synthesizer, &[], None, block, modulation, sequencer, emit);
    }
}

/// Makes the synthesizer in its place, because a copy would take more than 2 KiB of the stack.
#[inline(never)]
fn create<'a>(
    synthesizer: &'a mut Option<Synthesizer>,
    modulation: &TrackModulation,
) -> &'a mut Synthesizer {
    let synthesizer = synthesizer.get_or_insert(Synthesizer::EMPTY);
    synthesizer.follow(modulation.patch());
    synthesizer
}

#[inline(never)]
fn set_up(set_up: &SetUp, modulation: &mut TrackModulation, state: &mut sequencer::State) {
    let mut apply = |item| change(modulation, state, item);
    apply(PatchChange::Module(
        Place::NoteEffects,
        Some(&MELODIC_EFFECTS),
    ));
    apply(PatchChange::Module(Place::Instrument, Some(set_up.module)));
    for (slot, kind) in SlotIndex::all().zip(set_up.modulators) {
        apply(PatchChange::Slot(slot, Some(Modulator::new(*kind))));
    }
    for (number, value) in set_up.settings {
        if let Some(parameter) = modulation.patch().parameter(Place::Instrument, *number) {
            change(modulation, state, PatchChange::Base(parameter, *value));
        }
    }
    connect(set_up, modulation, state);
}

fn change(modulation: &mut TrackModulation, state: &mut sequencer::State, change: PatchChange) {
    let result = modulation.apply(black_box(&change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
    let [patch, ..] = &mut state.patches;
    let _is_accepted = patch.apply(&change).is_ok();
}

/// Moves the parameters of `set_up`, with at most 16 connections to those of the voices.
fn connect(set_up: &SetUp, modulation: &mut TrackModulation, state: &mut sequencer::State) {
    let of_voices = set_up.voice_parameters.iter().cycle().take(16);
    let targets = of_voices.chain(set_up.track_parameters.iter().cycle());
    for (place, number) in ConnectionIndex::all().zip(targets).take(set_up.connections) {
        if let Some(target) = modulation.patch().parameter(Place::Instrument, *number)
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
fn render_block<I: Instrument>(
    instrument: &mut I,
    recordings: &[Recording<'_>],
    plan: Option<TrackPlan>,
    Block { left, right }: &mut Block,
    modulation: &mut TrackModulation,
    state: &sequencer::State,
    emit: &mut dyn FnMut(Event),
) {
    let Ok(track) = TrackIndex::new(0) else {
        return;
    };
    let mut report = TrackReport::new();
    let (lefts, _) = left.as_chunks_mut::<TICK>();
    let (rights, _) = right.as_chunks_mut::<TICK>();
    emit(Event::BlockStart);
    if let Some(plan) = plan {
        instrument.follow_plan(plan, modulation);
        emit(Event::StageEnd(I::STAGE));
    }
    for ((tick, left), right) in TickIndex::all().zip(lefts).zip(rights) {
        if state.output.starts_song(tick) {
            modulation.start_song();
        }
        for event in state.output.events(track, tick) {
            match event {
                TrackEvent::NoteStart(start) => {
                    instrument.note_on(start, recordings, modulation);
                }
                TrackEvent::NoteEnd(end) => instrument.note_off(end, modulation),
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
        let context = TickContext::new(modulation, recordings, 0.0);
        instrument.render(&context, &mut report, left, right);
        instrument.finish_tick(modulation);
        emit(Event::StageEnd(I::STAGE));
    }
    let mut digest = Digest::new();
    for sample in left.iter().chain(&*right) {
        digest.add(bits(*sample));
    }
    emit(Event::Result(digest.value()));
}
