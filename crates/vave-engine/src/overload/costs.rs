//! What the parts of a track cost.
//!
//! All figures are estimates of `just device-cost` for a block of 128 frames, with the sound
//! engine at the optimization level 3. No unit has measured them. They are rounded up to
//! thousands of cycles, except those of a ring-down, of a channel, and of the plan itself,
//! which are rounded up to hundreds. This table is the only place that holds them, and no
//! other code relies on their values.

use super::Cycles;

/// What a voice costs, with its level and its pan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceCost {
    start: Cycles,
    running: Cycles,
}

impl VoiceCost {
    /// Creates the cost of a voice in the block in which its note starts, and in each later
    /// one. A start that costs less than a later block counts as much as that one.
    #[must_use]
    pub const fn new(start: Cycles, running: Cycles) -> Self {
        Self {
            start: running.plus(start.minus(running)),
            running,
        }
    }

    /// Returns the cost of a note that plays this number of voices like this one.
    #[must_use]
    pub const fn times(self, voices: u8) -> Self {
        Self {
            start: self.start.times(voices),
            running: self.running.times(voices),
        }
    }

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

    /// Returns what the start of the note adds to the running cost.
    pub(super) const fn of_start(self) -> Cycles {
        self.start.minus(self.running)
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
    /// A synthesizer voice without a sine and without a steep filter, in whose patch only the
    /// cutoff and the widths move.
    PlainSynthesizer,
    /// A chop that starts while no other one sounds.
    Chop,
    /// A chop that replaces another one, whose tail its start includes.
    ReplacingChop,
    /// A chop near its original speed that replaces another one, in whose patch only the level
    /// and the pan move.
    PlainChop,
    /// A chop with a time-stretch, whose start includes the tail of the chop that it replaces.
    StretchedChop,
    /// A drum hit with a tone alone.
    Tone,
    /// A drum hit with a recording of 3 bits and a tone.
    Recording,
    /// A drum hit with a recording of 4 bits and a tone.
    LargeRecording,
    /// A drum hit with noise and a tone.
    Noise,
    /// A drum hit with the model of a bass drum, or of a tom of the 808.
    Kick,
    /// A drum hit with the model of a snare, a rim shot, or claves, or of a tom of the 909.
    Snare,
    /// A drum hit with the model of a hi-hat.
    Hat,
    /// A drum hit with the model of a cymbal.
    Cymbal,
    /// A drum hit with the model of a cowbell.
    Cowbell,
    /// A drum hit with the model of a clap.
    Clap,
    /// A snare in whose patch only the brightness and the decay move.
    PlainSnare,
    /// A cymbal in such a patch.
    PlainCymbal,
}

impl VoiceKind {
    /// Every kind.
    pub const ALL: [Self; 18] = [
        Self::Synthesizer,
        Self::PlainSynthesizer,
        Self::Chop,
        Self::ReplacingChop,
        Self::PlainChop,
        Self::Tone,
        Self::Recording,
        Self::LargeRecording,
        Self::Noise,
        Self::Kick,
        Self::Snare,
        Self::Hat,
        Self::Cymbal,
        Self::Cowbell,
        Self::Clap,
        Self::PlainSnare,
        Self::PlainCymbal,
        Self::StretchedChop,
    ];

