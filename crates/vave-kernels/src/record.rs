//! The messages in which a benchmark on the FM-1 reports its results to a
//! computer.
//!
//! A [`Record`] travels as one `SysEx` message of [`MESSAGE_LENGTH`] bytes, the
//! MIDI message with free content. The bytes between its first and its last one
//! have 7 bits, so every number is split into groups of 7 bits, the highest group
//! first. The CRC-16 that is also called
//! IBM-3740 covers the fields and shows a damaged message.
//!
//! ```
//! use vave_kernels::record::{Record, Start};
//!
//! let record = Record::Start(Start::new(12, 0x0123_abcd, 3200));
//! assert_eq!(Record::from_message(&record.to_message())?, record);
//! # Ok::<(), vave_kernels::record::RecordError>(())
//! ```

use core::fmt;

mod mode;

pub use mode::{Cache, Core, Input, Mode, OtherCore, Placement};

/// The number of bytes in the message of a record.
pub const MESSAGE_LENGTH: usize = 42;

const START: [u8; 5] = [0xf0, 0x7d, 0x56, 0x42, 0x25];
const END: u8 = 0xf7;
const VERSION: u32 = 1;
const WIDTHS: [usize; 10] = [1, 2, 2, 2, 3, 3, 5, 5, 5, 5];
const NO_CASE: u16 = 0x3fff;
const COUNT_LIMIT: u32 = 0x1f_ffff;

/// The reason why a number does not fit into a record.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldError;

impl fmt::Display for FieldError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("number does not fit into a record")
    }
}

impl core::error::Error for FieldError {}

/// The reason why a message was rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordError {
    /// The message is not a record, or a part of it is missing.
    Format,
    /// The CRC does not match the fields.
    Check,
    /// The fields have the layout of another version.
    Version(u32),
    /// A field holds a number that has no meaning.
    Field,
}

impl fmt::Display for RecordError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format => formatter.write_str("not a complete record"),
            Self::Check => formatter.write_str("wrong CRC"),
            Self::Version(version) => write!(formatter, "unknown version {version}"),
            Self::Field => formatter.write_str("field out of range"),
        }
    }
}

impl core::error::Error for RecordError {}

impl From<FieldError> for RecordError {
    fn from(_: FieldError) -> Self {
        Self::Field
    }
}

/// The place of a record in a run, from 1 to 16,383. The [`Start`] of the run
/// has the place 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sequence(u16);

impl Sequence {
    /// Checks the place `number`.
    ///
    /// # Errors
    ///
    /// Returns [`FieldError`] when `number` is 0 or above 16,383.
    pub const fn new(number: u16) -> Result<Self, FieldError> {
        if number == 0 || number > 0x3fff {
            return Err(FieldError);
        }
        Ok(Self(number))
    }

    /// Returns the place.
    #[must_use]
    pub const fn number(self) -> u16 {
        self.0
    }
}

/// The number of a case, which is what a run measures with one setting, from 0
/// to 16,382.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CaseNumber(u16);

impl CaseNumber {
    /// Checks the number of a case.
    ///
    /// # Errors
    ///
    /// Returns [`FieldError`] when `number` is above 16,382.
    pub const fn new(number: u16) -> Result<Self, FieldError> {
        if number >= NO_CASE {
            return Err(FieldError);
        }
        Ok(Self(number))
    }

    /// Returns the number.
    #[must_use]
    pub const fn number(self) -> u16 {
        self.0
    }
}

/// The first record of a run, which says what runs on which image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    cases: u32,
    commit: u32,
    clock: u32,
}

impl Start {
    /// Creates the record from the number of cases, the first 32 bits of the
    /// commit of the image, and the measured clock in units of 0.1 MHz.
    #[must_use]
    pub const fn new(cases: u32, commit: u32, clock: u32) -> Self {
        Self {
            cases,
            commit,
            clock,
        }
    }

    /// Returns the number of cases in the run.
    #[must_use]
    pub const fn cases(self) -> u32 {
        self.cases
    }

