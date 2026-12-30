//! The registers that start and hold the second processor, and the program that waits for work
//! on it.

#![expect(
    unsafe_code,
    reason = "Rust has no safe form of another processor, its registers, and its program"
)]

use core::{
    arch::{asm, global_asm},
    ops::Range,
    ptr::{self, with_exposed_provenance, with_exposed_provenance_mut},
};

use vave_app::Job;
#[cfg(any(feature = "store-read", feature = "store"))]
use vave_hal::Facts;
use vave_recovery::{Mailbox, StepOutcome, TICKS_PER_MS};

use super::{has_fault, wait};
use crate::{
    ram_code,
    recovery::{clear_shared_faults, hold_second_core, set_debug_access, shared_faults},
    stop::halt_masked,
    vector,
};

/// The RAM of the program that waits for work: its stack, one that only the start uses,
/// and its mailbox. The linker assigns nothing here, and no program that runs after a
/// reset uses it.
const STACK: usize = 0x01c7_c000;
const STACK_END: usize = 0x01c7_ec00;
const SUPERVISOR_STACK_END: usize = 0x01c7_ef00;
/// The lowest bytes of the stack, which a check of CPU1 protects. CPU0 looks at them too.
const GUARD_BYTES: usize = 256;
const FILL: u32 = 0x4331_5354;
/// The word in which CPU1 says that it waits in RAM.
#[cfg(any(feature = "store-read", feature = "store"))]
pub(crate) const PARKING: u32 = SUPERVISOR_STACK_END as u32 + 40;

const START_TICKS: u32 = 20 * TICKS_PER_MS;

#[derive(Clone, Copy)]
struct Word(usize);

impl Word {
    /// The number of the last piece of work, its kind, its address, and a check word.
    /// Only CPU0 writes them.
    const REQUEST: Self = Self(SUPERVISOR_STACK_END);
    const KIND: Self = Self(SUPERVISOR_STACK_END + 4);
    const JOB: Self = Self(SUPERVISOR_STACK_END + 8);
    const CHECK: Self = Self(SUPERVISOR_STACK_END + 12);
    /// Only CPU1 writes these, except that CPU0 empties them before the start.
    const READY: Self = Self(SUPERVISOR_STACK_END + 32);
    const DONE: Self = Self(SUPERVISOR_STACK_END + 36);
    /// Holds [`Facts::PARKED`] while CPU1 waits in RAM.
    #[cfg(any(feature = "store-read", feature = "store"))]
    const PARKED: Self = Self(PARKING as usize);
    /// The sum of the words that CPU1 has read last.
    #[cfg(any(feature = "store-read", feature = "store"))]
    const SUM: Self = Self(SUPERVISOR_STACK_END + 44);
    /// Anything but 0 keeps a CPU1 that waits there. Only CPU0 writes it.
    #[cfg(any(feature = "store-read", feature = "store"))]
    const STAY: Self = Self(SUPERVISOR_STACK_END + 16);

    const TIMER4_COUNT: Self = Self(0x1_0804);
    const BUS_DIVIDERS: Self = Self(0x1_0008);
    const CPU1_CONTROL: Self = Self(0x01ee_e004);
    /// The last and the first address of each window in which code may run.
    const WINDOWS: [Self; 4] = {
        let [[first, last], [second_first, second_last]] = ram_code::WINDOWS;
        [
            Self(last),
            Self(first),
            Self(second_last),
            Self(second_first),
        ]
    };
    const CPU1_INTERRUPTS: Self = Self(0x01ee_f300);
    const CPU1_INTERRUPTS_CLEAR: Self = Self(0x01ee_f3a4);
    const CPU1_CHECKS: Self = Self(0x01ee_f2d0);
    /// The last and the first address of each stack of CPU1.
    const CPU1_STACKS: [Self; 4] = [
        Self(0x01ee_f2d8),
        Self(0x01ee_f2dc),
        Self(0x01ee_f2e0),
        Self(0x01ee_f2e4),
    ];
    /// The word from which the ROM takes the address where CPU1 begins.
    const ENTRY: Self = Self(0x01c7_fff8);

