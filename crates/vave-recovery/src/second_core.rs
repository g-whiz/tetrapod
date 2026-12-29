use core::iter::zip;

use crate::record::{CHECKSUM_SEED, update_checksum};

const START_MARKER: u32 = u32::from_le_bytes(*b"VBSC");
const MARK_MARKER: u32 = u32::from_le_bytes(*b"VBSM");
const REPORT_MARKER: u32 = u32::from_le_bytes(*b"VBSR");
const HOLD: u32 = 1 << 1;
const TICKS_PER_S: u32 = 24_000_000;

fn checksum(words: &[u32]) -> u32 {
    words.iter().copied().fold(CHECKSUM_SEED, update_checksum)
}

/// Returns the words of a record: its marker, its content, and the checksum of both.
fn seal<const WORDS: usize>(marker: u32, content: impl Iterator<Item = u32>) -> [u32; WORDS] {
    let mut words = [marker; WORDS];
    if let [_, places @ .., _] = words.as_mut_slice() {
        for (place, word) in zip(places, content) {
            *place = word;
        }
    }
    if let [content @ .., sum] = words.as_mut_slice() {
        *sum = checksum(content);
    }
    words
}

/// The words through which a small program on the second processor shows that it runs. The
/// firmware puts them into RAM that keeps its contents over a reset and that no other program
/// uses.
#[derive(Debug)]
#[non_exhaustive]
pub struct Mailbox;

impl Mailbox {
    /// The address of the code of the small program.
    pub const CODE: usize = 0x01c7_f600;

    /// The address of the counter, which each pass of a program raises. It is behind the
    /// code.
    pub const COUNTER: usize = 0x01c7_f700;

    /// The address of the value of TIMER4 at the last pass.
    pub const TIME: usize = Self::COUNTER + 4;

    /// The address of [`MARKER`](Self::MARKER), which is there from the first use of the
    /// mailbox until the RAM loses its contents.
    pub const MARKER_PLACE: usize = Self::COUNTER + 8;

    /// The address of the control register of TIMER4 at the last pass of the small program,
    /// which reads it after the value of [`TIME`](Self::TIME).
    pub const TIMER_CONTROL: usize = Self::COUNTER + 12;

    /// The address of four words about a fault of the processor:
    /// [`FAULT_MARKER`](Self::FAULT_MARKER), the causes at `0x01eef2d4`, the address at which
    /// the processor would go on, and the causes at `0x01eee244`.
    pub const FAULT: usize = Self::COUNTER + 16;

    /// The word that shows that the words about a fault are complete.
    pub const FAULT_MARKER: u32 = u32::from_le_bytes(*b"VBSF");

    /// The address behind the RAM that belongs to the code and the mailbox.
    pub const END: usize = 0x01c7_f800;

    /// The word that shows that a program has used the mailbox.
    pub const MARKER: u32 = u32::from_le_bytes(*b"VBMB");
}

/// What the recovery core found at a start before it held the second processor.
///
/// The core reads the control register and the counter of the [`Mailbox`] twice with 1 ms
/// between, because one value cannot tell a processor that stands still from one that runs.
/// It leaves the record in RAM that keeps its contents over a reset.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SecondCoreStart {
    /// The control register of the second processor, `0x01eee004`, at both times.
    pub controls: [u32; 2],
    /// The counter of the mailbox at both times.
    pub counters: [u32; 2],
    /// The control register and the count of TIMER4 before the core started the timer.
    pub timer: [u32; 2],
}

impl SecondCoreStart {
    /// The number of words that the record occupies.
    pub const WORDS: usize = 8;

    /// The address of the record, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f0e0;

    /// Returns whether the processor was held at both times.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::SecondCoreStart;
    ///
    /// let held = SecondCoreStart {
    ///     controls: [0x0100_0002; 2],
    ///     ..SecondCoreStart::default()
    /// };
    /// assert!(held.is_held());
    /// ```
    #[must_use]
    pub fn is_held(self) -> bool {
        self.controls.iter().all(|control| control & HOLD != 0)
    }

