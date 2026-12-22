mod clock;
mod envelope;
mod tables;

use crate::{Amount, ModuleDescriptor, SLOT_PARAMETERS, STEPS, Scope, cycles::Cycles};

pub(crate) use clock::{Clock, Shape};
pub(crate) use envelope::Envelope;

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

    pub(crate) fn restart(self, values: &SlotValues) -> Restart {
        let value = match self {
            Self::Lfo => values.get(6),
            Self::Envelope => None,
            Self::Steps | Self::Random => values.get(4),
        };
        value.map_or(Restart::Note, |value| Restart::from_value(*value))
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

impl Restart {
    fn from_value(value: f32) -> Self {
        if value < 0.5 {
            Self::Note
        } else if value < 1.5 {
            Self::Clip
        } else {
            Self::Never
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs<'a> {
    pub(crate) values: &'a SlotValues,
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
    pub(crate) fn advance_clock(&mut self, values: &SlotValues, song: Cycles) {
        let [first, second, third, ..] = *values;
        match self {
            Self::Lfo(clock) | Self::Steps(clock) => clock.advance(second, third, song),
            Self::Random(clock) => clock.advance(first, second, song),
            Self::Envelope(_) => {}
        }
    }

    /// Moves one tick ahead and returns the new output.
    pub(crate) fn advance(&mut self, inputs: &Inputs<'_>) -> f32 {
        self.advance_clock(inputs.values, inputs.song);
        match self {
            Self::Lfo(clock) => {
                let [shape, _, _, phase, skew, fade_in, ..] = *inputs.values;
                clock.wave(Shape::from_value(shape), phase, skew) * clock.fade(fade_in)
            }
            Self::Envelope(envelope) => envelope.advance(inputs.values),
            Self::Steps(clock) => {
                let [length, _, _, slew, ..] = *inputs.values;
                clock.step(step_count(length + 1.0), slew, |index| {
                    usize::try_from(index)
                        .ok()
                        .and_then(|index| inputs.steps.get(index))
                        .map_or(0.0, |step| step.to_f32())
                })
            }
            Self::Random(clock) => {
                let [_, _, slew, repeat, ..] = *inputs.values;
                clock.step(step_count(repeat), slew, |index| inputs.random.value(index))
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is the number of a list entry, which is small and whole"
)]
fn step_count(value: f32) -> u32 {
    value as u32
}
