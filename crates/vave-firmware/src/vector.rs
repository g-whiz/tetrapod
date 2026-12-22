//! The entries of the service interrupt and of processor exceptions, and the
//! registers that lead to them.

#[cfg(target_os = "none")]
pub(crate) use device::{enable_exceptions, enable_service};

#[cfg(not(target_os = "none"))]
pub(crate) const fn enable_exceptions() {}

/// Checks on the host that the handler has the type that the entry calls.
#[cfg(not(target_os = "none"))]
pub(crate) const fn enable_service() {
    let _: extern "C" fn() = crate::service::handle;
}

#[cfg(target_os = "none")]
mod device {
    #![expect(
        unsafe_code,
        reason = "Rust has no interrupt handlers for this processor"
    )]

    use core::{
        arch::{asm, global_asm},
        ptr::with_exposed_provenance_mut,
    };

    const VECTORS: usize = 0x01c7_fe00;
    const CONFIGURATION: usize = 0x01ee_f100;
    const EXCEPTION_CAUSES: usize = 0x01ee_f0d4;

    // The return from an interrupt differs from the return of a function, and
    // the interrupted code expects the registers that a function may change to
    // stay as they are. The acknowledgement of the timer must reach it before
    // the return, or the interrupt could be taken twice.
    global_asm!(
        ".section .text.vave_service_entry,\"ax\",@progbits",
        ".p2align 1",
        ".globl vave_service_entry",
        "vave_service_entry:",
        "[--sp] = {{psr, reti}}",
        "[--sp] = {{rets, r3-r0}}",
        "call {handle}",
        "{{rets, r3-r0}} = [sp++]",
        "{{psr, reti}} = [sp++]",
        "csync",
        "rti",
        handle = sym crate::service::handle,
    );

    // An exception may come from a bad stack pointer, so its entry uses no
    // stack. Nothing feeds the watchdog any more, so it resets the chip.
    global_asm!(
        ".section .text.vave_exception_entry,\"ax\",@progbits",
        ".p2align 1",
        ".globl vave_exception_entry",
        "vave_exception_entry:",
        "cli",
        "csync",
        "1: goto 1b",
    );

    unsafe extern "C" {
        fn vave_service_entry();
        fn vave_exception_entry();
    }

    /// The number of an interrupt source and the entry that it leads to.
    ///
    /// The constants below are the only values.
    struct Source {
        number: usize,
        entry: unsafe extern "C" fn(),
    }

    const EXCEPTION: Source = Source {
        number: 1,
        entry: vave_exception_entry,
    };
    const TIMER2: Source = Source {
        number: 6,
        entry: vave_service_entry,
    };

    /// The configuration of the first eight sources, with four bits for each:
    /// the priority above the bit that enables the source.
    const EXCEPTION_ONLY: u32 = 0b1111 << (4 * EXCEPTION.number);
    const EXCEPTION_AND_TIMER2: u32 = EXCEPTION_ONLY | 0b0011 << (4 * TIMER2.number);

    impl Source {
        fn set_vector(&self) {
            let entry = (self.entry as *const ()).expose_provenance() as u32;
            let vector = with_exposed_provenance_mut::<u32>(VECTORS + 4 * self.number);
            // SAFETY: The word is the vector of this source, above all memory
            // that Rust manages, and the source is off. The recovery core has
            // released the write limit that could protect it.
            unsafe { vector.write_volatile(entry) };
            // SAFETY: The instruction only orders the write before the next one.
            unsafe { asm!("csync") };
        }
    }

    /// Writes the configuration of the first eight sources.
    ///
    /// The setting of the exception source reads as 0 although it applies, so a
    /// word that is read, changed, and written back would switch it off.
    fn configure(sources: u32) {
        let configuration = with_exposed_provenance_mut::<u32>(CONFIGURATION);
        // SAFETY: The word is one of the two constants above, and the vector of
        // each source in it is set. No other code uses these sources.
        unsafe { configuration.write_volatile(sources) };
    }

    /// Lets a processor exception stop the image for good.
    pub(crate) fn enable_exceptions() {
        let causes = with_exposed_provenance_mut::<u32>(EXCEPTION_CAUSES);
        // SAFETY: Each bit written as 1 forgets one cause of an exception. One
        // that the bootloader left behind would stop every start.
        unsafe { causes.write_volatile(u32::MAX) };
        EXCEPTION.set_vector();
        configure(EXCEPTION_ONLY);
    }

    /// Lets TIMER2 interrupt the main loop.
    pub(crate) fn enable_service() {
        TIMER2.set_vector();
        configure(EXCEPTION_AND_TIMER2);
    }
}