    /// Returns whether the reset before this start has cleared TIMER4, which counted for as
    /// long as the watchdog waits before it.
    #[must_use]
    pub const fn has_cleared_timer(self) -> bool {
        let [_, count] = self.timer;
        count < WATCHDOG_TICKS
    }

    /// Reads the record, and returns `None` for any words that are not one.
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, controls @ .., first, second, control, count, _] = words;
        let record = Self {
            controls,
            counters: [first, second],
            timer: [control, count],
        };
        (record.to_words() == words).then_some(record)
    }

    /// Returns the words of the record, the last of which is the checksum of the others.
    #[must_use]
    pub fn to_words(self) -> [u32; Self::WORDS] {
        let content = [self.controls, self.counters, self.timer];
        seal(START_MARKER, content.into_iter().flatten())
    }
}

/// A step of the test of the second processor, which a test build carries out on request.
#[expect(
    clippy::exhaustive_enums,
    reason = "a test build carries out every step, and a host names each"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Fills the RAM of the [`Mailbox`], lets the watchdog reset the chip, and compares.
    Retention,
    /// Starts the small program, holds the processor, and lets the watchdog reset the chip.
    Hold,
    /// Starts the small program, and lets the watchdog reset the chip while it runs.
    Reset,
    /// Gives the processor work that never ends, and goes on without it.
    EndlessWork,
    /// Lets the processor run an instruction that does not exist.
    Fault,
    /// Times both processors beside each other.
    BothCores,
}

impl Step {
    /// Every step in the order of the test.
    pub const ALL: [Self; 6] = [
        Self::Retention,
        Self::Hold,
        Self::Reset,
        Self::EndlessWork,
        Self::Fault,
        Self::BothCores,
    ];

    /// Returns the number of the step in the plan of the test.
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::Retention => 1,
            Self::Hold => 3,
            Self::Reset => 4,
            Self::EndlessWork => 5,
            Self::Fault => 7,
            Self::BothCores => 8,
        }
    }

    /// Returns the step with this number, if there is one.
    #[must_use]
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.number() == number)
    }
}

/// Which part of a [`Step`] the next start carries out.
#[expect(
    clippy::exhaustive_enums,
    reason = "a start carries out each part, and there are no others"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The step itself.
    Begin,
    /// The look at what the reset has left.
    Check,
}

/// What a test build tells its next start, which removes the mark before it acts on it.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepMark {
    /// The step.
    pub step: Step,
    /// The part of it.
    pub phase: Phase,
}

impl StepMark {
    /// The number of words that the mark occupies.
    pub const WORDS: usize = 3;

    /// The address of the mark, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f110;

    /// Reads the mark, and returns `None` for any words that are not one.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_recovery::{Phase, Step, StepMark};
    ///
    /// let mark = StepMark {
    ///     step: Step::Hold,
    ///     phase: Phase::Check,
    /// };
    /// assert_eq!(StepMark::from_words(mark.to_words()), Some(mark));
    /// assert_eq!(StepMark::from_words([0; StepMark::WORDS]), None);
    /// ```
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, content, _] = words;
        let mark = Self {
            step: Step::from_number(content & 0xff)?,
            phase: if content >> 8 == 0 {
                Phase::Begin
            } else {
                Phase::Check
            },
        };
        (mark.to_words() == words).then_some(mark)
    }

    /// Returns the words of the mark, the last of which is the checksum of the others.
    #[must_use]
    pub fn to_words(self) -> [u32; Self::WORDS] {
        let phase = match self.phase {
            Phase::Begin => 0,
            Phase::Check => 1,
        };
        let content = self.step.number() | phase << 8;
        [MARK_MARKER, content, checksum(&[MARK_MARKER, content])]
    }
}

