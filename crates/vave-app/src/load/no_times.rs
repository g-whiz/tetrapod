use vave_recovery::LoadReport;
use vave_ui::Time;

/// Stands for the measurement in a build without it, whose reports hold zeros instead.
#[derive(Debug, Default)]
pub(super) struct Times;

#[expect(
    clippy::unused_self,
    reason = "the callers use it as in a build that measures"
)]
impl Times {
    pub(super) const fn add_input(&self, _: u32) {}

    pub(super) const fn add_drawing(&self, _: u32) {}

    pub(super) const fn add_picture(&self) {}

    pub(super) const fn advance(&self, _: Time) {}

    pub(super) fn take(&self) -> LoadReport {
        LoadReport::default()
    }
}
