//! The entries of the service interrupt and of processor exceptions, the registers
//! that lead to them, and the cell for the data of the handler.

use core::cell::UnsafeCell;

#[cfg(target_os = "none")]
pub(crate) use device::{enable_exceptions, enable_service};

#[cfg(not(target_os = "none"))]
pub(crate) const fn enable_exceptions() -> u32 {
    0
}

/// Checks on the host that the handler has the type that the entry calls.
#[cfg(not(target_os = "none"))]
pub(crate) const fn enable_service() {
    let _: extern "C" fn() = crate::handle_service;
}

/// What the handler of the service interrupt owns once the interrupt is enabled.
pub(crate) struct HandlerCell<T>(UnsafeCell<Option<T>>);

#[expect(
    unsafe_code,
    reason = "an interrupt handler reaches its data only through a static"
)]
// SAFETY: The callers of `fill` and `with` promise that these never run at the same
// time. Both run on CPU0, so a value that must stay on one processor may be inside.
unsafe impl<T> Sync for HandlerCell<T> {}

impl<T> HandlerCell<T> {
    pub(crate) const fn new() -> Self {
        Self(UnsafeCell::new(None))
    }

    /// Stores what the handler will use.
    ///
    /// # Safety
    ///
    /// The service interrupt is off.
    #[expect(
        unsafe_code,
        reason = "an interrupt handler reaches its data only through a static"
    )]
    pub(crate) unsafe fn fill(&self, value: T) {
        // SAFETY: The interrupt is off, so nothing else uses the cell.
        unsafe { *self.0.get() = Some(value) };
    }

    /// Lets the handler use its data, if the cell is filled.
    ///
    /// # Safety
    ///
    /// Only the handler of the service interrupt calls it, and `run` does not call it
    /// again.
    #[expect(
        unsafe_code,
        reason = "an interrupt handler reaches its data only through a static"
    )]
    pub(crate) unsafe fn with(&self, run: impl FnOnce(&mut T)) {
        // SAFETY: The cell was filled before the interrupt was enabled, only the
        // handler uses it now, and a handler does not interrupt itself.
        if let Some(value) = unsafe { &mut *self.0.get() } {
            run(value);
        }
    }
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

    use vave_recovery::{Mailbox, interface::Table};

    use crate::{
        panel_lines::{PORT_A_ADDRESS, PORT_A_LIGHTS, PORT_H_ADDRESS, PORT_H_LIGHTS},
        stop::{AUDIO_CONTROL_ADDRESS, AUDIO_RUN},
    };

    const VECTORS: usize = 0x01c7_fe00;
    const CONFIGURATION: usize = 0x01ee_f100;
    const EXCEPTION_CAUSES: usize = 0x01ee_f0d4;
    /// The same causes of the second processor.
    const SECOND_CAUSES: usize = 0x01ee_f2d4;
    /// The place in the table of the recovery core of the function that returns the causes
    /// that both processors share.
    const SHARED_FAULTS: usize = core::mem::offset_of!(Table, shared_faults);
    /// The register that this function reads. A build that turns the flash window off reads it
    /// without the core, which lies behind the window. The emulator uses the same address for its
    /// log, and an image that holds it whole outside the core is refused as one for the emulator.
    const FAULTS: (usize, usize) = (0x01ee_e200, 0x44);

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
        handle = sym crate::handle_service,
    );

    /// The section of the entry of exceptions. The start-up code copies the second one to RAM
    /// with the data, for a build that turns the flash window off.
    #[cfg(not(any(feature = "store-read", feature = "store")))]
    macro_rules! exception_section {
        () => {
            ".section .text.vave_exception_entry,\"ax\",@progbits"
        };
    }
    #[cfg(any(feature = "store-read", feature = "store"))]
    macro_rules! exception_section {
        () => {
            ".section .cpu1.text.vave_exception_entry,\"ax\",@progbits"
        };
    }

    // An exception may come from a bad stack pointer, so its entry uses no
    // stack. Nothing feeds the watchdog any more, so it resets the chip. The
    // lights go off first, because a lit one would get its full current until then, and the
    // audio output, which would repeat its last two blocks.
    // The second processor stores what it knows and stops, and the first one goes on.
    global_asm!(
        exception_section!(),
        ".p2align 1",
        ".globl vave_exception_entry",
        "vave_exception_entry:",
        "cli",
        "csync",
        ".if {starts_second_core}",
        "r0 = cnum",
        "if (r0 == 0) goto 2f",
        "r0 = {fault}",
        "r1 = {causes}",
        "r1 = [r1+0]",
        "[r0+4] = r1",
        "r1 = reti",
        "[r0+8] = r1",
        ".if {turns_window_off}",
        "r0 = {fault_registers}",
        "r0 = [r0+{faults}]",
        ".else",
        "r1 = __recovery_core",
        "r1 = [r1+{shared_faults}]",
        "call r1",
        ".endif",
        "r1 = {fault}",
        "[r1+12] = r0",
        "r0 = r1",
        "csync",
        "r1 = {marker}",
        "[r0+0] = r1",
        "csync",
        "3: goto 3b",
        "2:",
        ".endif",
        "r0 = {port_a}",
        "r1 = [r0+0]",
        "r2 = {dark_a}",
        "r1 = r1 & r2",
        "[r0+0] = r1",
        "r0 = {port_h}",
        "r1 = [r0+0]",
        "r2 = {dark_h}",
        "r1 = r1 & r2",
        "[r0+0] = r1",
        "r0 = {audio_control}",
        "r1 = [r0+0]",
        "r2 = {audio_stopped}",
        "r1 = r1 & r2",
        "[r0+0] = r1",
        "csync",
        "1: goto 1b",
        starts_second_core = const crate::recovery::STARTS_SECOND_CORE as u32,
        fault = const Mailbox::FAULT,
        causes = const SECOND_CAUSES,
        shared_faults = const SHARED_FAULTS,
        turns_window_off = const cfg!(any(feature = "store-read", feature = "store")) as u32,
        fault_registers = const FAULTS.0,
        faults = const FAULTS.1,
        marker = const Mailbox::FAULT_MARKER,
        port_a = const PORT_A_ADDRESS,
        dark_a = const !PORT_A_LIGHTS,
        port_h = const PORT_H_ADDRESS,
        dark_h = const !PORT_H_LIGHTS,
        audio_control = const AUDIO_CONTROL_ADDRESS,
        audio_stopped = const !AUDIO_RUN,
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
        fn set_vector(&self) -> u32 {
            let entry = (self.entry as *const ()).expose_provenance() as u32;
            let vector = with_exposed_provenance_mut::<u32>(VECTORS + 4 * self.number);
            // SAFETY: The word is the vector of this source, above all memory
            // that Rust manages, and the source is off. The recovery core has
            // released the write limit that could protect it.
            unsafe { vector.write_volatile(entry) };
            // SAFETY: The instruction only orders the write before the next one.
            unsafe { asm!("csync") };
            entry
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

    /// Lets a processor exception stop the image for good, and returns the address of the entry.
    pub(crate) fn enable_exceptions() -> u32 {
        let causes = with_exposed_provenance_mut::<u32>(EXCEPTION_CAUSES);
        // SAFETY: Each bit written as 1 forgets one cause of an exception. One
        // that the bootloader left behind would stop every start.
        unsafe { causes.write_volatile(u32::MAX) };
        let entry = EXCEPTION.set_vector();
        configure(EXCEPTION_ONLY);
        entry
    }

    /// Lets TIMER2 interrupt the main loop.
    pub(crate) fn enable_service() {
        TIMER2.set_vector();
        configure(EXCEPTION_AND_TIMER2);
    }
}
