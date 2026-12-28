//! Stands for the second processor on the host, where nothing can start it.

use core::ops::Range;

use vave_app::Job;
use vave_recovery::StepOutcome;

pub(super) enum Work {
    Nothing,
    Endless,
    Fault,
}

pub(crate) const fn synchronize() {}

pub(super) fn release(_: usize, _: impl Fn() -> bool) -> Result<(), StepOutcome> {
    Err(StepOutcome::NoAnswer)
}

pub(super) const fn hold_beside_interrupts() -> bool {
    true
}

pub(super) const fn worker_entry() -> usize {
    0
}

pub(super) const fn worker_code() -> Range<u32> {
    0..0
}

pub(super) const fn prepare_stacks() {}

pub(super) const fn stack_is_whole() -> bool {
    true
}

pub(super) const fn is_ready() -> bool {
    false
}

pub(super) const fn submit(_: u32, _: Work) {}

pub(super) fn run_beside(_: u32, job: &mut Job<'_>, here: impl FnOnce(), _: impl FnOnce()) -> bool {
    job.run(|| 0);
    here();
    true
}

pub(super) const fn finished() -> u32 {
    0
}
