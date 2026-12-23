mod player;
mod song;

use vave_mod::Patch;
use vave_seq::{BlockOutput, Edit, Sequencer, Song, TRACKS};

/// What the sequencer needs to play a song.
#[derive(Clone, Debug)]
pub(crate) struct State {
    song: Song,
    patches: [Patch; TRACKS],
    sequencer: Sequencer,
    output: BlockOutput,
    block_count: u32,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            song: Song::new(),
            patches: [const { Patch::new() }; TRACKS],
            sequencer: Sequencer::new(),
            output: BlockOutput::new(),
            block_count: 0,
        }
    }

    /// Empties the state. A new one would take more than the stack of the device.
    fn reset(&mut self) {
        const SEQUENCER: Sequencer = Sequencer::new();
        const PATCH: Patch = Patch::new();
        self.reset_song();
        self.sequencer = SEQUENCER;
        self.block_count = 0;
        self.patches.fill(PATCH);
    }

    fn reset_song(&mut self) {
        let _is_reset = self.song.apply(&Edit::Reset).is_ok();
    }
}

pub(crate) fn run(state: &mut State, emit: &mut dyn FnMut(u32)) {
    state.reset();
    song::run(&mut state.song, emit);
    state.reset_song();
    player::run(state, emit);
}
