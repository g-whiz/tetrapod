//! Stands for the device on the host, so that the checks there cover the code that uses it.

#![expect(
    unsafe_code,
    reason = "the constructor has the signature of the one for the device"
)]

use core::{convert::Infallible, sync::atomic::AtomicU32};

use vave_project::{FlashPlace, PLACE_BYTES};

use crate::{Facts, HEADER_WORDS, Hardware, Job, Look, Refusal};

/// The device, which does not exist on the host.
#[derive(Debug)]
pub struct Device(Infallible);

impl Device {
    /// Takes the device.
    ///
    /// # Panics
    ///
    /// The function always panics on the host.
    ///
    /// # Safety
    ///
    /// The function has no conditions on the host.
    #[must_use]
    #[expect(clippy::panic, reason = "the host has no device to return")]
    pub unsafe fn take() -> Self {
        panic!("only an FM-1 has this device")
    }
}

impl Hardware for Device {
    fn ticks(&mut self) -> u32 {
        match self.0 {}
    }

    fn check_before_write(&mut self, _: &Facts, _: &AtomicU32) -> Result<(), Refusal> {
        match self.0 {}
    }

    fn look(&mut self, _: &mut Look) -> u32 {
        match self.0 {}
    }

    fn load_writer(&mut self) {
        match self.0 {}
    }

    fn has_writer(&mut self) -> bool {
        match self.0 {}
    }

    fn write(&mut self, _: &mut Job<'_>) -> u32 {
        match self.0 {}
    }

    fn remove_writer(&mut self) {
        match self.0 {}
    }

    fn application_header(&mut self) -> [u32; HEADER_WORDS] {
        match self.0 {}
    }

    fn window(&self, _: FlashPlace) -> &[u8; PLACE_BYTES] {
        match self.0 {}
    }

    fn discard(&mut self, _: FlashPlace) {
        match self.0 {}
    }
}
