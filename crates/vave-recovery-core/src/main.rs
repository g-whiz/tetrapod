//! The recovery core of vave-breaker: starts the watchdog, counts failed
//! starts, and enters download mode, the state in which the ROM of the chip
//! accepts firmware over USB.
//!
//! The program is linked on its own at a fixed address and embedded in the
//! firmware image, which calls it through [`vave_recovery::interface::Table`].
//! It keeps no static data. It takes every decision from `vave-recovery` and
//! only adds the register access.
//!
//! On the host the program only compiles, and it does nothing there.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod boot_record;
mod cpu;
mod download;
mod p33;
mod rec_key;
mod registers;
mod timer;

use core::ffi::c_void;

use vave_recovery::{
    ANSWER_BYTES, Bridge, Hold, Parameters, Path, Progress, Reason, StartDecision, Supervisor,
    interface::{MARKER, STATE_BYTES, Table, VERSION},
};

#[cfg(not(target_os = "none"))]
fn main() {}

#[expect(clippy::cast_possible_truncation, reason = "the answer has 12 bytes")]
const ANSWER_LENGTH: u32 = ANSWER_BYTES as u32;

struct State {
    progress: Progress,
    supervisor: Supervisor,
}

#[cfg(target_os = "none")]
const _: () = assert!(size_of::<State>() <= STATE_BYTES && align_of::<State>() <= 4);

#[cfg_attr(
    target_os = "none",
    expect(
        unsafe_code,
        reason = "the linker places the table by the name of its section"
    )
)]
#[cfg_attr(target_os = "none", unsafe(link_section = ".recovery_table"))]
#[cfg_attr(target_os = "none", unsafe(no_mangle))]
#[used]
static RECOVERY_TABLE: Table = Table {
    marker: MARKER,
    version: VERSION,
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the state is far smaller than 4 GiB"
    )]
    state_bytes: STATE_BYTES as u32,
    start,
    progress,
    receive,
    tick,
    answer,
    answer_sent,
    hold_second_core,
    set_debug_access,
    shared_faults,
    clear_shared_faults,
};

#[expect(
    unsafe_code,
    reason = "the firmware passes the memory of the state as an address"
)]
unsafe extern "C" fn start(state: *mut c_void) {
    let old_timer = cpu::timer_before_start();
    timer::start();
    let reset_cause = p33::reset_cause();
    if p33::start_watchdog().is_err() {
        download::enter(Reason::Watchdog);
    }

    // The limit could cover the record.
    cpu::release_write_limit();
    cpu::record_cpu1(old_timer);
    let has_failed_hold = cpu::hold_cpu1().has_failed;
    let record = match StartDecision::new(boot_record::read(), reset_cause) {
        StartDecision::Run(record) => record.with_hold(Hold {
            has_failed: record.hold().has_failed || has_failed_hold,
            ..record.hold()
        }),
        StartDecision::EnterDownloadMode(reason) => download::enter(reason),
    };
    let written = boot_record::write(record);
    if rec_key::is_held() {
        download::enter(Reason::RecKey);
    }

    let mut supervisor = Supervisor::new(
        parameters(),
        record,
        reset_cause,
        registers::SYSTEM_RESET_CAUSE.read(),
    );
    if written.is_err() {
        supervisor.note_record_failure();
    }
    let new = State {
        progress: Progress::default(),
        supervisor,
    };
    // SAFETY: The caller reserves STATE_BYTES bytes at this address with an
    // alignment of four, which the assertion above shows to be enough, and
    // nothing else uses them.
    unsafe { state.cast::<State>().write(new) };
}

#[expect(
    unsafe_code,
    reason = "the linker script gives the address of the parameters"
)]
#[cfg(target_os = "none")]
fn parameters() -> Parameters {
    unsafe extern "C" {
        #[link_name = "__recovery_parameters"]
        static PARAMETERS: Parameters;
    }
    let parameters = &raw const PARAMETERS;
    // SAFETY: The image holds the three words of the parameters at this aligned
    // address, and every value of them is valid. The read is volatile because
    // the words may differ from the ones that this program was linked with.
    unsafe { parameters.read_volatile() }
}

