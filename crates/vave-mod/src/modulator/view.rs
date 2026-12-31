use crate::{
    Amount, ModulatorKind, Norm, SLOT_PARAMETERS, STEPS, SlotIndex, Sum,
    cycles::Cycles,
    hash::RandomStream,
    modulator::{Clock, Envelope, RandomClock, Settings, SlotValues, State},
};

/// Where a modulator is in its movement.
///
/// The whole cycles count from the last restart. For an envelope, they count its stages in the
/// order attack, hold, decay, sustain, and release, and the last one is its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModulatorPosition {
    kind: ModulatorKind,
    note: u32,
    cycle: u32,
    place: f32,
    /// The level of an envelope that runs, which depends on where its stage has started.
    level: Option<f32>,
}

impl ModulatorPosition {
    /// Creates a position of a modulator of this kind from the count of a note, the number of
    /// whole cycles, and the part of a cycle after them, which is limited to the range from 0
    /// to 1.
    #[must_use]
    pub const fn new(kind: ModulatorKind, note: u32, cycle: u32, place: f32) -> Self {
        Self {
            kind,
            note,
            cycle,
            place: place.clamp(0.0, 1.0),
            level: None,
        }
    }

    /// Returns the kind of the modulator, which decides what the cycles count.
    #[must_use]
    pub const fn kind(self) -> ModulatorKind {
        self.kind
    }

    /// Returns the count of the note that the random values depend on.
    #[must_use]
    pub const fn note(self) -> u32 {
        self.note
    }

    /// Returns the number of whole cycles, or that of a stage.
    #[must_use]
    pub const fn cycle(self) -> u32 {
        self.cycle
    }

    /// Returns the part of the cycle that has passed, from 0 to 1.
    #[must_use]
    pub const fn place(self) -> f32 {
        self.place
    }

    pub(crate) fn of(kind: ModulatorKind, present: &State, note: u32) -> Self {
        match present {
            State::Envelope(envelope) => {
                let (stage, progress) = envelope.position();
                Self {
                    level: Some(envelope.level()),
                    ..Self::new(kind, note, stage, progress)
                }
            }
            State::Clock(_) | State::Random(_) => {
                let Cycles { whole, fraction } = present.cycles();
                Self::new(kind, note, whole, Cycles::fraction_of(fraction))
            }
        }
    }
}

/// The output of a modulator at any position, for a screen that draws it.
///
/// It comes from the same functions as the sound. The parameters stand still. At a position
/// that the caller has created, the attack of an envelope starts from 0 and its release from
/// its sustain. A position that a track has reported gives the output of that track, also after
/// a note has started the envelope again on the way.
///
/// # Examples
///
/// ```
/// use vave_mod::{
///     Amount, ModulatorCurve, ModulatorKind, ModulatorPosition, Norm, SLOT_PARAMETERS, STEPS,
///     SlotIndex,
/// };
///
/// let mut values = [Norm::ZERO; SLOT_PARAMETERS];
/// for parameter in ModulatorKind::Lfo.descriptor().parameters() {
///     values[usize::from(parameter.number())] = parameter.default_value();
/// }
/// let steps = [Amount::ZERO; STEPS];
/// let mut curve = ModulatorCurve::new(ModulatorKind::Lfo, &values, &steps, SlotIndex::new(0)?, 0);
/// let peak = curve.output(ModulatorPosition::new(ModulatorKind::Lfo, 0, 0, 0.25));
/// assert!(peak > 0.99);
/// # Ok::<(), vave_mod::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct ModulatorCurve {
    settings: Settings,
    steps: [Amount; STEPS],
    random: RandomStream,
    /// It keeps the values of the last step, because each of them takes several hashes.
    random_clock: RandomClock,
}

impl ModulatorCurve {
    /// Creates the curve of a modulator from its parameters, in the order of its table.
    ///
    /// Only the steps modulator reads `steps`. Only the random one reads the slot and `seed`,
    /// which is that of the patch.
    #[must_use]
    pub fn new(
        kind: ModulatorKind,
        values: &[Norm; SLOT_PARAMETERS],
        steps: &[Amount; STEPS],
        slot: SlotIndex,
        seed: u32,
    ) -> Self {
        let mut applied: SlotValues = [0.0; SLOT_PARAMETERS];
        let parameters = kind.descriptor().parameters().iter().zip(values);
        for (place, (parameter, value)) in applied.iter_mut().zip(parameters) {
            *place = parameter.curve().apply(Sum::from(*value));
        }
        Self {
            settings: Settings::new(kind, &applied),
            steps: *steps,
            random: RandomStream::new(seed, slot.number()),
            random_clock: RandomClock::new(Clock::START),
        }
    }

    /// Returns the output, which is from 0 to 1 for a unipolar modulator and from -1 to 1 for a
    /// bipolar one.
    #[must_use]
    #[inline]
    pub fn output(&mut self, position: ModulatorPosition) -> f32 {
        match (position.level, &self.settings) {
            (Some(level), Settings::Envelope(settings)) => settings.output.apply(level),
            (Some(level), Settings::Lfo(_) | Settings::Steps(_) | Settings::Random(_)) => level,
            (None, _) => self.output_at(position.note, position.cycle, position.place),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a place lies between 0 and 1, and a conversion to an integer saturates"
    )]
    fn output_at(&mut self, note: u32, cycle: u32, place: f32) -> f32 {
        let clock = Clock::starting_at(Cycles {
            whole: cycle,
            fraction: (place * 4_294_967_296.0) as u32,
        });
        match &self.settings {
            Settings::Lfo(settings) => settings.output.apply(clock.wave(settings)),
            Settings::Envelope(settings) => {
                let level = Envelope::level_at(cycle, place, settings);
                settings.output.apply(level)
            }
            Settings::Steps(settings) => settings.output_at(clock, &self.steps),
            Settings::Random(settings) => {
                let stream = self.random.of_note(note);
                self.random_clock.clock = clock;
                let wave = self.random_clock.value(settings, stream);
                settings.output.apply(wave)
            }
        }
    }
}
