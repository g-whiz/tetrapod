use crate::{
    engine::song::{DividedWork, MixWork, TracksWork},
    probe::Passes,
};

/// A piece of work for the second processor.
///
/// It borrows everything that it changes, so no other code can use this meanwhile. It holds no
/// function that is only known at run time, so a check of the stack can follow all of it.
pub struct Job<'a> {
    work: Work<'a>,
    ticks: u32,
}

impl core::fmt::Debug for Job<'_> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.debug_struct("Job").finish_non_exhaustive()
    }
}

pub(crate) enum Work<'a> {
    Tracks(TracksWork<'a>),
    Mix(MixWork<'a>),
    Divided(DividedWork<'a>),
    Passes(Passes<'a>),
}

impl<'a> Job<'a> {
    pub(crate) const fn new(work: Work<'a>) -> Self {
        Self { work, ticks: 0 }
    }

    /// Does the work and notes the time between two calls of `now` around it.
    #[inline(never)]
    pub fn run(&mut self, now: impl Fn() -> u32) {
        let start = now();
        match &mut self.work {
            Work::Tracks(tracks) => tracks.run(),
            Work::Mix(mix) => mix.run(1, &mut |_| {}),
            Work::Divided(divided) => divided.run(start, &now),
            Work::Passes(passes) => passes.run(),
        }
        self.ticks = now().wrapping_sub(start);
    }

    /// Returns the ticks that the last run took.
    pub(crate) const fn ticks(&self) -> u32 {
        self.ticks
    }

    /// Returns the ticks that the last run took, and those up to the end of its tracks.
    pub(crate) const fn divided_ticks(&self) -> (u32, u32) {
        let tracks = match &self.work {
            Work::Divided(divided) => divided.tracks_end(),
            Work::Tracks(_) | Work::Mix(_) | Work::Passes(_) => 0,
        };
        (self.ticks, tracks)
    }
}
