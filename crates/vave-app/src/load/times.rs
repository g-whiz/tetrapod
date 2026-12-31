use vave_recovery::LoadReport;
use vave_ui::Time;

use crate::BLOCK_FRAMES;

/// The ticks of the 24 MHz crystal that a block lasts. A frame lasts 544.
const BLOCK_TICKS: u32 = 139_264;
const _: () = assert!(BLOCK_TICKS as usize == BLOCK_FRAMES * 544);
const SECOND_MILLIS: u32 = 1_000;

/// Measures how long the parts of the main loop take, and counts what they finish.
#[derive(Debug, Default)]
pub(super) struct Times {
    second_start: Time,
    permille: u32,
    blocks: u32,
    pictures: u8,
    report: LoadReport,
}

impl Times {
    pub(super) fn add_block(&mut self, ticks: u32) {
        let permille = ticks.min(u32::MAX / 1_000) * 1_000 / BLOCK_TICKS;
        self.permille = self.permille.saturating_add(permille);
        self.blocks += 1;
        self.report.blocks = self.report.blocks.saturating_add(1);
        let permille = u16::try_from(permille).unwrap_or(u16::MAX);
        self.report.slowest_permille = self.report.slowest_permille.max(permille);
    }

    pub(super) fn add_input(&mut self, ticks: u32) {
        let [input, ..] = &mut self.report.values;
        *input = ticks.max(*input);
    }

    pub(super) fn add_drawing(&mut self, ticks: u32) {
        let [_, drawing, ..] = &mut self.report.values;
        *drawing = ticks.max(*drawing);
    }

    pub(super) const fn add_picture(&mut self) {
        self.pictures = self.pictures.saturating_add(1);
    }

    pub(super) fn advance(&mut self, now: Time) {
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
    pub(super) const fn take(&mut self) -> LoadReport {
        let report = self.report;
        self.report.slowest_permille = 0;
        self.report.values = [0; 4];
        report
    }
}