    /// Returns what a voice of this kind costs.
    ///
    /// | Kinds | Origin |
    /// | --- | --- |
    /// | Synthesizers | A quarter of the kernels `synthesizer` and `synthesizer-plain`, with a quarter of what 4 new notes add to the modulation |
    /// | Chops | The kernel `sampler`, whose chops play at the largest speed and start inside a block of the format, the same with whole tails in the kernel `sampler-tail`, and the kernel `sampler-plain` |
    /// | Stretched chops | The kernels `sampler-stretch` and `sampler-stretch-alone`, with the start of a cycle, of which a block has at most one |
    /// | Hits with a recording | A quarter of the kernels `kit-recordings` and `kit-recordings-4-bit`, less [`KIT`] |
    /// | Other hits without a metal model | A quarter of a trial of 4 equal hits, each with 8 settings that move |
    /// | Snares after their first block | The kernel `hit-snare-moving` with what a snare takes in a kit beside its model |
    /// | Snares and cymbals of a usual patch | The same, less a quarter of what the kernel `kit-plain` takes less than `kit-models` |
    /// | Bass drums | The kernel `hit-kick-moving` with what a snare takes in a kit beside its model |
    /// | Cymbals | The kernel `kit-models`, less [`KIT`] and 3 snares |
    /// | Hats and cowbells | The kernels `hit-hat-moving` and `hit-cowbell-moving` with the oscillators and with what a snare takes in a kit beside its model |
    ///
    /// The hits do not include [`KIT`]. A single hit costs up to 5 thousand cycles less than
    /// the table says, because the kit then has no silence to write. A second hit with a metal
    /// model costs less too, because the oscillators run once. They run twice if a cymbal
    /// sounds beside a hi-hat or a cowbell, which the table covers.
    #[must_use]
    pub const fn cost(self) -> VoiceCost {
        match self {
            Self::Synthesizer => VoiceCost::thousands(30, 26),
            Self::PlainSynthesizer => VoiceCost::thousands(25, 20),
            Self::Chop => VoiceCost::thousands(50, 40),
            Self::ReplacingChop => VoiceCost::thousands(82, 40),
            Self::PlainChop => VoiceCost::thousands(62, 31),
            Self::StretchedChop => VoiceCost::thousands(79, 50),
            Self::Tone => VoiceCost::thousands(31, 30),
            Self::Recording => VoiceCost::thousands(45, 44),
            Self::LargeRecording => VoiceCost::thousands(44, 43),
            Self::Noise => VoiceCost::thousands(39, 39),
            Self::Kick => VoiceCost::thousands(30, 28),
            Self::Snare => VoiceCost::thousands(33, 32),
            Self::Hat => VoiceCost::thousands(36, 33),
            Self::Cymbal => VoiceCost::thousands(55, 52),
            Self::Cowbell => VoiceCost::thousands(47, 46),
            Self::Clap => VoiceCost::thousands(27, 26),
            Self::PlainSnare => VoiceCost::thousands(31, 29),
            Self::PlainCymbal => VoiceCost::thousands(53, 49),
        }
    }
}

/// The first block of a ring-down that takes the end of one voice of a synthesizer or a
/// sampler, from the kernel `synthesizer-endings`. It includes the choice of the voice.
pub const RING_DOWN_FIRST: Cycles = Cycles::new(8600);

/// Each further voice whose end such a ring-down takes in the same block, from a trial.
pub const RING_DOWN_FURTHER: Cycles = Cycles::new(2200);

/// The tail of a replaced chop in a block in which no chop starts, from the kernel
/// `sampler-tail`. A [`ReplacingChop`](VoiceKind::ReplacingChop) includes it in its first
/// block.
pub const TAIL: Cycles = Cycles::thousands(32);

/// The first block of the ring-down of a kit that takes the end of one hit. It covers a hit
/// with a low part. The end of 4 others in one block takes 7 thousand cycles by the kernels
/// `kit-*`, and that of 4 bass drums 11 thousand by a trial.
pub const KIT_RING_DOWN_FIRST: Cycles = Cycles::thousands(6);

/// Each further hit whose end the ring-down of a kit takes in the same block.
pub const KIT_RING_DOWN_FURTHER: Cycles = Cycles::new(1500);

/// Each later block of any ring-down, from the kernel `synthesizer-endings` and a trial with
/// 4 bass drums.
pub const RING_DOWN_LATER: Cycles = Cycles::thousands(3);

/// A kit in which no hit sounds.
pub const KIT: Cycles = Cycles::thousands(6);

/// What a slot holds.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertKind {
    /// A filter with 6 or 12 dB per octave.
    Filter,
    /// A filter with 24 dB per octave.
    SteepFilter,
    /// A distortion with the soft curve and none of its options.
    Distortion,
    /// A distortion with any other type or with an option that is not at its default.
    DistortionWithOptions,
    /// An equalizer whose bands rest.
    EqAtRest,
    /// An equalizer of which any band moves.
    Eq,
    /// An equalizer whose bands rest, of which one has the steepest slope of its type.
    SteepEqAtRest,
    /// Such an equalizer of which any band moves.
    SteepEq,
    /// A compressor.
    Compressor,
    /// A gate.
    Gate,
    /// A ring modulator.
    RingModulator,
}

