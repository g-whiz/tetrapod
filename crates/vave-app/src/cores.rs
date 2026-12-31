use core::sync::atomic::{Ordering, fence};

use vave_demo::Job as SoundJob;
use vave_engine::{Cores, Work};

/// A piece of work for the second processor.
///
/// It borrows everything that it changes, so no other code can use this meanwhile. It holds no
/// function that is only known at run time, so a check of the stack can follow all of it.
#[derive(Debug)]
#[expect(
    clippy::exhaustive_enums,
    reason = "only the methods of the instrument create one"
)]
pub enum Job<'a, 'b> {
    /// The tracks of a block that the second processor renders.
    Sound(&'a mut SoundJob<'b>),
    /// A part of a measurement.
    #[cfg(feature = "measurement")]
    Measured(&'a mut vave_kernels::Job<'b>),
}

impl Job<'_, '_> {
    /// Does the work. A measurement times it with `now`.
    ///
    /// A fence comes before the first read of the job, so everything that another processor wrote
    /// before it passed the job on is visible here.
    #[inline]
    #[cfg_attr(
        not(feature = "measurement"),
        expect(unused_variables, reason = "only a measurement reads the clock")
    )]
    pub fn run(&mut self, now: impl Fn() -> u32) {
        fence(Ordering::SeqCst);
        match self {
            Self::Sound(job) => job.run(),
            #[cfg(feature = "measurement")]
            Self::Measured(job) => job.run(now),
        }
    }
}

impl Work for Job<'_, '_> {
    fn run_here(&mut self) {
        self.run(|| 0);
    }
}

/// Passes the work of the sounds and of the measurement on.
pub(crate) struct Inner<'a, C>(pub(crate) &'a mut C);

impl<'b, C: for<'a> Cores<Job<'a, 'b>>> Cores<SoundJob<'b>> for Inner<'_, C> {
    fn join(&mut self, here: impl FnOnce(), there: &mut SoundJob<'b>) -> bool {
        self.0.join(here, &mut Job::Sound(there))
    }
}

#[cfg(feature = "measurement")]
impl<'b, C: for<'a> Cores<Job<'a, 'b>>> Cores<vave_kernels::Job<'b>> for Inner<'_, C> {
    fn join(&mut self, here: impl FnOnce(), there: &mut vave_kernels::Job<'b>) -> bool {
        self.0.join(here, &mut Job::Measured(there))
    }
}