    /// Returns the first 32 bits of the commit of the image.
    #[must_use]
    pub const fn commit(self) -> u32 {
        self.commit
    }

    /// Returns the measured clock in units of 0.1 MHz.
    #[must_use]
    pub const fn clock(self) -> u32 {
        self.clock
    }
}

/// How much work a case has done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    done: u32,
    errors: u32,
}

impl Counts {
    /// Creates the counts of the finished blocks and of the errors among them. A
    /// count above 2,097,151 becomes that number.
    #[must_use]
    pub const fn new(done: u32, errors: u32) -> Self {
        Self {
            done: limited(done),
            errors: limited(errors),
        }
    }

    /// Returns the number of finished blocks.
    #[must_use]
    pub const fn done(self) -> u32 {
        self.done
    }

    /// Returns the number of errors.
    #[must_use]
    pub const fn errors(self) -> u32 {
        self.errors
    }
}

const fn limited(count: u32) -> u32 {
    if count > COUNT_LIMIT {
        COUNT_LIMIT
    } else {
        count
    }
}

/// The times that the blocks of a case took, in ticks of a timer at 24 MHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times {
    smallest: u32,
    median: u32,
    largest: u32,
}

impl Times {
    /// Checks the three times.
    ///
    /// # Errors
    ///
    /// Returns [`FieldError`] when they are not in ascending order.
    pub const fn new(smallest: u32, median: u32, largest: u32) -> Result<Self, FieldError> {
        if smallest > median || median > largest {
            return Err(FieldError);
        }
        Ok(Self {
            smallest,
            median,
            largest,
        })
    }

    /// Creates the times, which the caller has put in ascending order.
    pub(crate) const fn in_order(smallest: u32, median: u32, largest: u32) -> Self {
        Self {
            smallest,
            median,
            largest,
        }
    }

    /// Returns the time of the fastest block.
    #[must_use]
    pub const fn smallest(self) -> u32 {
        self.smallest
    }

    /// Returns the time that half of the blocks did not exceed.
    #[must_use]
    pub const fn median(self) -> u32 {
        self.median
    }

    /// Returns the time of the slowest block.
    #[must_use]
    pub const fn largest(self) -> u32 {
        self.largest
    }
}

/// The result of one case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    sequence: Sequence,
    case: CaseNumber,
    mode: Mode,
    counts: Counts,
    times: Times,
    digest: u32,
}

impl Measurement {
    /// Creates the result from its parts. `digest` is the value of the
    /// [`Digest`](crate::Digest) of the output.
    #[must_use]
    pub const fn new(
        sequence: Sequence,
        case: CaseNumber,
        mode: Mode,
        counts: Counts,
        times: Times,
        digest: u32,
    ) -> Self {
        Self {
            sequence,
            case,
            mode,
            counts,
            times,
            digest,
        }
    }

    /// Returns the place of the record in the run.
    #[must_use]
    pub const fn sequence(self) -> Sequence {
        self.sequence
    }

    /// Returns the case.
    #[must_use]
    pub const fn case(self) -> CaseNumber {
        self.case
    }

    /// Returns the conditions of the measurement.
    #[must_use]
    pub const fn mode(self) -> Mode {
        self.mode
    }

    /// Returns the numbers of blocks and errors.
    #[must_use]
    pub const fn counts(self) -> Counts {
        self.counts
    }

    /// Returns the times of the blocks.
    #[must_use]
    pub const fn times(self) -> Times {
        self.times
    }

    /// Returns the digest of the output.
    #[must_use]
    pub const fn digest(self) -> u32 {
        self.digest
    }
}

/// One answer of the benchmark.
#[expect(
    clippy::exhaustive_enums,
    reason = "a version of the format has exactly these records, and a reader handles each"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    /// The first record of a run.
    Start(Start),
    /// The result of a case.
    Measurement(Measurement),
    /// No record is ready.
    NotReady,
}