impl InsertKind {
    /// Returns what an insert of this kind costs in a slot, without its modulation.
    ///
    /// The figures come from the kernels `insert-*`, without [`INSERT_MIX`]. All parameters move, except those of
    /// [`EqAtRest`](Self::EqAtRest) and [`SteepEqAtRest`](Self::SteepEqAtRest) and the options of
    /// [`Distortion`](Self::Distortion). A
    /// distortion gets the signal that takes the longest. While an insert changes, the
    /// old and the new one both count.
    #[must_use]
    pub const fn cost(self) -> Cycles {
        Cycles::new(match self {
            Self::Filter => 10_900,
            Self::SteepFilter => 21_700,
            Self::Distortion => 22_200,
            Self::DistortionWithOptions => 69_300,
            Self::EqAtRest => 28_800,
            Self::Eq => 40_900,
            Self::SteepEqAtRest => 36_100,
            Self::SteepEq => 50_500,
            Self::Compressor => 9_800,
            Self::RingModulator => 9_400,
            Self::Gate => 6_600,
        })
    }
}

/// What a mix with the dry signal adds to a filter, an equalizer, a compressor, or a gate, from
/// the kernel `insert-filter-mixed`. A mix that rests at 100% adds nothing.
pub const INSERT_MIX: Cycles = Cycles::new(4800);

/// The channel of a track and its three slots without inserts, from the kernels `mixer` and
/// `insert-none`.
pub const CHANNEL: Cycles = Cycles::new(9200);

/// The sum of the tracks, both sends, and the master, from the kernels `mixer` and `load`.
pub const MIXER: Cycles = Cycles::thousands(225);

/// The reverb alone, on the core that renders it, from the kernel `mixer`.
pub const REVERB: Cycles = Cycles::thousands(85);

/// The sum of the tracks and the delay alone, from the kernel `song-slowest`.
pub const SUM_AND_DELAY: Cycles = Cycles::thousands(78);

/// An [`InsertKind::Distortion`] with the sound of an instrument, from the kernels `song-*`.
/// Noise, which the figure of the insert covers, takes about twice as long.
pub const USUAL_DISTORTION: Cycles = Cycles::new(10_500);

/// The handover of a job to the other core and back, without the wait for its end. It is inferred
/// from how long the first core waits on the unit when the other one is done before it.
pub const EXCHANGE: Cycles = Cycles::new(1500);

/// The modulation of a synthesizer track with all connections in use and 4 voices, without
/// the start of a note, from the kernel `synthesizer`.
pub const SYNTHESIZER_MODULATION: Cycles = Cycles::thousands(23);

/// The same with the patch of the kernel `synthesizer-plain`.
pub const PLAIN_SYNTHESIZER_MODULATION: Cycles = Cycles::thousands(17);

/// The modulation of a break track in the block in which a chop starts, from the kernel
/// `sampler`. The first block of a new patch takes about 19 thousand cycles more.
pub const SAMPLER_MODULATION: Cycles = Cycles::thousands(22);

/// The same with the patch of the kernel `sampler-plain`.
pub const PLAIN_SAMPLER_MODULATION: Cycles = Cycles::thousands(19);

/// The modulation of a drum track with the start of 4 hits, from the kernel
/// `load-track-drums`.
pub const KIT_MODULATION: Cycles = Cycles::thousands(43);

/// The same with the patch of the kernel `kit-plain`.
pub const PLAIN_KIT_MODULATION: Cycles = Cycles::thousands(10);

/// The quick sum with which each plan begins, with the step of the pressure, from the kernel
/// `voice-plan-quiet`. The reserve of the budget has to hold it.
pub const QUICK_SUM: Cycles = Cycles::thousands(2);

/// A plan that leaves something out, for a core without new notes, from the kernel
/// `voice-plan`.
pub const DECISION: Cycles = Cycles::new(8900);

/// What each new note on the core adds to such a plan.
pub const DECISION_NOTE: Cycles = Cycles::new(600);

/// What a plan needs to add up a track exactly, beside [`DECISION_NOTE`] for each of its new
/// notes. It does so only if the quick sum exceeds the budget and is too high.
pub const EXACT_SUM: Cycles = Cycles::new(2200);
