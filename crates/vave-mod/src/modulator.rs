mod clock;
mod envelope;
mod settings;
mod tables;

use crate::{Amount, ModuleDescriptor, SLOT_PARAMETERS, STEPS, Scope, cycles::Cycles};

pub(crate) use clock::{Clock, Shape};
pub(crate) use envelope::Envelope;
pub(crate) use settings::{ClockSettings, EnvelopeSettings, LfoSettings, Settings, StepSettings};

use crate::hash::RandomKey;

pub(crate) type SlotValues = [f32; SLOT_PARAMETERS];

/// A kind of modulator.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModulatorKind {
    /// A low-frequency oscillator, which repeats a wave from -1 to 1.
    Lfo,
    /// A rise and fall from 0 to 1 that follows a note.
    Envelope,
    /// Up to 16 values from -1 to 1 in a row.
    Steps,
    /// A new random value from -1 to 1 in each cycle.
    Random,
}

impl ModulatorKind {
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

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs<'a> {
    pub(crate) song: Cycles,
    pub(crate) steps: &'a [Amount; STEPS],
    pub(crate) random: RandomKey,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum State {
    Lfo(Clock),
    Envelope(Envelope),
    Steps(Clock),
    Random(Clock),
}

impl State {
    pub(crate) const fn new(kind: ModulatorKind) -> Self {
        match kind {
            ModulatorKind::Lfo => Self::Lfo(Clock::START),
            ModulatorKind::Envelope => Self::Envelope(Envelope::FINISHED),
            ModulatorKind::Steps => Self::Steps(Clock::START),
            ModulatorKind::Random => Self::Random(Clock::START),
        }
    }

    pub(crate) const fn cycles(&self) -> Cycles {
        match self {
            Self::Lfo(clock) | Self::Steps(clock) | Self::Random(clock) => clock.cycles(),
            Self::Envelope(_) => Cycles::ZERO,
        }
    }

    /// Starts an envelope, or a clock from `cycles`.
    pub(crate) const fn start(&mut self, cycles: Cycles) {
        match self {
            Self::Lfo(clock) | Self::Steps(clock) | Self::Random(clock) => {
                *clock = Clock::starting_at(cycles);
            }
            Self::Envelope(envelope) => envelope.start(),
        }
    }

    pub(crate) const fn release(&mut self) {
        if let Self::Envelope(envelope) = self {
            envelope.release();
        }
    }

    /// Moves only the clock one tick ahead.
    pub(crate) fn advance_clock(&mut self, settings: &Settings, song: Cycles) {
        match (self, settings) {
            (
                Self::Lfo(clock),
                Settings::Lfo(LfoSettings {
                    clock: settings, ..
                }),
            )
            | (
                Self::Steps(clock),
                Settings::Steps(StepSettings {
                    clock: settings, ..
                }),
            )
            | (
                Self::Random(clock),
                Settings::Random(StepSettings {
                    clock: settings, ..
                }),
            ) => {
                clock.advance(settings, song);
            }
            (Self::Lfo(_) | Self::Envelope(_) | Self::Steps(_) | Self::Random(_), _) => {}
        }
    }

    /// Moves one tick ahead and returns the new output, which is 0 when the
    /// settings belong to another kind.
    pub(crate) fn advance(&mut self, settings: &Settings, inputs: &Inputs<'_>) -> f32 {
        match (self, settings) {
            (Self::Lfo(clock), Settings::Lfo(settings)) => {
                clock.advance(&settings.clock, inputs.song);
                clock.wave(settings) * clock.fade(settings.fade_in)
            }
            (Self::Envelope(envelope), Settings::Envelope(settings)) => envelope.advance(settings),
            (Self::Steps(clock), Settings::Steps(settings)) => {
                clock.advance(&settings.clock, inputs.song);
                clock.step(settings.count, settings.slew, |index| {
                    usize::try_from(index)
                        .ok()
                        .and_then(|index| inputs.steps.get(index))
                        .map_or(0.0, |step| step.to_f32())
                })
            }
            (Self::Random(clock), Settings::Random(settings)) => {
                clock.advance(&settings.clock, inputs.song);
                clock.step(settings.count, settings.slew, |index| {
                    inputs.random.value(index)
                })
            }
            (Self::Lfo(_) | Self::Envelope(_) | Self::Steps(_) | Self::Random(_), _) => 0.0,
        }
    }
}
