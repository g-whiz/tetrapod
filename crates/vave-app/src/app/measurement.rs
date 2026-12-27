use core::fmt;

use vave_recovery::LoadReport;

/// What the next step of a measurement needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Need {
    Nothing,
    /// A transfer to the display that has just begun.
    Transfer,
}

/// A measurement that goes on in short steps, each of which returns what the next one needs.
pub(super) trait Steps {
    /// Takes one step. When the next one needs a transfer, it only waits, and gives up in the
    /// end.
    fn step(&mut self) -> Need;

    /// Takes the step that needs a transfer, directly after the begin of one.
    fn step_beside_transfer(&mut self) -> Need;

    /// Puts the next part of the results into `report`.
    fn take_report(&mut self, report: LoadReport) -> LoadReport;
}

/// The measurement that replaces the instrument.
///
/// An [`App`](super::App) calls it through addresses only, so an image that never starts it
/// holds neither its code nor its memory. No function is inlined, because the check of the
/// stacks has to find each call through an address, and it knows them by their names.
pub(super) struct Measurement {
    steps: &'static mut dyn Steps,
    need: Need,
}

impl fmt::Debug for Measurement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut output = formatter.debug_struct("Measurement");
        output.field("need", &self.need).finish_non_exhaustive()
    }
}

impl Measurement {
    /// `steps` needs nothing for its first step.
    pub(super) const fn new(steps: &'static mut dyn Steps) -> Self {
        Self {
            steps,
            need: Need::Nothing,
        }
    }

    /// Returns what the next step needs.
    pub(super) const fn need(&self) -> Need {
        self.need
    }

    #[inline(never)]
    pub(super) fn step(&mut self) {
        self.need = self.steps.step();
    }

    #[inline(never)]
    pub(super) fn step_beside_transfer(&mut self) {
        self.need = self.steps.step_beside_transfer();
    }

    #[inline(never)]
    pub(super) fn take_report(&mut self, report: LoadReport) -> LoadReport {
        self.steps.take_report(report)
    }
}