/// How a [`Step`] ended, or how far it has come.
#[expect(
    clippy::exhaustive_enums,
    reason = "a host has to describe every end, and a new one needs a look at the decision"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    /// The step has begun, and nothing else is known.
    Begun,
    /// The watchdog is to reset the chip next.
    AwaitsReset,
    /// The endless work runs, and the firmware goes on beside it.
    Runs,
    /// Everything was as the plan demands.
    Passed,
    /// The processor may not run code from the place of its program, so it was not started.
    NoWindow,
    /// The flash controller or the supplies are not set as expected, so nothing was started.
    WrongSetting,
    /// The processor did not answer within 20 ms.
    NoAnswer,
    /// A new fault was there after the start.
    FaultAtStart,
    /// The counter stood still before the hold.
    StoppedByItself,
    /// The hold did not read back.
    HoldLost,
    /// The counter moved after the hold.
    MovedAfterHold,
    /// The RAM did not keep the pattern over the reset.
    RamLost,
    /// The reset neither cleared nor stopped TIMER4, so the times of the program show nothing.
    TimerKept,
    /// The reset left the processor running.
    RanOn,
    /// Something held the processor only some time after the reset, or before it.
    HeldLater,
    /// The processor stopped before the reset, so the step shows nothing about it.
    StoppedBefore,
    /// What the start found fits no explanation.
    Unexplained,
    /// The processor wrote below its stack.
    StackDamaged,
    /// The processor did not finish its work in time.
    Late,
    /// The processor stored no fault.
    NoFault,
    /// The host did not ask for download mode in time, so the firmware held the processor.
    NoMessage,
    /// Both processors together did not compute the same as one alone.
    WrongResult,
}

impl StepOutcome {
    /// Every outcome. The number of one in the record is its place here.
    pub const ALL: [Self; 22] = [
        Self::Begun,
        Self::AwaitsReset,
        Self::Runs,
        Self::Passed,
        Self::NoWindow,
        Self::WrongSetting,
        Self::NoAnswer,
        Self::FaultAtStart,
        Self::StoppedByItself,
        Self::HoldLost,
        Self::MovedAfterHold,
        Self::RamLost,
        Self::TimerKept,
        Self::RanOn,
        Self::HeldLater,
        Self::StoppedBefore,
        Self::Unexplained,
        Self::StackDamaged,
        Self::Late,
        Self::NoFault,
        Self::NoMessage,
        Self::WrongResult,
    ];

    const fn number(self) -> u32 {
        self as u32
    }

    /// Returns the outcome with this number, if there is one.
    fn from_number(number: u32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.number() == number)
    }
}

/// The result of the last [`Step`], which a test build keeps in RAM over a reset.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepReport {
    /// The step.
    pub step: Step,
    /// How it ended.
    pub outcome: StepOutcome,
    /// What was found. The meaning depends on the step.
    pub values: [u32; Self::VALUES],
}

impl StepReport {
    /// The number of values.
    pub const VALUES: usize = 8;

    /// The number of words that the record occupies.
    pub const WORDS: usize = Self::VALUES + 3;

    /// The address of the record, above the memory that the linker assigns.
    pub const ADDRESS: usize = 0x01c7_f120;

    /// Returns the report of a step that has just begun.
    #[must_use]
    pub const fn begun(step: Step) -> Self {
        Self {
            step,
            outcome: StepOutcome::Begun,
            values: [0; Self::VALUES],
        }
    }

    /// Reads the record, and returns `None` for any words that are not one.
    #[must_use]
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [_, content, values @ .., _] = words;
        let report = Self {
            step: Step::from_number(content & 0xff)?,
            outcome: StepOutcome::from_number(content >> 8)?,
            values,
        };
        (report.to_words() == words).then_some(report)
    }

    /// Returns the words of the record, the last of which is the checksum of the others.
    #[must_use]
    pub fn to_words(self) -> [u32; Self::WORDS] {
        let content = self.step.number() | self.outcome.number() << 8;
        seal(REPORT_MARKER, [content].into_iter().chain(self.values))
    }
}