    #[expect(clippy::inline_always, reason = "CPU1 reads its mailbox from RAM only")]
    #[inline(always)]
    fn read(self) -> u32 {
        // SAFETY: Every value is a constant above, which names an aligned word outside
        // the memory of Rust. No read changes anything.
        unsafe { with_exposed_provenance::<u32>(self.0).read_volatile() }
    }

    #[expect(
        clippy::inline_always,
        reason = "CPU1 writes its mailbox from RAM only"
    )]
    #[inline(always)]
    fn write(self, value: u32) {
        // SAFETY: As for `read`. No write changes memory that Rust manages.
        unsafe { with_exposed_provenance_mut::<u32>(self.0).write_volatile(value) };
    }

    const fn at(self, index: usize) -> Self {
        Self(self.0 + 4 * index)
    }
}

const CPU1_INTERRUPT_WORDS: usize = 32;
const START_CPU1: u32 = 1 << 3;
const HOLD: u32 = 1 << 1;
const RUN: u32 = 1 << 3;
const STACK_CHECK: u32 = 1 << 3;
/// The checks that felucca-bsp switches off on CPU1: that for divisions by 0, and five
/// that it does not name.
const OTHER_CHECKS: u32 = 1 << 2 | 0x1f << 16;

/// Waits until the memory accesses before it have reached the bus.
#[expect(
    clippy::inline_always,
    reason = "the program of CPU1 must not call flash"
)]
#[inline(always)]
pub(crate) fn synchronize() {
    // SAFETY: The instruction only orders memory accesses.
    unsafe { asm!("csync") };
}

/// Lets the ROM start CPU1 at `entry`, waits until it answers, and restores everything
/// that the start needed. Holds CPU1 again when it does not answer or a new fault is
/// there.
///
/// The caller has masked interrupts and knows that the address lies in a window.
pub(super) fn release(entry: usize, has_answered: impl Fn() -> bool) -> Result<(), StepOutcome> {
    vector::enable_exceptions();
    for index in 0..CPU1_INTERRUPT_WORDS {
        Word::CPU1_INTERRUPTS.at(index).write(0);
    }
    Word::CPU1_INTERRUPTS_CLEAR.write(0xff);
    let access = set_debug_access(true);
    let windows = Word::WINDOWS.map(Word::read);
    // The ROM lies outside the usual windows.
    for (word, bound) in Word::WINDOWS.into_iter().zip([u32::MAX, 0, u32::MAX, 0]) {
        word.write(bound);
    }
    let old_faults = shared_faults();
    let old_entry = Word::ENTRY.read();
    let dividers = Word::BUS_DIVIDERS.read();
    Word::ENTRY.write(entry as u32);
    Word::BUS_DIVIDERS.write(dividers | START_CPU1);
    synchronize();
    Word::CPU1_CONTROL.write(Word::CPU1_CONTROL.read() | RUN);
    Word::CPU1_CONTROL.write(Word::CPU1_CONTROL.read() & !HOLD);
    synchronize();
    let is_running = wait(START_TICKS, has_answered);

    // The ROM may have closed the access.
    set_debug_access(true);
    let new_faults = shared_faults() & !old_faults;
    clear_shared_faults(new_faults);
    Word::BUS_DIVIDERS.write(dividers);
    Word::ENTRY.write(old_entry);
    for (word, bound) in Word::WINDOWS.into_iter().zip(windows) {
        word.write(bound);
    }
    synchronize();
    set_debug_access(access);
    let outcome = if new_faults != 0 {
        StepOutcome::FaultAtStart
    } else if is_running {
        return Ok(());
    } else {
        StepOutcome::NoAnswer
    };
    Err(if hold_second_core() {
        outcome
    } else {
        StepOutcome::HoldLost
    })
}

/// Holds CPU1 from the main loop, whose interrupts are on. The recovery core uses the same
/// registers in an interrupt.
pub(super) fn hold_beside_interrupts() -> bool {
    // SAFETY: The instructions only change the interrupt state, and the second one restores
    // it. The main loop never runs with interrupts masked.
    unsafe { asm!("cli", "csync") };
    let is_held = hold_second_core();
    // SAFETY: As above.
    unsafe { asm!("sti", "csync") };
    is_held
}

