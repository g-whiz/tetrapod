mod clock;
mod envelope;
mod random;
mod settings;
mod tables;
mod view;

use crate::{Amount, ModuleDescriptor, SLOT_PARAMETERS, STEPS, Scope, cycles::Cycles};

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

/// The modulator in a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modulator {
    kind: ModulatorKind,
    scope: Scope,
}

impl Modulator {
    /// Creates a modulator that runs once for the track or once for each voice.
    #[must_use]
    pub const fn new(kind: ModulatorKind, scope: Scope) -> Self {
        Self { kind, scope }
    }

    /// Returns the kind of the modulator.
    #[must_use]
    pub const fn kind(self) -> ModulatorKind {
        self.kind
    }

    /// Returns whether the modulator runs once for the track or for each voice.
    #[must_use]
    pub const fn scope(self) -> Scope {
        self.scope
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

/// What the modulator of a slot reads in a control tick, for every voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs<'a> {
    pub(crate) position: Cycles,
    pub(crate) clip_start: Cycles,
    pub(crate) restart: Restart,
    pub(crate) steps: &'a [Amount; STEPS],
    pub(crate) random: RandomStream,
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

    /// Starts an envelope, or a clock from `cycles`.
    pub(crate) const fn start(&mut self, cycles: Cycles) {
        match self {
            Self::Clock(clock) => *clock = Clock::starting_at(cycles),
            Self::Random(random) => *random = RandomClock::new(Clock::starting_at(cycles)),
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
    /// Moves only the clock of `state` one tick ahead.
    pub(crate) fn advance_clock(&self, inputs: &Inputs<'_>, state: &mut State) {
        let clock = match self {
            Self::Lfo(settings) => &settings.clock,
            Self::Steps(settings) => &settings.clock,
            Self::Random(settings) => &settings.clock,
            Self::Envelope(_) => return,
        };
        let state = match state {
            State::Clock(clock) => clock,
            State::Random(random) => &mut random.clock,
            State::Envelope(_) => return,
        };
        state.advance(&inputs.movement(clock), Cycles::ZERO);
    }

    /// Moves each of `states` one tick ahead and writes its output over the one of
    /// `outputs` at the same place. The note at that place is the one that it
    /// follows.
    ///
    /// The kind is chosen once for all of them, and a state of another kind keeps
    /// its output.
    pub(crate) fn advance(
        &self,
        inputs: &Inputs<'_>,
        notes: &[NoteStart],
        states: &mut [State],
        outputs: &mut [f32],
    ) {
        let voices = states.iter_mut().zip(notes).zip(outputs);
        match self {
            Self::Lfo(settings) => {
                let movement = inputs.movement(&settings.clock);
                for ((state, note), output) in voices {
                    if let State::Clock(clock) = state {
                        clock.advance(&movement, note.position);
                        *output = settings.output.apply(clock.wave(settings));
                    }
                }
            }
            Self::Envelope(settings) => {
                for ((state, _), output) in voices {
                    if let State::Envelope(envelope) = state {
                        *output = envelope.advance(settings);
                    }
                }
            }
            Self::Steps(settings) => {
                let movement = inputs.movement(&settings.clock);
                for ((state, note), output) in voices {
                    if let State::Clock(clock) = state {
                        clock.advance(&movement, note.position);
                        *output = clock.step(settings.count, settings.slew, |index| {
                            let step = usize::try_from(index)
                                .ok()
                                .and_then(|index| inputs.steps.get(index));
                            step.map_or(0.0, |step| step.to_f32())
                        });
                    }
                }
            }
            Self::Random(settings) => {
                let movement = inputs.movement(&settings.clock);
                for ((state, note), output) in voices {
                    if let State::Random(random) = state {
                        random.clock.advance(&movement, note.position);
                        let stream = inputs.random.of_note(match inputs.restart {
                            Restart::Note => note.count,
                            Restart::Clip | Restart::Never => 0,
                        });
                        *output = settings.output.apply(random.value(settings, stream));
                    }
                }
            }
        }
    }
}
