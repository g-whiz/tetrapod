use vave_mod::TICK_FRAMES;

use crate::{CLIP_STEPS, CLIPS, MIDI_CHANNELS, SCENES, TICKS, TRACKS, USER_TUNINGS, counts};

/// A number that lies outside the range of its type.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeError;

impl core::fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("number out of range")
    }
}

impl core::error::Error for RangeError {}

/// Divides and rounds up, or returns 0 for a divisor of 0.
///
/// No caller divides by 0, but the compiler cannot see that and would keep a
/// panic in the program.
pub(crate) const fn divided_up(dividend: u32, divisor: u32) -> u32 {
    if divisor == 0 {
        return 0;
    }
    dividend.div_ceil(divisor)
}

/// A number below 4. The compiler knows its range, because the type has no other values, and
/// leaves out the check of an access to an array of 4 items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Below4 {
    N0,
    N1,
    N2,
    N3,
}

impl Below4 {
    const ALL: [Self; 4] = [Self::N0, Self::N1, Self::N2, Self::N3];

    const fn new(number: u8) -> Option<Self> {
        match number {
            0 => Some(Self::N0),
            1 => Some(Self::N1),
            2 => Some(Self::N2),
            3 => Some(Self::N3),
            _ => None,
        }
    }
}

/// Defines the index of an item, of which there are 4.
macro_rules! index_below_4 {
    ($(#[$doc:meta])* $name:ident below $count:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Below4);

        const _: () = assert!(Below4::ALL.len() == $count);

        impl $name {
            /// Creates an index, counted from 0.
            ///
            /// # Errors
            ///
            /// Returns [`RangeError`] when there is no such item.
            pub fn new(index: u8) -> Result<Self, RangeError> {
                Below4::new(index).map(Self).ok_or(RangeError)
            }

            /// Returns every index, in ascending order.
            pub fn all() -> impl Iterator<Item = Self> {
                Below4::ALL.into_iter().map(Self)
            }

            /// Returns the number of the item, counted from 0.
            #[must_use]
            pub const fn number(self) -> u8 {
                self.0 as u8
            }
        }
    };
}

macro_rules! index {
    ($(#[$doc:meta])* $name:ident below $count:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u8);

        impl $name {
            /// Creates an index, counted from 0.
            ///
            /// # Errors
            ///
            /// Returns [`RangeError`] when there is no such item.
            pub fn new(index: u8) -> Result<Self, RangeError> {
                if usize::from(index) < $count {
                    Ok(Self(index))
                } else {
                    Err(RangeError)
                }
            }

            /// Returns every index, in ascending order.
            pub fn all() -> impl Iterator<Item = Self> {
                #[expect(clippy::cast_possible_truncation, reason = "the number is checked below")]
                const COUNT: u8 = $count as u8;
                const { assert!(COUNT as usize == $count, "every item has a number") }
                (0..COUNT).map(Self)
            }

            /// Returns the number of the item, counted from 0.
            #[must_use]
            pub const fn number(self) -> u8 {
                self.0
            }
        }
    };
}

index_below_4! {
    /// A track.
    TrackIndex below TRACKS
}

index_below_4! {
    /// The place of a clip in its track.
    ClipIndex below CLIPS
}

index_below_4! {
    /// A scene.
    SceneIndex below SCENES
}

index_below_4! {
    /// The place of a tuning that the user edited.
    UserTuningIndex below USER_TUNINGS
}

index! {
    /// The place of a step in a clip.
    ClipStep below CLIP_STEPS
}

index! {
    /// A MIDI channel, of which the first one has the number 0.
    MidiChannel below MIDI_CHANNELS
}

index! {
    /// A control tick of a block.
    TickIndex below TICKS
}

index! {
    /// A frame of a block.
    Frame below counts::BLOCK_FRAMES as usize
}

macro_rules! position {
    ($($name:ident),+) => {
        $(impl $name {
            pub(crate) fn position(self) -> usize {
                usize::from(self.number())
            }
        })+
    };
}

position!(
    TrackIndex,
    ClipIndex,
    SceneIndex,
    UserTuningIndex,
    ClipStep,
    TickIndex
);

const _: () = assert!(ClipStep::BITS as usize + 1 == CLIP_STEPS);

impl TrackIndex {
    pub(crate) const FIRST: Self = Self(Below4::N0);
}

impl ClipIndex {
    pub(crate) const FIRST: Self = Self(Below4::N0);
}

impl ClipStep {
    /// The bits of a byte that can hold every step.
    pub(crate) const BITS: u8 = 0x3f;

    pub(crate) const FIRST: Self = Self(0);

    /// Returns the step in the lower bits of a byte.
    pub(crate) const fn from_bits(byte: u8) -> Self {
        Self(byte & Self::BITS)
    }
}

const _: () = assert!(counts::BLOCK_FRAMES <= 256, "a frame is a u8");

const LAST_FRAME: u8 = (counts::BLOCK_FRAMES - 1).to_le_bytes()[0];

/// The number of frames in a control tick.
const TICK: u8 = TICK_FRAMES.to_le_bytes()[0];

impl TickIndex {
    pub(crate) const FIRST: Self = Self(0);

    /// Returns the number of the first frame after the tick.
    pub(crate) const fn end(self) -> u8 {
        (self.0 + 1) * TICK
    }
}

impl Frame {
    /// The first frame of a block.
    pub const FIRST: Self = Self(0);
    pub(crate) const LAST: Self = Self(LAST_FRAME);

    /// Returns the frame with this number, or the nearest one of the block.
    pub(crate) fn nearest(number: i32) -> Self {
        Self(u8::try_from(number.clamp(0, LAST_FRAME.into())).unwrap_or(LAST_FRAME))
    }

    /// Returns the control tick that contains the frame.
    pub(crate) const fn tick(self) -> TickIndex {
        TickIndex(self.0 / TICK)
    }
}

/// The number of steps of a clip, from 1 to [`CLIP_STEPS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StepCount(u8);

impl StepCount {
    pub(crate) const BAR_OF_SIXTEENTHS: Self = Self(16);
    pub(crate) const MAX: Self = Self(ClipStep::BITS + 1);

    /// Creates a number of steps.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `count` is 0 or above [`CLIP_STEPS`].
    pub fn new(count: u8) -> Result<Self, RangeError> {
        if (1..=CLIP_STEPS).contains(&usize::from(count)) {
            Ok(Self(count))
        } else {
            Err(RangeError)
        }
    }

    /// Returns the number of steps.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}
