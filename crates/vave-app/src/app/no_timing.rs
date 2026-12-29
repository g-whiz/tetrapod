use vave_demo::Sound;
use vave_recovery::LoadReport;
use vave_ui::Session;

use crate::clock::Clock;

/// Stands for the measurement in a build without it, which never has one.
#[derive(Debug)]
pub(super) enum SongTimer {}

impl SongTimer {
    pub(super) const fn start(_: &mut Option<Sound>, _: Clock) -> Option<Self> {
        None
    }

    pub(super) const fn needs_transfer(&self) -> bool {
        match *self {}
    }

    pub(super) const fn step(&mut self, _: &mut Session) {
        match *self {}
    }

    pub(super) const fn step_beside_transfer(&mut self) {
        match *self {}
    }

    pub(super) const fn take_report(&mut self, _: LoadReport) -> LoadReport {
        match *self {}
    }
}
