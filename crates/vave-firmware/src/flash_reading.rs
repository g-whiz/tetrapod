//! The settings of the flash controller, which nothing in the firmware writes.

/// What the controller is set to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlashSetting {
    /// The control register, with the read mode and the time between two accesses.
    pub(crate) control: u32,
    /// The divider of the clock.
    pub(crate) divider: u32,
}

impl FlashSetting {
    const EXPECTED_DIVIDER: u32 = 1;
    const EXPECTED_PAUSE: u32 = 9;

    /// Returns whether the divider and the pause between two accesses belong to the clock of
    /// 320 MHz, and the read mode is one that M-Bootloader can set: output over four lines,
    /// also with the address over four lines, and also without a command for each read.
    pub(crate) const fn is_expected(self) -> bool {
        self.divider == Self::EXPECTED_DIVIDER
            && self.control >> 20 & 0xf == Self::EXPECTED_PAUSE
            && matches!(self.control >> 8 & 0xf, 3 | 5 | 7)
    }
}

/// Reads both registers once. `flash-constants` allows their addresses only in this function,
/// where a load follows each of them.
#[inline(never)]
pub(crate) fn read_flash_setting() -> FlashSetting {
    #[cfg(target_os = "none")]
    #[expect(unsafe_code, reason = "no safe function reads these registers")]
    // SAFETY: Both loads read an aligned register and change nothing but the two results.
    // Other firmware reads both while its code runs from the flash.
    unsafe {
        let (control, divider);
        core::arch::asm!(
            "{address} = 0x40200",
            "{control} = [{address}+0]",
            "{address} = 0x40204",
            "{divider} = [{address}+0]",
            address = out(reg) _,
            control = out(reg) control,
            divider = out(reg) divider,
            options(nostack),
        );
        FlashSetting { control, divider }
    }
    #[cfg(not(target_os = "none"))]
    FlashSetting {
        control: 0,
        divider: 0,
    }
}