#[cfg(not(target_os = "none"))]
const fn parameters() -> Parameters {
    Parameters::new(0, 0)
}

#[expect(
    unsafe_code,
    reason = "the firmware passes the memory of the state as an address"
)]
unsafe extern "C" fn progress(state: *mut c_void, path: u32) {
    if let Some(path) = Path::from_number(path) {
        // SAFETY: `start` filled the state. This call may interrupt another one
        // or be interrupted, but every access to the flags is an atomic one
        // through a shared reference, and the rest of the state is not touched.
        let progress = unsafe { &(*state.cast::<State>()).progress };
        progress.report(path);
    }
}

/// Returns the supervisor in the state.
///
/// # Safety
///
/// `state` is the address that `start` has filled, and no other reference to
/// the supervisor is in use.
#[expect(
    unsafe_code,
    reason = "the firmware passes the memory of the state as an address"
)]
unsafe fn supervisor<'a>(state: *mut c_void) -> &'a mut Supervisor {
    // SAFETY: The caller promises a filled state and sole use of this part of
    // it. `progress` uses the other part only.
    unsafe { &mut (*state.cast::<State>()).supervisor }
}

#[expect(
    unsafe_code,
    reason = "the firmware passes the memory of the state as an address"
)]
unsafe extern "C" fn receive(state: *mut c_void, byte: u32) {
    // SAFETY: The interface forbids that this call interrupts another one that
    // uses the supervisor.
    let supervisor = unsafe { supervisor(state) };
    if let Some(reason) = supervisor.receive(byte.to_le_bytes()[0]) {
        download::enter(reason);
    }
}

#[expect(
    unsafe_code,
    reason = "the firmware passes the memory of the state as an address"
)]
unsafe extern "C" fn tick(state: *mut c_void) {
    // SAFETY: `start` filled the state, and the flags are only used through
    // shared references.
    let progress = unsafe { &(*state.cast::<State>()).progress };
    // SAFETY: The interface forbids that this call interrupts another one that
    // uses the supervisor.
    let supervisor = unsafe { supervisor(state) };

    let bridge = if p33::is_idle() {
        Bridge::Idle
    } else {
        Bridge::Busy
    };
    let duties = supervisor.tick(timer::now(), progress.take(), bridge);
    if let Some(reason) = duties.enter_download_mode {
        download::enter(reason);
    }
    if duties.feed {
        p33::feed_watchdog();
    }
    if let Some(record) = duties.record
        && boot_record::write(record).is_err()
    {
        supervisor.note_record_failure();
    }
}

#[expect(
    unsafe_code,
    reason = "the firmware passes the state and the buffer as addresses"
)]
unsafe extern "C" fn answer(state: *mut c_void, buffer: *mut u8) -> u32 {
    // SAFETY: The interface forbids that this call interrupts another one that
    // uses the supervisor.
    let supervisor = unsafe { supervisor(state) };
    let Some(answer) = supervisor.answer() else {
        return 0;
    };
    // SAFETY: The caller passes the address of ANSWER_BYTES bytes that it does
    // not use during the call, and an array of bytes needs no alignment.
    unsafe { buffer.cast::<[u8; ANSWER_BYTES]>().write(answer) };
    ANSWER_LENGTH
}

#[expect(
    unsafe_code,
    reason = "the firmware passes the memory of the state as an address"
)]
unsafe extern "C" fn answer_sent(state: *mut c_void) {
    // SAFETY: The interface forbids that this call interrupts another one that
    // uses the supervisor.
    unsafe { supervisor(state) }.note_answer_sent();
}

extern "C" fn hold_second_core() -> u32 {
    (!cpu::hold_cpu1().has_failed).into()
}

extern "C" fn set_debug_access(open: u32) -> u32 {
    cpu::set_debug_access(open != 0).into()
}

extern "C" fn shared_faults() -> u32 {
    cpu::shared_faults()
}

extern "C" fn clear_shared_faults(faults: u32) {
    cpu::clear_shared_faults(faults);
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    cpu::mask_interrupts();
    loop {
        core::hint::spin_loop();
    }
}
