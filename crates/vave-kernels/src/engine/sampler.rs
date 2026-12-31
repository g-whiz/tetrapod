use core::hint::black_box;

use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SAMPLER, SampleFormat, TickBuffer, TrackReport,
    chops::{Chop, ChopSettings, ChopSpeed},
    context::TickContext,
    overload::{Cycles, TrackPlan},
    sampler::Sampler,
    voices::Placement,
};
use vave_mod::{CONNECTIONS, ModulatorKind, Norm, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, Frames, Level, LiveNote, NoteEnd, NoteNumber, NoteSource, NoteStart, Pitch,
    TrackIndex,
};

use super::{
    BLOCKS, EVERY_MODULATOR, Instrument, SetUp, State, endings::ending_all_but, render_block,
    set_up,
};
use crate::{Event, Memory, dsp::THREE_BIT_SAMPLES, load::Stage, sequencer};

/// The number of blocks from one chop to the next.
const BLOCKS_PER_CHOP: u32 = 4;

const SAMPLES: u32 = 4040;

const NUMBER: u8 = 15;

/// The chop starts 504 samples after the start of a block of the format, which the decoder
/// has to pass first. It lasts 600 frames at the largest speed, so it is in its last fade
/// when the next note replaces it after 512.
const START: u32 = 1009;
const END: u32 = START + 600 * 4;

/// The same for a chop that lasts longer than the tail after it is replaced.
const LONG_START: u32 = 504;

const SET_UP: SetUp = SetUp {
    module: &SAMPLER,
    modulators: &EVERY_MODULATOR,
    connections: CONNECTIONS,
    voice_parameters: &[1, 0, 2, 3, 4],
    track_parameters: &[],
    settings: &[],
};

/// A usual patch: an LFO moves the pan, and an envelope the level.
const PLAIN: SetUp = SetUp {
    module: &SAMPLER,
    modulators: &[ModulatorKind::Lfo, ModulatorKind::Envelope],
    connections: 2,
    voice_parameters: &[2, 0],
    track_parameters: &[],
    settings: &[],
};

impl Instrument for Sampler {
    const STAGE: Stage = Stage::Sampler;

    fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) {
        let placement = self.note_on(start, recordings, modulation);
        debug_assert!(
            matches!(placement, Placement::Started { .. }),
            "the chop gave {placement:?}"
        );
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

/// Plays a recording whose rate asks for more than the largest speed, so that the decoder
/// stays at that speed while the pitch moves.
pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    play(memory, &FAST, emit);
}

/// Plays longer chops, whose tails last for the whole length of the fade.
pub(super) fn run_tail(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        chop: (LONG_START, SAMPLES),
        ..FAST
    };
    play(memory, &song, emit);
}

/// Plays the first chop alone, which a plan ends in the second block. The ring-down is over
/// before the last block.
pub(super) fn run_ending(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        blocks: 12,
        ending: Some(1),
        ..FAST
    };
    play(memory, &song, emit);
}

/// Plays the chops of a usual patch at their original speed.
pub(super) fn run_plain(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        set_up: &PLAIN,
        sample_rate: SAMPLE_RATE,
        fade_out: Norm::ZERO,
        ..FAST
    };
    play(memory, &song, emit);
}

/// Plays a stretched chop at the largest speed. Its second cycle starts with block 5, and the
/// next chop replaces it a tick later, so three places of the recording sound at once. The
/// place of the chop and those of the cycle lie far behind the start of a block of the format.
pub(super) fn run_stretch(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    play(memory, &STRETCH, emit);
}

/// The same with a usual patch at the original speed of a recording at the rate of the output.
pub(super) fn run_stretch_plain(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        set_up: &PLAIN,
        sample_rate: SAMPLE_RATE,
        chop: (START, START + 896),
        fade_out: Norm::ZERO,
        ..STRETCH
    };
    play(memory, &song, emit);
}

/// Plays one stretched chop without a replacement, whose cycles start with blocks 5, 10, and 15.
pub(super) fn run_stretch_alone(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        blocks_per_chop: BLOCKS,
        ..STRETCH
    };
    play(memory, &song, emit);
}

/// Plays two long chops beside each other at the largest speed, which end each other never.
pub(super) fn run_pair(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        chop: (LONG_START, SAMPLES),
        blocks_per_chop: BLOCKS,
        is_pair: true,
        ..FAST
    };
    play(memory, &song, emit);
}

/// Plays two stretched chops beside each other, which start their cycles together.
pub(super) fn run_stretch_pair(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        blocks_per_chop: BLOCKS,
        is_pair: true,
        ..STRETCH
    };
    play(memory, &song, emit);
}