/// Holds CPU1 as [`hold_beside_interrupts`] does, also at the start, where interrupts are masked
/// and stay so.
#[cfg(any(feature = "store-read", feature = "store"))]
pub(super) fn hold_at_any_time() {
    /// Both gates of the interrupts.
    const GATES: u32 = 0x300;

    let setting: u32;
    // SAFETY: The instruction only copies a register.
    unsafe { asm!("{} = icfg", out(reg) setting) };
    // SAFETY: Closed gates only delay the interrupts.
    unsafe { asm!("icfg = {}", "csync", in(reg) setting & !GATES) };
    hold_second_core();
    // SAFETY: The setting is the one from above, on the same processor.
    unsafe { asm!("icfg = {}", "csync", in(reg) setting) };
}

// The ROM jumps here on CPU1 with unknown stacks. The return from an interrupt is the way
// to the mode in which the image itself runs, with the other stack pointer. The whole path
// is in the section that the start-up code copies into RAM.
global_asm!(
    ".section .cpu1.text.vave_second_core_entry,\"ax\",@progbits",
    ".p2align 2",
    ".globl vave_second_core_entry",
    ".type vave_second_core_entry, @function",
    "vave_second_core_entry:",
    "cli",
    "r0 = 0",
    "icfg = r0",
    "usp = {stack}",
    "sp = {supervisor}",
    "ssp = {supervisor}",
    "reti = {main}",
    "rti",
    stack = const STACK_END,
    supervisor = const SUPERVISOR_STACK_END,
    main = sym vave_second_core_main,
);

// An illegal instruction, which the chip answers with an exception. If it does not, CPU1
// stops here.
#[cfg(feature = "recovery-test")]
global_asm!(
    ".section .cpu1.text.vave_second_core_fault,\"ax\",@progbits",
    ".p2align 2",
    ".globl vave_second_core_fault",
    ".type vave_second_core_fault, @function",
    "vave_second_core_fault:",
    ".long 0x1e01e800",
    "1: goto 1b",
);

unsafe extern "C" {
    fn vave_second_core_entry();
    #[cfg(feature = "recovery-test")]
    fn vave_second_core_fault() -> !;
}

pub(super) fn worker_entry() -> usize {
    (vave_second_core_entry as *const ()).expose_provenance()
}

/// Returns whether the processor may run the program of CPU1 and the functions of the sound
/// engine from RAM.
pub(super) fn may_run() -> bool {
    let windows = ram_code::windows();
    windows.allow(worker_code()) && windows.allow_code()
}

/// Returns where the entry and the program of CPU1 lie.
fn worker_code() -> Range<u32> {
    let main = (vave_second_core_main as *const ()).expose_provenance();
    let entry = worker_entry();
    entry.min(main) as u32..entry.max(main) as u32 + WORKER_BYTES
}

/// A piece of work for CPU1 that borrows nothing.
pub(super) enum Work {
    Nothing,
    /// Raises the counter of the mailbox and never ends.
    #[cfg(feature = "recovery-test")]
    Endless,
    #[cfg(feature = "recovery-test")]
    Fault,
    /// Waits in RAM until [`release_parked`].
    #[cfg(any(feature = "store-read", feature = "store"))]
    Park,
    /// Adds up some words of the flash window from this address on.
    #[cfg(any(feature = "store-read", feature = "store"))]
    Sum(FlashWords),
}

/// Some words of the application in the flash window.
#[cfg(any(feature = "store-read", feature = "store"))]
#[derive(Clone, Copy)]
pub(super) struct FlashWords(u32);

#[cfg(any(feature = "store-read", feature = "store"))]
impl FlashWords {
    /// The first address behind the header of the application, which every image fills for
    /// longer than all parts take.
    const START: u32 = 0x0200_0120;
    const COUNT: u32 = 512;
    const PARTS: u32 = 64;

    /// Returns one of the places, which follow each other from the start of the application on.
    pub(super) const fn part(number: u32) -> Self {
        Self(Self::START + number % Self::PARTS * Self::COUNT * 4)
    }

