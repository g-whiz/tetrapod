#[cfg(not(feature = "load-report"))]
#[path = "load/no_times.rs"]
mod times;
#[cfg(feature = "load-report")]
mod times;

use vave_recovery::LoadReport;
use vave_ui::Time;

use times::Times;

/// What has gone wrong in the instrument since the start. The number is the bit of the third
/// value of a report.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fault {
    /// The demo song does not fit, or one of its sounds or breaks is missing.
    Demo = 0,
    /// An instrument has refused a setting of the song.
    Setting = 1,
    /// The second processor did not start, or did not finish its part of a block, so the
    /// synthesizers and the reverb are silent.
    Processor = 2,
}

/// Counts what a [`LoadReport`] tells.
#[derive(Debug, Default)]
pub(crate) struct LoadMeter {
    times: Times,
    late_blocks: u16,
    faults: u32,
    /// The fourth value of every report.
    found_at_start: u32,
}

impl LoadMeter {
    /// Notes how long a block took.
    #[cfg(feature = "load-report")]
    pub(crate) fn add_block(&mut self, ticks: u32) {
        self.times.add_block(ticks);
    }

    pub(crate) const fn add_late_block(&mut self) {
        self.late_blocks = self.late_blocks.saturating_add(1);
    }

    /// Notes how long an input took. The longest one is the first value of the report.
    pub(crate) fn add_input(&mut self, ticks: u32) {
        self.times.add_input(ticks);
    }

    /// Notes how long a step of a picture took, with the transfer to the display. The
    /// longest one is the second value of the report.
    pub(crate) fn add_drawing(&mut self, ticks: u32) {
        self.times.add_drawing(ticks);
    }

    /// Notes a fault, which stays in the third value of every later report.
    pub(crate) const fn add_fault(&mut self, fault: Fault) {
        self.faults |= 1 << fault as u32;
    }

    /// Notes the fourth value of every later report.
    pub(crate) const fn note_start(&mut self, found: u32) {
        self.found_at_start = found;
    }

    pub(crate) const fn has_fault(&self, fault: Fault) -> bool {
        self.faults & 1 << fault as u32 != 0
    }

    pub(crate) const fn add_picture(&mut self) {
        self.times.add_picture();
    }

    /// Ends the present second when it is over.
    pub(crate) fn advance(&mut self, now: Time) {
        self.times.advance(now);
    }

    /// Returns the report, and forgets the slowest block and the longest parts.
    pub(crate) fn take_report(&mut self) -> LoadReport {
        let mut report = self.times.take();
        report.late_blocks = self.late_blocks;
        let [_, _, faults, found_at_start] = &mut report.values;
        *faults = self.faults;
        *found_at_start = self.found_at_start;
        report
    }
}