/// Plays two stretched chops beside each other, of which a third one replaces the older one, so
/// that both have started a cycle and the tail of the third one fades out.
pub(super) fn run_stretch_pair_tail(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        is_pair: true,
        ..STRETCH
    };
    play(memory, &song, emit);
}

/// The chop is so short that its cycles last 640 frames.
const STRETCH: Song = Song {
    speed: ChopSpeed::Stretch,
    chop: (START, START + 896 * 2),
    blocks_per_chop: 5,
    delay: 32,
    ..FAST
};

/// Chops at regular distances, until a plan ends one.
struct Song {
    set_up: &'static SetUp,
    sample_rate: f32,
    /// The first sample of each chop, and the end.
    chop: (u32, u32),
    fade_out: Norm,
    speed: ChopSpeed,
    blocks_per_chop: u32,
    /// The frames by which each chop but the first one starts later.
    delay: u32,
    blocks: u32,
    /// The block at whose start a plan ends the chop. No other one follows.
    ending: Option<u32>,
    /// Whether two chops start together and end each other never. Each later one has the next of
    /// three numbers.
    is_pair: bool,
}

/// The numbers of the chops while two sound together.
const NUMBERS: [u8; 3] = [NUMBER, NUMBER - 1, NUMBER - 2];

const FAST: Song = Song {
    set_up: &SET_UP,
    sample_rate: 8.0 * SAMPLE_RATE,
    chop: (START, END),
    fade_out: Norm::ONE,
    speed: ChopSpeed::Fixed,
    blocks_per_chop: BLOCKS_PER_CHOP,
    delay: 0,
    blocks: BLOCKS,
    ending: None,
    is_pair: false,
};

fn play(memory: &mut Memory, song: &Song, emit: &mut dyn FnMut(Event)) {
    let recording = Recording::new(
        SampleFormat::ThreeBit,
        black_box(&THREE_BIT_SAMPLES),
        song.sample_rate,
        SAMPLES,
        1,
    );
    let Ok(recording) = recording else {
        return;
    };
    let recordings = [recording];
    let State {
        modulation,
        sequencer,
        sampler,
        block,
        ..
    } = memory.start().state;
    set_up(song.set_up, modulation, sequencer);
    let sampler = create(sampler, modulation);
    let (start, end) = song.chop;
    let settings = ChopSettings::DEFAULT.with(ChopSettings::FADE_OUT, song.fade_out);
    let settings = settings.with_speed(song.speed);
    let settings = if song.is_pair {
        settings.with(ChopSettings::CHOKE, Norm::ZERO)
    } else {
        settings
    };
    let chop = Chop::new(0, start, end).map(|chop| chop.with_settings(settings));
    for number in NUMBERS {
        if sampler.chops_mut().set(number, chop.ok()).is_err() {
            return;
        }
    }
    let mut numbers = NUMBERS.into_iter().cycle();
    for number in 0..song.blocks {
        if number % song.blocks_per_chop == 0 && song.ending.is_none_or(|ending| number < ending) {
            let count = if song.is_pair && number == 0 { 2 } else { 1 };
            for chop in numbers.by_ref().take(count) {
                let chop = if song.is_pair { chop } else { NUMBER };
                play_chop(sequencer, chop, number, song.delay);
            }
        }
        let is_last = song.ending == Some(number);
        let plan = is_last.then(|| ending_all_but(0, sampler.voice_loads(Cycles::new(30_000))));
        sequencer.next_block();
        render_block(
            sampler,
            &recordings,
            plan,
            block,
            modulation,
            sequencer,
            emit,
        );
    }
}

/// Makes the sampler in a function of its own, so that its copy on the stack is gone
/// before a block is rendered.
#[inline(never)]
fn create<'a>(sampler: &'a mut Option<Sampler>, modulation: &TrackModulation) -> &'a mut Sampler {
    sampler.insert(Sampler::new(modulation.patch()))
}

/// Presses a key in the next block, which starts a chop.
fn play_chop(state: &mut sequencer::State, chop: u8, block: u32, delay: u32) {
    let delay = if block == 0 { 0 } else { delay };
    let start = (block * u32::from(BLOCK_FRAMES) + delay).wrapping_sub(BLOCK_FRAMES.into());
    if let (Ok(track), Ok(number)) = (TrackIndex::new(0), NoteNumber::new(chop)) {
        let source = NoteSource::Key(NUMBER - chop + u8::from(block != 0));
        let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
        let _is_full = state
            .sequencer
            .note_on(track, note, Frames::new(start))
            .is_err();
    }
}
