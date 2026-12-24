//! The entries of the timer interrupt and of processor exceptions.

#[cfg(target_os = "none")]
pub(crate) use device::{enable_exceptions, enable_service};

#[cfg(not(target_os = "none"))]
pub(crate) const fn enable_exceptions() -> u32 {
    0
}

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

    const EXCEPTION_VECTOR: usize = 0x01c7_fe04;
    const TIMER2_VECTOR: usize = 0x01c7_fe18;
    const CONFIGURATION: usize = 0x01ee_f100;
    const EXCEPTION_CAUSES: usize = 0x01ee_f0d4;

    /// Four bits for each source: the priority above the bit that enables the source.
    const EXCEPTION_ONLY: u32 = 0b1111 << 4;
    const EXCEPTION_AND_TIMER2: u32 = EXCEPTION_ONLY | 0b0011 << 24;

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

    // The start-up code copies this section to RAM with the data. There, the entry can be
    // fetched while the flash window is off.
    global_asm!(
        ".section .cpu1.text.vave_exception_entry,\"ax\",@progbits",
        ".p2align 2",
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

    fn set_vector(vector: usize, entry: unsafe extern "C" fn()) -> u32 {
        let entry = (entry as *const ()).expose_provenance() as u32;
        let vector = with_exposed_provenance_mut::<u32>(vector);
        // SAFETY: The word is one of the two vectors above, outside all memory that Rust
        // manages, and its source is off.
        unsafe { vector.write_volatile(entry) };
        // SAFETY: The instruction only orders the write before the next one.
        unsafe { asm!("csync") };
        entry
    }

    fn configure(sources: u32) {
        let configuration = with_exposed_provenance_mut::<u32>(CONFIGURATION);
        // SAFETY: The word is one of the two constants above, and the vector of each source in
        // it is set. No other code uses these sources.
        unsafe { configuration.write_volatile(sources) };
    }

    /// Lets a processor exception stop the image for good, and returns the address of the
    /// entry.
    pub(crate) fn enable_exceptions() -> u32 {
        let causes = with_exposed_provenance_mut::<u32>(EXCEPTION_CAUSES);
        // SAFETY: Each bit written as 1 forgets one cause of an exception.
        unsafe { causes.write_volatile(u32::MAX) };
        let entry = set_vector(EXCEPTION_VECTOR, vave_exception_entry);
        configure(EXCEPTION_ONLY);
        entry
    }

    /// Lets TIMER2 interrupt the main loop.
    pub(crate) fn enable_service() {
        set_vector(TIMER2_VECTOR, vave_service_entry);
        configure(EXCEPTION_AND_TIMER2);
    }
}