/// The least time that the watchdog waits after the last feed, in ticks of TIMER4. The
/// firmware stops feeding it at once after a start, so an older count shows a timer that no
/// reset has cleared.
const WATCHDOG_TICKS: u32 = 7 * TICKS_PER_S;

/// The most ticks between the last pass of the small program and the reset that stopped it. A
/// pass took 1.8 ticks on the chip before it also stored the control register. This is 1 us,
/// which leaves room for slower passes and is short against the time that the watchdog waits.
const LAST_PASS_TICKS: u32 = TICKS_PER_S / 1_000_000;

/// What the small program stored in its last pass.
#[expect(
    clippy::exhaustive_structs,
    reason = "a new field is a new layout, which both sides must notice"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastPass {
    /// The count of TIMER4.
    pub count: u32,
    /// The control register of TIMER4, read after the count. It is 0 once a reset has stopped
    /// the timer.
    pub control: u32,
}

/// Returns how [`Step::Hold`] ended, when the counter of the mailbox had the value `held`
/// after the hold and before the reset.
#[must_use]
pub fn judge_hold(found: SecondCoreStart, held: u32) -> StepOutcome {
    let stood_still = found.counters == [held; 2];
    match (found.is_held(), stood_still) {
        (true, true) => StepOutcome::Passed,
        (false, false) => StepOutcome::RanOn,
        _ => StepOutcome::Unexplained,
    }
}

/// Returns how [`Step::Reset`] ended, when the watchdog got its last feed at the count `fed`
/// of TIMER4 and the program stored `last` in its last pass.
///
/// A reset can stop TIMER4 and keep its count, which then shows the time of the reset. A
/// program that went on after it finds a control register of 0. The count alone does not show
/// this, because the last pass before the reset can store the same one.
///
/// # Examples
///
/// ```
/// use vave_recovery::{LastPass, SecondCoreStart, StepOutcome, judge_reset};
///
/// let (fed, second) = (1_000_000, 24_000_000);
/// let found = SecondCoreStart {
///     controls: [0x0100_0002; 2],
///     counters: [5000; 2],
///     timer: [0, fed + 8 * second],
/// };
/// let judge = |count| judge_reset(found, fed, LastPass { count, control: 9 });
/// assert_eq!(judge(fed + 8 * second - 1), StepOutcome::Passed);
/// assert_eq!(judge(fed + 2 * second), StepOutcome::StoppedBefore);
/// ```
#[must_use]
pub fn judge_reset(found: SecondCoreStart, fed: u32, last: LastPass) -> StepOutcome {
    let [first, second] = found.counters;
    let [first_control, second_control] = found.controls.map(|control| control & HOLD != 0);
    match (first_control, second_control, first == second) {
        (false, false, false) => StepOutcome::RanOn,
        (true, true, true) if last.control == 0 => StepOutcome::HeldLater,
        (true, true, true) if found.has_cleared_timer() => judge_new_count(fed, last.count),
        (true, true, true) => judge_kept_count(found.timer, fed, last.count),
        _ => StepOutcome::Unexplained,
    }
}

/// Judges the count of the last pass when the reset has cleared the timer, so that a program
/// that went on would have stored a small one.
const fn judge_new_count(fed: u32, ran: u32) -> StepOutcome {
    match ran.checked_sub(fed) {
        None => StepOutcome::HeldLater,
        Some(WATCHDOG_TICKS..) => StepOutcome::Passed,
        Some(_) => StepOutcome::StoppedBefore,
    }
}

/// Judges the count of the last pass when the start has found an old count in the timer.
const fn judge_kept_count([control, kept]: [u32; 2], fed: u32, ran: u32) -> StepOutcome {
    if control != 0 {
        return StepOutcome::TimerKept;
    }
    match (kept.checked_sub(fed), kept.checked_sub(ran)) {
        (Some(WATCHDOG_TICKS..), Some(..=LAST_PASS_TICKS)) => StepOutcome::Passed,
        (Some(WATCHDOG_TICKS..), Some(_)) => StepOutcome::StoppedBefore,
        _ => StepOutcome::Unexplained,
    }
}