impl Record {
    /// Returns the message that carries the record.
    #[must_use]
    pub fn to_message(self) -> [u8; MESSAGE_LENGTH] {
        let fields: [u32; WIDTHS.len()] = match self {
            Self::Start(start) => {
                let Start {
                    cases,
                    commit,
                    clock,
                } = start;
                [VERSION, 0, 0, 0, 0, 0, cases, commit, clock, 0]
            }
            Self::Measurement(result) => [
                VERSION,
                result.sequence.0.into(),
                result.case.0.into(),
                result.mode.bits().into(),
                result.counts.done,
                result.counts.errors,
                result.times.smallest,
                result.times.median,
                result.times.largest,
                result.digest,
            ],
            Self::NotReady => [VERSION, 0, NO_CASE.into(), 0, 0, 0, 0, 0, 0, 0],
        };
        let mut message = [0; MESSAGE_LENGTH];
        let [head @ .., end] = &mut message;
        *end = END;
        let (start, body) = head.split_at_mut(START.len());
        start.copy_from_slice(&START);
        let (covered, check) = body.split_at_mut(WIDTHS.iter().sum());
        let mut rest = &mut *covered;
        for (field, width) in fields.into_iter().zip(WIDTHS) {
            let (place, after) = rest.split_at_mut(width);
            write(field, place);
            rest = after;
        }
        write(crc(covered).into(), check);
        message
    }

    /// Reads a record from a complete message.
    ///
    /// In a [`Start`] and in [`NotReady`](Self::NotReady), the fields without a
    /// meaning are ignored.
    ///
    /// # Errors
    ///
    /// Returns a [`RecordError`] when the message has another length, another
    /// start or end, a byte with 8 bits, a wrong CRC, another version, or a field
    /// that no benchmark sends.
    pub fn from_message(message: &[u8]) -> Result<Self, RecordError> {
        if message.len() != MESSAGE_LENGTH {
            return Err(RecordError::Format);
        }
        let body = message
            .strip_prefix(&START)
            .and_then(|rest| rest.strip_suffix(&[END]))
            .filter(|body| body.iter().all(|byte| *byte < 0x80))
            .ok_or(RecordError::Format)?;
        let (mut rest, check) = body.split_at(WIDTHS.iter().sum());
        if read(check)? != u32::from(crc(rest)) {
            return Err(RecordError::Check);
        }
        let version = rest
            .first_chunk::<1>()
            .map_or(0, |[version]| u32::from(*version));
        if version != VERSION {
            return Err(RecordError::Version(version));
        }
        let mut fields = [0; WIDTHS.len()];
        for (field, width) in fields.iter_mut().zip(WIDTHS) {
            let (place, after) = rest.split_at(width);
            *field = read(place)?;
            rest = after;
        }
        let [
            _,
            sequence,
            case,
            mode,
            done,
            errors,
            first,
            second,
            third,
            digest,
        ] = fields;
        let [sequence, case, mode] = [sequence, case, mode].map(low_half);
        if case == NO_CASE {
            return Ok(Self::NotReady);
        }
        if sequence == 0 {
            return Ok(Self::Start(Start::new(first, second, third)));
        }
        Ok(Self::Measurement(Measurement::new(
            Sequence::new(sequence)?,
            CaseNumber::new(case)?,
            Mode::from_bits(mode)?,
            Counts::new(done, errors),
            Times::new(first, second, third)?,
            digest,
        )))
    }
}

fn low_half(number: u32) -> u16 {
    let [low, high, ..] = number.to_le_bytes();
    u16::from_le_bytes([low, high])
}

fn write(mut number: u32, groups: &mut [u8]) {
    for group in groups.iter_mut().rev() {
        let [low, ..] = number.to_le_bytes();
        *group = low & 0x7f;
        number >>= 7;
    }
}

fn read(groups: &[u8]) -> Result<u32, FieldError> {
    groups.iter().try_fold(0, |number: u32, group| {
        if number > u32::MAX >> 7 {
            return Err(FieldError);
        }
        Ok(number << 7 | u32::from(*group))
    })
}

fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xffff, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte) << 8, |crc: u16, _| {
            crc << 1 ^ if crc & 0x8000 == 0 { 0 } else { 0x1021 }
        })
    })
}
