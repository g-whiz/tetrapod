/// The limits that differ between builds of the firmware.
///
/// The firmware image holds them as three words outside the recovery core, so
/// that the core is the same in every build.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parameters {
    keep_alive_s: u32,
    clear_after_s: u32,
    clear_needs_exchange: u32,
}

impl Parameters {
    /// Creates limits that need no exchange with a host.
    ///
    /// The core enters download mode after `keep_alive_s` seconds without a
    /// keep-alive message, or never when it is 0. It clears the failed-boot
    /// counter once every path has run again after `clear_after_s` seconds.
    #[must_use]
    pub const fn new(keep_alive_s: u32, clear_after_s: u32) -> Self {
        Self {
            keep_alive_s,
            clear_after_s,
            clear_needs_exchange: 0,
        }
    }

    /// Also requires a keep-alive message and its answer before the failed-boot
    /// counter is cleared.
    #[must_use]
    pub const fn with_exchange_before_clearing(self) -> Self {
        Self {
            clear_needs_exchange: 1,
            ..self
        }
    }

    pub(crate) const fn keep_alive_ms(&self) -> Option<u32> {
        match self.keep_alive_s {
            0 => None,
            seconds => Some(seconds.saturating_mul(1000)),
        }
    }

    pub(crate) const fn clear_after_ms(&self) -> u32 {
        self.clear_after_s.saturating_mul(1000)
    }

    pub(crate) const fn clear_needs_exchange(&self) -> bool {
        self.clear_needs_exchange != 0
    }
}
