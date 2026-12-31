mod clock;
mod envelope;
pub mod numbers;
mod random;
mod settings;
mod tables;
mod view;

use crate::{Amount, ModuleDescriptor, SLOT_PARAMETERS, STEPS, cycles::Cycles};

pub(crate) use clock::{Clock, Movement, Shape};
pub(crate) use envelope::Envelope;
pub(crate) use random::RandomClock;
pub(crate) use settings::{ClockSettings, EnvelopeSettings, LfoSettings, RandomSettings, Settings};
pub use view::{ModulatorCurve, ModulatorPosition};

use crate::hash::RandomStream;

pub(crate) type SlotValues = [f32; SLOT_PARAMETERS];

/// A kind of modulator.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the kind, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModulatorKind {
    /// A low-frequency oscillator, which repeats a wave from -1 or from 0 to 1.
    Lfo,
    /// A rise and fall from 0 to 1 that follows a note.
    Envelope,
    /// Up to 16 values from -1 to 1 in a row.
    Steps,
    /// A new random value in each cycle, which can lie anywhere or near the one before.
    /// All of them lie between -1 or 0 and 1.
    Random,
}

impl ModulatorKind {
    /// Every kind.
    pub const ALL: [Self; 4] = [Self::Lfo, Self::Envelope, Self::Steps, Self::Random];

    /// Returns the table of the modulator's parameters.
    #[must_use]
    pub const fn descriptor(self) -> &'static ModuleDescriptor {
        match self {
            Self::Lfo => &tables::LFO,
            Self::Envelope => &tables::ENVELOPE,
            Self::Steps => &tables::STEP_SEQUENCE,
            Self::Random => &tables::RANDOM,
        }
    }
}

/// The modulator in a slot, which runs once for its track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modulator {
    kind: ModulatorKind,
}

impl Modulator {
    /// Creates a modulator.
    #[must_use]
    pub const fn new(kind: ModulatorKind) -> Self {
        Self { kind }
    }

    /// Returns the kind of the modulator.
    #[must_use]
    pub const fn kind(self) -> ModulatorKind {
        self.kind
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Restart {
    Note,
    Clip,
    Never,
}

/// Whether a modulator moves a parameter to both sides of its set value or to one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Polarity {
    Bipolar,
    Unipolar,
}

/// A note, as far as the modulators that restart with it depend on it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteStart {
    pub(crate) count: u32,
    pub(crate) position: Cycles,
}

impl NoteStart {
    pub(crate) const NONE: Self = Self {
        count: 0,
        position: Cycles::ZERO,
    };
}

/// What the modulator of a slot reads in a control tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs<'a> {
    pub(crate) position: Cycles,
    pub(crate) clip_start: Cycles,
    pub(crate) restart: Restart,
    pub(crate) steps: &'a [Amount; STEPS],
    pub(crate) random: RandomStream,
    /// The note that started last.
    pub(crate) note: NoteStart,
}

impl Inputs<'_> {
    #[inline]
    fn movement(&self, clock: &ClockSettings) -> Movement {
        let Some(ratio) = clock.ratio else {
            return Movement::By(clock.step);
        };
        match self.restart {
            Restart::Note => Movement::SinceNote {
                position: self.position,
                ratio,
            },
            Restart::Clip => Movement::To(self.position.since(self.clip_start).scaled(ratio)),
            Restart::Never => Movement::To(self.position.scaled(ratio)),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum State {
    Clock(Clock),
    Random(RandomClock),
    Envelope(Envelope),
}

impl State {
    pub(crate) const fn new(kind: ModulatorKind) -> Self {
        match kind {
            ModulatorKind::Lfo | ModulatorKind::Steps => Self::Clock(Clock::START),
            ModulatorKind::Random => Self::Random(RandomClock::new(Clock::START)),
            ModulatorKind::Envelope => Self::Envelope(Envelope::FINISHED),
        }
    }

    pub(crate) const fn cycles(&self) -> Cycles {
        match self {
            Self::Clock(clock) => clock.cycles(),
            Self::Random(random) => random.clock.cycles(),
            Self::Envelope(_) => Cycles::ZERO,
        }
    }

    /// Starts an envelope from its current level, or a clock from its beginning.
    pub(crate) const fn start(&mut self) {
        match self {
            Self::Clock(clock) => *clock = Clock::START,
            Self::Random(random) => *random = RandomClock::new(Clock::START),
            Self::Envelope(envelope) => envelope.start(),
        }
    }

    pub(crate) const fn release(&mut self) {
        if let Self::Envelope(envelope) = self {
            envelope.release();
        }
    }
}

impl Settings {
    /// Moves `state` one tick ahead and returns its output, which is 0 for a state of
    /// another kind.
    #[inline]
    pub(crate) fn advance(&self, inputs: &Inputs<'_>, state: &mut State) -> f32 {
        let note = inputs.note;
        match (self, state) {
            (Self::Lfo(settings), State::Clock(clock)) => {
                clock.advance(&inputs.movement(&settings.clock), note.position);
                settings.output.apply(clock.wave(settings))
            }
            (Self::Envelope(settings), State::Envelope(envelope)) => envelope.advance(settings),
            (Self::Steps(settings), State::Clock(clock)) => {
                clock.advance(&inputs.movement(&settings.clock), note.position);
                clock.step(settings.count, settings.slew, |index| {
                    let step = usize::try_from(index)
                        .ok()
                        .and_then(|index| inputs.steps.get(index));
                    step.map_or(0.0, |step| step.to_f32())
                })
            }
            (Self::Random(settings), State::Random(random)) => {
                random
                    .clock
                    .advance(&inputs.movement(&settings.clock), note.position);
                let stream = inputs.random.of_note(match inputs.restart {
                    Restart::Note => note.count,
                    Restart::Clip | Restart::Never => 0,
                });
                settings.output.apply(random.value(settings, stream))
            }
            _ => 0.0,
        }
    }
}
