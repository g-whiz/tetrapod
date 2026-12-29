//! Stands for the recovery core in the images that have none.

pub(crate) const STARTS_SECOND_CORE: bool = false;

/// Returns that the second processor is held, because it has never started.
pub(crate) const fn hold_second_core() -> bool {
    true
}
