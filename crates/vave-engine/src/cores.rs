/// Two processors that work at the same time, of which the second one takes pieces of work of
/// the type `J`.
///
/// # Examples
///
/// ```
/// use vave_engine::Cores;
///
/// /// Has lost its second processor.
/// struct Alone;
///
/// impl<J> Cores<J> for Alone {
///     fn join(&mut self, here: impl FnOnce(), _: &mut J) -> bool {
///         here();
///         false
///     }
/// }
/// let mut has_run = false;
/// assert!(!Alone.join(|| has_run = true, &mut ()));
/// assert!(has_run);
/// ```
pub trait Cores<J> {
    /// Runs `here` on this processor in any case, and `there` on the other one.
    ///
    /// Returns when nothing uses what `there` borrows any more. The result is `false` when the
    /// other processor has not finished `there` and never will.
    fn join(&mut self, here: impl FnOnce(), there: &mut J) -> bool;
}

/// A piece of work that any processor can do.
pub trait Work {
    /// Does the work on the processor that calls this.
    fn run_here(&mut self);
}

/// One processor, which does all the work.
#[derive(Clone, Copy, Debug)]
#[expect(clippy::exhaustive_structs, reason = "it never holds anything")]
pub struct OneCore;

impl<J: Work> Cores<J> for OneCore {
    fn join(&mut self, here: impl FnOnce(), there: &mut J) -> bool {
        here();
        there.run_here();
        true
    }
}
