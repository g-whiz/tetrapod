/// The ticks of the 24 MHz crystal, which the firmware reads. A build that does not measure
/// never reads them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock(#[cfg(feature = "load-report")] fn() -> u32);

#[cfg(feature = "load-report")]
impl Clock {
    pub(crate) const fn new(cycles: fn() -> u32) -> Self {
        Self(cycles)
    }

    /// Returns the ticks since another call returned `start`.
    pub(crate) fn since(self, start: u32) -> u32 {
        self.now().wrapping_sub(start)
    }

    /// Returns the present ticks, which wrap around.
    ///
    /// It is never inlined, because the check of the stacks has to find each call through
    /// an address, and it knows this one by its name.
    #[inline(never)]
    pub(crate) fn now(self) -> u32 {
        (self.0)()
    }
}

#[cfg(not(feature = "load-report"))]
#[expect(
    clippy::unused_self,
    reason = "the callers use it as in a build that measures"
)]
impl Clock {
    pub(crate) const fn new(_: fn() -> u32) -> Self {
        Self()
    }

    pub(crate) const fn since(self, _: u32) -> u32 {
        0
    }

    pub(crate) const fn now(self) -> u32 {
        0
    }
}
