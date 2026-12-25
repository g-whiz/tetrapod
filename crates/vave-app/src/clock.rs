/// The ticks of the 24 MHz crystal, which the firmware reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock(fn() -> u32);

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
