use vave_dsp::drums::metal::Loops;
use vave_engine::{Recording, Track, TrackInput, Work, chops::Chops, mixer::ReverbWork};
use vave_mod::Patch;
use vave_seq::{BlockOutput, TRACKS, TrackIndex};
use vave_ui::{Session, TrackKind};

use crate::{changes::Changes, shown::ShownParameters};

/// The number of tracks that the first processor renders, which are the drums and the sampler.
pub(crate) const FIRST_TRACKS: usize = 2;

/// The track with the sampler, which alone reads recordings.
const SAMPLER_TRACK: usize = 1;
const _: () = assert!(
    matches!(Session::KINDS[SAMPLER_TRACK], TrackKind::Sampler),
    "the recordings go to another track than the one with the sampler"
);

/// The part of a block that another processor can render, which is both synthesizers and the
/// reverb.
///
/// It borrows everything that it changes, so no other code can use this meanwhile. It holds no
/// function that is only known at run time, so a check of the stack can follow all of it.
#[derive(Debug)]
pub struct Job<'a> {
    pub(crate) tracks: [&'a mut Track; TRACKS - FIRST_TRACKS],
    pub(crate) shared: Shared<'a>,
    pub(crate) reverb: ReverbWork<'a>,
}

impl Job<'_> {
    /// Renders the part. The function is safe to call in the audio path.
    #[inline(never)]
    pub fn run(&mut self) {
        for (number, track) in (FIRST_TRACKS..).zip(&mut self.tracks) {
            self.shared.render(number, track);
        }
        self.reverb.run();
    }
}

impl Work for Job<'_> {
    fn run_here(&mut self) {
        self.run();
    }
}

/// What the tracks of a block read and none of them changes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shared<'a> {
    pub(crate) events: &'a BlockOutput,
    pub(crate) patches: &'a [Patch; TRACKS],
    pub(crate) changes: &'a [Changes; TRACKS],
    pub(crate) chops: &'a Chops,
    pub(crate) recordings: &'a [Recording<'static>],
    pub(crate) loops: Loops<'a>,
    pub(crate) shown: &'a [ShownParameters; TRACKS],
}

impl Shared<'_> {
    pub(crate) fn render(&self, number: usize, track: &mut Track) {
        let index = TrackIndex::all().nth(number);
        let (Some(index), Some(patch), Some(changes), Some(shown)) = (
            index,
            self.patches.get(number),
            self.changes.get(number),
            self.shown.get(number),
        ) else {
            return;
        };
        let recordings = if number == SAMPLER_TRACK {
            self.recordings
        } else {
            &[]
        };
        let input = TrackInput::new(index, self.events, patch, recordings)
            .with_chops(self.chops)
            .with_loops(self.loops)
            .with_changes(changes.list())
            .with_shown(shown.list());
        track.render(&input);
    }
}
