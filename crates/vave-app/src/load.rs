use vave_recovery::LoadReport;
use vave_ui::Time;

use crate::BLOCK_FRAMES;

/// The ticks of the 24 MHz crystal that a block lasts. A frame lasts 544.
const BLOCK_TICKS: u32 = 139_264;
const _: () = assert!(BLOCK_TICKS as usize == BLOCK_FRAMES * 544);
const SECOND_MILLIS: u32 = 1_000;

/// Counts what a [`LoadReport`] tells.
#[derive(Debug, Default)]
pub(crate) struct LoadMeter {
    second_start: Time,
    permille: u32,
    blocks: u32,
    pictures: u8,
    report: LoadReport,
}

impl LoadMeter {
    pub(crate) fn add_block(&mut self, ticks: u32) {
        let permille = ticks.min(u32::MAX / 1_000) * 1_000 / BLOCK_TICKS;
        self.permille = self.permille.saturating_add(permille);
        self.blocks += 1;
        self.report.blocks = self.report.blocks.saturating_add(1);
        let permille = u16::try_from(permille).unwrap_or(u16::MAX);
        self.report.slowest_permille = self.report.slowest_permille.max(permille);
    }

    pub(crate) const fn blocks(&self) -> u32 {
        self.report.blocks
    }

    pub(crate) const fn add_late_block(&mut self) {
        self.report.late_blocks = self.report.late_blocks.saturating_add(1);
    }

    /// Notes how long an input took. The longest one is the first value of the report.
    pub(crate) fn add_input(&mut self, ticks: u32) {
        let [input, ..] = &mut self.report.values;
        *input = ticks.max(*input);
    }

    /// Notes how long a step of a picture took, with the transfer to the display. The
    /// longest one is the second value of the report.
    pub(crate) fn add_drawing(&mut self, ticks: u32) {
        let [_, drawing, ..] = &mut self.report.values;
        *drawing = ticks.max(*drawing);
    }

    pub(crate) const fn add_picture(&mut self) {
        self.pictures = self.pictures.saturating_add(1);
    }

    /// Ends the present second when it is over.
    pub(crate) fn advance(&mut self, now: Time) {
        if now.millis_since(self.second_start) < SECOND_MILLIS {
            return;
        }
        self.second_start = now;
        let mean = self.permille.checked_div(self.blocks).unwrap_or(0);
        self.report.mean_permille = u16::try_from(mean).unwrap_or(u16::MAX);
        self.report.pictures = self.pictures;
        (self.permille, self.blocks, self.pictures) = (0, 0, 0);
    }

    /// Returns the report, and forgets the slowest block and the longest parts.
    pub(crate) const fn take_report(&mut self) -> LoadReport {
        let report = self.report;
        self.report.slowest_permille = 0;
        self.report.values = [0; 4];
        report
    }
}
