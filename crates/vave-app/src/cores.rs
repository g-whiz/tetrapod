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
    Sound(&'a mut vave_demo::Job<'b>),
    /// A part of a measurement.
    #[cfg(feature = "measurement")]
    Measured(&'a mut vave_kernels::Job<'b>),
}

impl Job<'_, '_> {
    /// Does the work. A measurement times it with `now`.
    #[inline]
    #[cfg_attr(
        not(feature = "measurement"),
        expect(unused_variables, reason = "only a measurement reads the clock")
    )]
    pub fn run(&mut self, now: impl Fn() -> u32) {
        match self {
            Self::Sound(job) => job.run(),
            #[cfg(feature = "measurement")]
            Self::Measured(job) => job.run(now),
        }
    }
}

/// Two processors that work at the same time.
pub trait Cores {
    /// Runs `here` on this processor in any case, and `there` on the other one.
    ///
    /// Returns when nothing uses what `there` borrows any more. The result is `false` when the
    /// other processor has not finished `there` and never will.
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_, '_>) -> bool;
}

/// One processor, which does all the work.
#[derive(Clone, Copy, Debug)]
#[expect(clippy::exhaustive_structs, reason = "it never holds anything")]
pub struct OneCore;

impl Cores for OneCore {
    fn join(&mut self, here: impl FnOnce(), there: &mut Job<'_, '_>) -> bool {
        here();
        there.run(|| 0);
        true
    }
}

/// Passes the work of the sounds and of the measurement on.
pub(crate) struct Inner<'a, C>(pub(crate) &'a mut C);

impl<C: Cores> vave_demo::Cores for Inner<'_, C> {
    fn join(&mut self, here: impl FnOnce(), there: &mut vave_demo::Job<'_>) -> bool {
        self.0.join(here, &mut Job::Sound(there))
    }
}

#[cfg(feature = "measurement")]
impl<C: Cores> vave_kernels::Cores for Inner<'_, C> {
    fn join(&mut self, here: impl FnOnce(), there: &mut vave_kernels::Job<'_>) -> bool {
        self.0.join(here, &mut Job::Measured(there))
    }
}
