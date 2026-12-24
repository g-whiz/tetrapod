//! What the parts of a track cost.
//!
//! All figures are estimates of `just device-cost` for a block of 128 frames, with the sound
//! engine at the optimization level 3. No unit has measured them. They are rounded up to
//! thousands of cycles, except those of a ring-down. This table is the only place that
//! holds them, and no other code relies on their values.

/// A number of cycles of a core in one block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cycles(u32);

impl Cycles {
    /// No cycles.
    pub const ZERO: Self = Self(0);

    /// Creates a number of cycles.
    #[must_use]
    pub const fn new(cycles: u32) -> Self {
        Self(cycles)
    }

    /// Returns the number.
    #[must_use]
    pub const fn number(self) -> u32 {
        self.0
    }

    /// Adds two numbers. The sum stops at the largest number.
    #[must_use]
    pub const fn plus(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// Subtracts a number. The difference stops at 0.
    #[must_use]
    pub const fn minus(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    const fn thousands(thousands: u32) -> Self {
        Self(thousands * 1000)
    }
}

/// What a voice costs, with its level and its pan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceCost {
    start: Cycles,
    running: Cycles,
}

impl VoiceCost {
    const fn thousands(start: u32, running: u32) -> Self {
        Self {
            start: Cycles::thousands(start),
            running: Cycles::thousands(running),
        }
    }

    /// Returns the cost in the block in which the note starts, with the start of its
    /// modulators. It is at least the running cost.
    #[must_use]
    pub const fn start(self) -> Cycles {
        self.start
    }

    /// Returns the cost in each later block.
    #[must_use]
    pub const fn running(self) -> Cycles {
        self.running
    }
}

/// What a voice plays.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceKind {
    /// A synthesizer voice whose parameters all move.
    Synthesizer,
    /// A synthesizer voice in whose patch only the cutoff and the width of the pulse move.
    PlainSynthesizer,
    /// A chop that starts while no other one sounds.
    Chop,
    /// A chop that replaces another one, whose tail its start includes.
    ReplacingChop,
    /// A drum hit with a recording and a tone.
    Recording,
    /// A drum hit with the model of a bass drum.
    Kick,
    /// A drum hit with the model of a snare.
    Snare,
    /// A drum hit with the model of a hi-hat or a cymbal.
    Metal,
    /// A drum hit with the model of a clap.
    Clap,
}

impl VoiceKind {
    /// Every kind.
    pub const ALL: [Self; 9] = [
        Self::Synthesizer,
        Self::PlainSynthesizer,
        Self::Chop,
        Self::ReplacingChop,
        Self::Recording,
        Self::Kick,
        Self::Snare,
        Self::Metal,
        Self::Clap,
    ];

    /// Returns what a voice of this kind costs.
    ///
    /// | Kinds | Origin |
    /// | --- | --- |
    /// | Synthesizers | A quarter of the kernels `synthesizer` and `synthesizer-plain`, with a quarter of what 4 new notes add to the modulation |
    /// | Chops | The kernel `sampler`, whose chops play at the largest speed and start inside a block of the format |
    /// | Recording | The kernel `load-busy`, whose hits are made by hand |
    /// | Models | The kernels `hit-*` with settings that move, and 5 thousand cycles for level and pan |
    ///
    /// No estimate tells the later blocks of a drum hit from the first one, so both cost
    /// the same.
    #[must_use]
    pub const fn cost(self) -> VoiceCost {
        match self {
            Self::Synthesizer => VoiceCost::thousands(32, 28),
            Self::PlainSynthesizer => VoiceCost::thousands(28, 23),
            Self::Chop => VoiceCost::thousands(48, 36),
            Self::ReplacingChop => VoiceCost::thousands(62, 36),
            Self::Recording => VoiceCost::thousands(29, 29),
            Self::Kick => VoiceCost::thousands(26, 26),
            Self::Snare => VoiceCost::thousands(39, 39),
            Self::Metal => VoiceCost::thousands(37, 37),
            Self::Clap => VoiceCost::thousands(24, 24),
        }
    }
}

/// The first block of a ring-down that takes the end of one voice, from a trial with the
/// kernel of the ring-down in `load-busy`.
pub const RING_DOWN_FIRST: Cycles = Cycles::new(5700);

/// Each further voice whose end a ring-down takes in the same block, from the same trial.
pub const RING_DOWN_FURTHER: Cycles = Cycles::new(700);

/// Each later block of a ring-down, calculated from its loop.
pub const RING_DOWN_LATER: Cycles = Cycles::thousands(3);

/// The three inserts and the channel of a track, from the kernels `load-track-synthesizer`
/// and `mixer`.
pub const INSERTS_AND_CHANNEL: Cycles = Cycles::thousands(62);

/// The sum of the tracks, both sends, and the master, from the kernels `mixer` and `load`.
pub const MIXER: Cycles = Cycles::thousands(225);

/// The modulation of a synthesizer track with all connections in use and 4 voices, without
/// the start of a note, from the kernel `synthesizer`.
pub const SYNTHESIZER_MODULATION: Cycles = Cycles::thousands(43);

/// The same with the patch of the kernel `synthesizer-plain`.
pub const PLAIN_SYNTHESIZER_MODULATION: Cycles = Cycles::thousands(21);

/// The modulation of a break track in the block in which a chop starts, from the kernel
/// `sampler`. The first block of a new patch takes about 19 thousand cycles more.
pub const SAMPLER_MODULATION: Cycles = Cycles::thousands(31);

/// The modulation of a drum track with the start of 4 hits, from the kernel
/// `load-track-drums`.
pub const KIT_MODULATION: Cycles = Cycles::thousands(56);