    /// Returns the sum, as it is read through the window.
    #[expect(
        clippy::inline_always,
        reason = "the program of CPU1 must not call flash"
    )]
    #[inline(always)]
    pub(super) fn sum(self) -> u32 {
        let mut sum = 0_u32;
        let mut index = 0;
        while index < Self::COUNT {
            sum = sum.rotate_left(1) ^ Word((self.0 + 4 * index) as usize).read();
            index += 1;
        }
        sum
    }
}

/// More than the program takes, which lies behind one of the two addresses.
const WORKER_BYTES: u32 = 1024;

const NOTHING: u32 = 1;
#[cfg(feature = "recovery-test")]
const ENDLESS: u32 = 2;
#[cfg(feature = "recovery-test")]
const FAULT: u32 = 3;
const JOB: u32 = 4;
#[cfg(any(feature = "store-read", feature = "store"))]
const PARK: u32 = 5;
#[cfg(any(feature = "store-read", feature = "store"))]
const SUM: u32 = 6;

#[expect(
    clippy::inline_always,
    reason = "the program of CPU1 must not call flash"
)]
#[inline(always)]
const fn check_word(request: u32, kind: u32, job: u32) -> u32 {
    request.wrapping_mul(0x9e37_79b1) ^ kind.rotate_left(16) ^ job ^ 0x5a5a_c3c3
}

/// Fills the stacks, whose lowest part shows later whether CPU1 left its stack, and empties
/// the mailbox.
pub(super) fn prepare_stacks() {
    for address in (STACK..SUPERVISOR_STACK_END).step_by(4) {
        Word(address).write(FILL);
    }
    for index in 0..16 {
        Word::REQUEST.at(index).write(0);
    }
    synchronize();
}

pub(super) fn stack_is_whole() -> bool {
    synchronize();
    (STACK..STACK + GUARD_BYTES)
        .step_by(4)
        .all(|address| Word(address).read() == FILL)
}

pub(super) fn is_ready() -> bool {
    synchronize();
    Word::READY.read() == Mailbox::MARKER
}

/// Hands a piece of work over. [`finished`] returns `request` once it is done.
pub(super) fn submit(request: u32, work: Work) {
    let (kind, place) = match work {
        Work::Nothing => (NOTHING, 0),
        #[cfg(feature = "recovery-test")]
        Work::Endless => (ENDLESS, 0),
        #[cfg(feature = "recovery-test")]
        Work::Fault => (FAULT, 0),
        #[cfg(any(feature = "store-read", feature = "store"))]
        Work::Park => {
            Word::STAY.write(1);
            (PARK, 0)
        }
        #[cfg(any(feature = "store-read", feature = "store"))]
        Work::Sum(words) => (SUM, words.0),
    };
    write_request(request, kind, place);
}

/// Returns whether CPU1 waits in RAM.
#[cfg(any(feature = "store-read", feature = "store"))]
pub(super) fn is_parked() -> bool {
    synchronize();
    Word::PARKED.read() == Facts::PARKED
}

/// Empties the word in which CPU1 says that it waits, before CPU1 runs.
#[cfg(any(feature = "store-read", feature = "store"))]
pub(crate) fn forget_parking() {
    Word::PARKED.write(0);
    synchronize();
}

/// Lets a CPU1 that waits in RAM go on. [`finished`] shows that it does.
#[cfg(any(feature = "store-read", feature = "store"))]
pub(super) fn release_parked() {
    Word::STAY.write(0);
    synchronize();
}

/// Returns the last sum of CPU1.
#[cfg(any(feature = "store-read", feature = "store"))]
pub(super) fn last_sum() -> u32 {
    synchronize();
    Word::SUM.read()
}

/// Runs `here` on CPU0 and `job` on CPU1. Returns only when CPU1 no longer uses what the
/// job borrows: with `true` if it has finished, and with `false` if it had a fault or took
/// longer than `ticks` after `here`, and is held. If the hold fails, this calls `note_loss`
/// and stops the image.
pub(super) fn run_beside(
    request: u32,
    ticks: u32,
    job: &mut Job<'_, '_>,
    here: impl FnOnce(),
    note_loss: impl FnOnce(),
) -> bool {
    let address = ptr::from_mut(needs_send(job)).expose_provenance() as u32;
    write_request(request, JOB, address);
    here();
    let has_ended = || finished() == request;
    if wait(ticks, || has_ended() || has_fault()) && has_ended() {
        return true;
    }
    if !hold_beside_interrupts() {
        note_loss();
        halt_masked();
    }
    false
}

