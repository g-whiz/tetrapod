use vave_dsp::drums::metal::Loops;
use vave_engine::{Recording, Track, TrackInput, chops::Chops};
use vave_mod::Patch;
use vave_seq::{BlockOutput, TRACKS, TrackIndex};

use crate::changes::Changes;

/// The number of tracks that the first processor renders, which are the drums and the sampler.
pub(crate) const FIRST_TRACKS: usize = 2;

/// The track with the sampler, which alone reads recordings.
const SAMPLER_TRACK: usize = 1;

/// Two processors that work at the same time.
///
/// # Examples
///
/// ```
/// use vave_demo::{Cores, Job};
///
/// /// Has no second processor, so two tracks are silent.
/// struct Alone;
///
/// impl Cores for Alone {
///     fn join(&mut self, here: impl FnOnce(), _: &mut Job<'_>) -> bool {
///         here();
///         false
///     }
/// }
/// ```
pub trait Cores {
    /// Runs `here` on this processor in any case, and `there` on the other one.
    ///
    /// Returns when nothing uses what `there` borrows any more. The result is `false` when the
    /// other processor has not finished `there` and never will.
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_>) -> bool;
}

/// One processor, which does all the work.
#[derive(Clone, Copy, Debug)]
#[expect(clippy::exhaustive_structs, reason = "it never holds anything")]
pub struct OneCore;

impl Cores for OneCore {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_>) -> bool {
        here();
        there.run();
        true
    }
}

/// The part of a block that another processor can render, which is both synthesizers.
///
/// It borrows everything that it changes, so no other code can use this meanwhile. It holds no
/// function that is only known at run time, so a check of the stack can follow all of it.
#[derive(Debug)]
pub struct Job<'a> {
    pub(crate) tracks: [&'a mut Track; TRACKS - FIRST_TRACKS],
    pub(crate) shared: Shared<'a>,
}

impl Job<'_> {
    /// Renders the part. The function is safe to call in the audio path.
    #[inline(never)]
    pub fn run(&mut self) {
        for (number, track) in (FIRST_TRACKS..).zip(&mut self.tracks) {
            self.shared.render(number, track);
        }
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
}

impl Shared<'_> {
    pub(crate) fn render(&self, number: usize, track: &mut Track) {
        let index = TrackIndex::all().nth(number);
        let (Some(index), Some(patch), Some(changes)) =
            (index, self.patches.get(number), self.changes.get(number))
        else {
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
            .with_changes(changes.list());
        track.render(&input);
    }
}
