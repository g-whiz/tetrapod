use core::hint::black_box;

use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SAMPLER, SampleFormat, TickBuffer, TrackReport, context::TickContext,
    sampler::Sampler, voices::Placement,
};
use vave_mod::{Norm, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, Frames, Level, LiveNote, NoteEnd, NoteNumber, NoteSource, NoteStart, Pitch,
    TrackIndex,
};

use super::{BLOCKS, Instrument, SetUp, State, render_block, set_up};
use crate::{Event, Memory, dsp::THREE_BIT_SAMPLES, load::Stage, sequencer};

/// The number of blocks from one slice to the next.
const BLOCKS_PER_SLICE: u32 = 4;

const SAMPLES: u32 = 4040;
const BARS: u8 = 3;

/// A slice that starts 483 samples after the start of a block of the format, which the
/// decoder has to pass first.
const SLICE: u8 = 23;

/// The first recording with 64 slices in each bar.
const SET_UP: SetUp = SetUp {
    module: &SAMPLER,
    voice_parameters: &[3, 6, 7],
    track_parameters: &[4, 5],
    settings: &[(0, Norm::for_choice(1, 65)), (1, Norm::ONE)],
};

impl Instrument for Sampler {
    const STAGE: Stage = Stage::Breaks;

    fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) {
        let placement = self.note_on(start, recordings, modulation);
        debug_assert!(
            matches!(placement, Placement::Started { .. }),
            "the slice gave {placement:?}"
        );
    }

    fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        self.note_off(end, modulation);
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
    const EMPTY: TrackModulation = TrackModulation::new();
    let recording = Recording::new(
        SampleFormat::ThreeBit,
        black_box(&THREE_BIT_SAMPLES),
        8.0 * SAMPLE_RATE,
        SAMPLES,
        BARS,
    );
    let Ok(recording) = recording else {
        return;
    };
    let recordings = [recording];
    let modulation = &mut memory.engine.track;
    *modulation = EMPTY;
    memory.sequencer.reset();
    set_up(&SET_UP, modulation, &mut memory.sequencer);
    let State { sampler, block, .. } = &mut memory.instruments;
    let sampler = create(sampler, modulation);
    for number in 0..BLOCKS {
        if number % BLOCKS_PER_SLICE == 0 {
            play_slice(&mut memory.sequencer, number);
        }
        memory.sequencer.next_block();
        render_block(
            sampler,
            &recordings,
            block,
            modulation,
            &memory.sequencer,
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

/// Presses a key at the start of the next block, whose slice replaces the sounding one.
fn play_slice(state: &mut sequencer::State, block: u32) {
    let start = (block * u32::from(BLOCK_FRAMES)).wrapping_sub(BLOCK_FRAMES.into());
    if let (Ok(track), Ok(number)) = (TrackIndex::new(0), NoteNumber::new(SLICE)) {
        let source = NoteSource::Key(u8::from(block != 0));
        let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
        let _is_full = state
            .sequencer
            .note_on(track, note, Frames::new(start))
            .is_err();
    }
}