/// Only [`run_beside`] may name a job, because it waits for the end of the borrow. The place of a
/// sum borrows nothing.
fn write_request(request: u32, kind: u32, job: u32) {
    Word::KIND.write(kind);
    Word::JOB.write(job);
    Word::CHECK.write(check_word(request, kind, job));
    synchronize();
    Word::REQUEST.write(request);
    synchronize();
}

/// Lets only values through that another processor may use.
const fn needs_send<T: Send>(value: &mut T) -> &mut T {
    value
}

pub(super) fn finished() -> u32 {
    synchronize();
    Word::DONE.read()
}

/// The program of CPU1. It never returns, takes no interrupt, and uses no lock.
/// `stack-depth-code` finds it by its name.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".cpu1.text.vave_second_core_main")]
extern "C" fn vave_second_core_main() -> ! {
    let [last, first] = [SUPERVISOR_STACK_END - 1, STACK + GUARD_BYTES];
    let bounds = [last, first, last, first];
    for (word, bound) in Word::CPU1_STACKS.into_iter().zip(bounds) {
        word.write(bound as u32);
    }
    let checks = Word::CPU1_CHECKS.read() & !OTHER_CHECKS;
    Word::CPU1_CHECKS.write(checks | STACK_CHECK);
    synchronize();
    Word::READY.write(Mailbox::MARKER);
    synchronize();
    let mut done = 0;
    loop {
        synchronize();
        let request = Word::REQUEST.read();
        if request == done {
            continue;
        }
        let (kind, job) = (Word::KIND.read(), Word::JOB.read());
        // A wrong read of a shared word gets another try.
        if Word::CHECK.read() != check_word(request, kind, job) {
            continue;
        }
        match kind {
            #[cfg(feature = "recovery-test")]
            ENDLESS => count_for_ever(),
            // SAFETY: The function takes nothing and returns nothing.
            #[cfg(feature = "recovery-test")]
            FAULT => unsafe { vave_second_core_fault() },
            JOB => {
                let job = with_exposed_provenance_mut::<Job<'_, '_>>(job as usize);
                // SAFETY: The check word shows that `run_beside` has handed this job over. It
                // borrows the job until this piece of work is done or CPU1 is held, and a
                // job may go to another processor.
                unsafe { &mut *job }.run(cycles);
            }
            #[cfg(any(feature = "store-read", feature = "store"))]
            PARK => vave_wait_in_ram(),
            #[cfg(any(feature = "store-read", feature = "store"))]
            SUM => Word::SUM.write(FlashWords(job).sum()),
            _ => {}
        }
        synchronize();
        done = request;
        Word::DONE.write(done);
    }
}

fn cycles() -> u32 {
    Word::TIMER4_COUNT.read()
}

/// Waits while CPU0 turns the flash window off. CPU1 takes no interrupts, and a word that it
/// reads wrong only leads it to the loop that waits for work, which lies in RAM too.
/// `check-flash-code` finds it by its name.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".cpu1.text.vave_wait_in_ram")]
#[inline(never)]
#[cfg(any(feature = "store-read", feature = "store"))]
extern "C" fn vave_wait_in_ram() {
    synchronize();
    Word::PARKED.write(Facts::PARKED);
    synchronize();
    while Word::STAY.read() != 0 {
        synchronize();
    }
    Word::PARKED.write(0);
}

#[expect(
    clippy::inline_always,
    reason = "the program of CPU1 must not call flash"
)]
#[inline(always)]
#[cfg(feature = "recovery-test")]
fn count_for_ever() -> ! {
    let mut count = 0_u32;
    loop {
        count = count.wrapping_add(1);
        Word(Mailbox::COUNTER).write(count);
        Word(Mailbox::TIME).write(Word::TIMER4_COUNT.read());
        synchronize();
    }
}
