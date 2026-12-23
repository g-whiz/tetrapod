use core::ptr::with_exposed_provenance_mut;

pub(crate) const TIMER4_CONTROL: Register = Register(0x1_0800);
pub(crate) const TIMER4_COUNT: Register = Register(0x1_0804);
pub(crate) const TIMER4_PERIOD: Register = Register(0x1_0808);
pub(crate) const CYCLE_COUNT: Register = Register(0x01ee_e218);
pub(crate) const COUNTER_CONTROL: Register = Register(0x01ee_e344);

/// A register that the program uses. The constants above are its only values.
#[derive(Clone, Copy)]
pub(crate) struct Register(usize);

impl Register {
    #[expect(unsafe_code, reason = "a register needs volatile access")]
    pub(crate) fn read(self) -> u32 {
        if cfg!(target_os = "none") {
            // SAFETY: Every value of this type is a constant above, which names an
            // aligned and readable register outside all memory that Rust manages.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).read_volatile() }
        } else {
            0
        }
    }

    #[expect(unsafe_code, reason = "a register needs volatile access")]
    pub(crate) fn write(self, value: u32) {
        if cfg!(target_os = "none") {
            // SAFETY: As for `read`. No write to these registers changes memory.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).write_volatile(value) };
        }
    }
}

/// Waits until the accesses before it have ended.
#[cfg_attr(
    target_os = "none",
    expect(unsafe_code, reason = "Rust has no other way to order bus accesses")
)]
#[inline(always)]
pub(crate) fn synchronize() {
    #[cfg(target_os = "none")]
    // SAFETY: The instruction has no effect but the order of memory accesses.
    unsafe {
        core::arch::asm!("csync");
    }
}
