use crate::{
    Amount, ModulatorKind, STEPS, TICK_SECONDS,
    cycles::Ratio,
    modulator::{
        Polarity, Restart, Shape, SlotValues,
        clock::{Clock, turn},
        numbers::{envelope, lfo, random, steps},
        tables::{DIVISIONS, POLARITIES, RESTARTS, SHAPES},
    },
};

/// How a clock moves in a tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClockSettings {
    /// The step of a free clock, in units of 2 to the power of -32 cycles.
    pub(crate) step: u32,
    /// The cycles in a quarter note of a synchronized clock.
    pub(crate) ratio: Option<Ratio>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LfoSettings {
    pub(crate) clock: ClockSettings,
    pub(crate) shape: Shape,
    /// In units of 2 to the power of -32 cycles.
    pub(crate) phase: u32,
    /// The part of the cycle that the first half of the wave takes, which lies
    /// between 0 and 1.
    pub(crate) skew: f32,
    pub(crate) output: OutputRange,
}

/// The values that a wave from -1 to 1, or the level of an envelope from 0 to 1, turns into.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OutputRange {
    centre: f32,
    reach: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EnvelopeSettings {
    pub(crate) attack: f32,
    pub(crate) hold: f32,
    pub(crate) decay: f32,
    pub(crate) sustain: f32,
    pub(crate) release: f32,
    pub(crate) bend: f32,
    pub(crate) output: OutputRange,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct StepSettings {
    pub(crate) clock: ClockSettings,
    pub(crate) count: u32,
    pub(crate) slew: f32,
    pub(crate) output: OutputRange,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RandomSettings {
    pub(crate) clock: ClockSettings,
    /// The number of steps after which the values repeat, or 0 for never.
    pub(crate) count: u32,
    /// The part of a step in which the value moves to the new one.
    pub(crate) smoothness: f32,
    /// The largest difference between two steps in a row, of values from -1 to 1.
    pub(crate) reach: f32,
    /// The number of steps, a power of two, in which a value can cross its whole range.
    pub(crate) span: u32,
    pub(crate) output: OutputRange,
}

/// The parameters of a modulator after their curves.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Settings {
    Lfo(LfoSettings),
    Envelope(EnvelopeSettings),
    Steps(StepSettings),
    Random(RandomSettings),
}

impl Settings {
    /// The settings of a slot without a modulator.
    pub(crate) const NONE: Self = Self::Envelope(EnvelopeSettings {
        attack: 0.0,
        hold: 0.0,
        decay: 0.0,
        sustain: 0.0,
        release: 0.0,
        bend: 1.0,
        output: OutputRange {
            centre: 0.0,
            reach: 1.0,
        },
    });

    pub(crate) fn new(kind: ModulatorKind, values: &SlotValues) -> Self {
        let value = |number| value(values, number);
        match kind {
            ModulatorKind::Lfo => Self::Lfo(LfoSettings {
                clock: ClockSettings::new(value(lfo::RATE), value(lfo::DIVISION)),
                shape: chosen(&SHAPES, value(lfo::SHAPE)).unwrap_or(Shape::Sine),
                phase: turn(value(lfo::PHASE)),
                skew: value(lfo::SKEW),
                output: OutputRange::new(value(lfo::POLARITY), 1.0),
            }),
            ModulatorKind::Envelope => Self::Envelope(EnvelopeSettings {
                attack: value(envelope::ATTACK),
                hold: value(envelope::HOLD),
                decay: value(envelope::DECAY),
                sustain: value(envelope::SUSTAIN),
                release: value(envelope::RELEASE),
                bend: value(envelope::BEND),
                output: OutputRange::of_level(value(envelope::POLARITY)),
            }),
            ModulatorKind::Steps => Self::Steps(StepSettings {
                clock: ClockSettings::new(value(steps::RATE), value(steps::DIVISION)),
                count: u32::from(entry(value(steps::LENGTH))) + 1,
                slew: value(steps::SLEW),
                output: OutputRange::new(value(steps::POLARITY), 1.0),
            }),
            ModulatorKind::Random => {
                let step = value(random::STEP);
                Self::Random(RandomSettings {
                    clock: ClockSettings::new(value(random::RATE), value(random::DIVISION)),
                    count: entry(value(random::REPEAT)).into(),
                    smoothness: value(random::SMOOTHNESS),
                    reach: 2.0 * step,
                    span: span(step),
                    output: OutputRange::new(value(random::POLARITY), value(random::RANGE)),
                })
            }
        }
    }
}

impl StepSettings {
    /// Returns the output at the place of a clock.
    #[inline]
    pub(crate) fn output_at(&self, clock: Clock, steps: &[Amount; STEPS]) -> f32 {
        let step = clock.step(self.count, self.slew, |index| {
            let step = usize::try_from(index)
                .ok()
                .and_then(|index| steps.get(index));
            step.map_or(0.0, |step| step.to_f32())
        });
        self.output.apply(step)
    }
}

impl ClockSettings {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a rate is positive and at most 40 Hz, which is far below one cycle per tick"
    )]
    fn new(rate: f32, division: f32) -> Self {
        Self {
            step: (rate * (TICK_SECONDS * 4_294_967_296.0) + 0.5) as u32,
            ratio: chosen(&DIVISIONS, division).flatten(),
        }
    }
}

/// Returns the smallest power of two that makes at least 1 with `step`, up to
/// [`LONGEST_SPAN`].
fn span(step: f32) -> u32 {
    let (mut span, mut share) = (1, step);
    while share < 1.0 && span < LONGEST_SPAN {
        span *= 2;
        share *= 2.0;
    }
    span
}

/// The span of the smallest step, which is a hundredth of the range.
const LONGEST_SPAN: u32 = 128;

impl OutputRange {
    /// Creates a range that goes from `-limit` or from 0 up to `limit`.
    fn new(polarity: f32, limit: f32) -> Self {
        match chosen(&POLARITIES, polarity).unwrap_or(Polarity::Bipolar) {
            Polarity::Bipolar => Self {
                centre: 0.0,
                reach: limit,
            },
            Polarity::Unipolar => Self {
                centre: 0.5 * limit,
                reach: 0.5 * limit,
            },
        }
    }

    /// Creates the range for a level from 0 to 1.
    fn of_level(polarity: f32) -> Self {
        let Self { centre, reach } = Self::new(polarity, 1.0);
        Self {
            centre: centre - reach,
            reach: 2.0 * reach,
        }
    }

    #[inline]
    pub(crate) const fn apply(self, wave: f32) -> f32 {
        self.centre + self.reach * wave
    }
}

impl Restart {
    /// Returns what restarts a modulator of `kind`. An envelope always follows the
    /// notes.
    pub(crate) fn of(kind: ModulatorKind, values: &SlotValues) -> Self {
        let number = match kind {
            ModulatorKind::Lfo => lfo::RESTART,
            ModulatorKind::Envelope => return Self::Note,
            ModulatorKind::Steps => steps::RESTART,
            ModulatorKind::Random => random::RESTART,
        };
        chosen(&RESTARTS, value(values, number)).unwrap_or(Self::Note)
    }
}

fn value(values: &SlotValues, number: u8) -> f32 {
    values.get(usize::from(number)).copied().unwrap_or_default()
}

fn chosen<T: Copy>(choices: &[(&str, T)], value: f32) -> Option<T> {
    choices
        .get(usize::from(entry(value)))
        .map(|(_, choice)| *choice)
}

/// Returns the place in a list that the curve of a choice has given.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is the number of a list entry, which is whole and below 128"
)]
const fn entry(value: f32) -> u8 {
    value as u8
}
