use vave_recovery::LoadReport;
use vave_ui::Time;

use crate::BLOCK_FRAMES;

/// The ticks of the 24 MHz crystal that a block lasts. A frame lasts 544.
const BLOCK_TICKS: u32 = 139_264;
const _: () = assert!(BLOCK_TICKS as usize == BLOCK_FRAMES * 544);
const SECOND_MILLIS: u32 = 1_000;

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

/// The bits of the third value for the headphone jack: whether its switch tells of a plug now,
/// before it has settled, and whether the output is stereo.
const PLUG_BIT: u32 = 8;
const STEREO_BIT: u32 = 9;

/// Counts what a [`LoadReport`] tells.
#[derive(Debug, Default)]
pub(crate) struct LoadMeter {
    second_start: Time,
    permille: u32,
    blocks: u32,
    pictures: u8,
    report: LoadReport,
    faults: u32,
    headphones: u32,
    counter_setting: u32,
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

    /// Notes a fault, which stays in the third value of every later report.
    pub(crate) const fn add_fault(&mut self, fault: Fault) {
        self.faults |= 1 << fault as u32;
    }

    /// Notes the state of the headphone jack, which is in the third value of every later report.
    pub(crate) fn note_headphones(&mut self, is_inserted: bool, is_stereo: bool) {
        self.headphones = u32::from(is_inserted) << PLUG_BIT | u32::from(is_stereo) << STEREO_BIT;
    }

    /// Notes the fourth value of every later report.
    #[cfg(feature = "measurement")]
    pub(crate) const fn note_counter_setting(&mut self, setting: u32) {
        self.counter_setting = setting;
    }

    pub(crate) const fn has_fault(&self, fault: Fault) -> bool {
        self.faults & 1 << fault as u32 != 0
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
        let mut report = self.report;
        let [_, _, state, counter_setting] = &mut report.values;
        *state = self.faults | self.headphones;
        *counter_setting = self.counter_setting;
        self.report.slowest_permille = 0;
        self.report.values = [0; 4];
        report
    }
}
