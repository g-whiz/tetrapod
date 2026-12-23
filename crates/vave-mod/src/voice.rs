use crate::{
    Amount, ModulatorKind, Norm, VOICE_SLOTS,
    counts::{OFFSETS, VOICE_TARGETS},
    cycles::Cycles,
    modulator::State,
    source::Sources,
};

const MIDDLE_PITCH: f32 = 60.0;

/// The values that a note brings to its voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteValues {
    count: u32,
    pitch: f32,
    level: Norm,
    pan: Amount,
    engine: Amount,
}

impl NoteValues {
    /// Creates the values of a note with `pitch` in semitones after tuning, where
    /// 60 is middle C.
    ///
    /// The random values of the note depend on `count`, so equal counts give equal
    /// values. For a note of a clip, the caller makes it from the place of the note
    /// in the clip and the pass, so that notes played by hand change nothing in the
    /// clip. Those count for themselves.
    #[must_use]
    pub const fn new(count: u32, pitch: f32, level: Norm) -> Self {
        Self {
            count,
            pitch,
            level,
            pan: Amount::ZERO,
            engine: Amount::ZERO,
        }
    }

    /// Sets the position between left at -1 and right at 1.
    #[must_use]
    pub const fn with_pan(self, pan: Amount) -> Self {
        Self { pan, ..self }
    }

    /// Sets the value whose meaning depends on the engine.
    #[must_use]
    pub const fn with_engine_value(self, engine: Amount) -> Self {
        Self { engine, ..self }
    }

    pub(crate) const fn count(&self) -> u32 {
        self.count
    }

    /// Returns the values that connections read, except the random one.
    pub(crate) fn sources(&self) -> (f32, f32) {
        (self.level.to_f32(), key_tracking(self.pitch))
    }

    /// Returns what the note adds to its parameters, in the order of
    /// `NoteValue::ALL`, and 0 in the last place. A full level leaves its parameter
    /// as it is, and a level of 0 brings it to 0.
    pub(crate) fn offsets(&self) -> [f32; OFFSETS] {
        [
            self.level.to_f32() - 1.0,
            self.pan.to_f32(),
            self.engine.to_f32(),
            0.0,
        ]
    }
}

fn key_tracking(pitch: f32) -> f32 {
    let key = (pitch - MIDDLE_PITCH) / MIDDLE_PITCH;
    if key.is_nan() {
        0.0
    } else {
        key.clamp(-1.0, 1.0)
    }
}

/// The state of one voice, which has a value for each target that differs
/// between voices.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Voice {
    pub(crate) is_sounding: bool,
    pub(crate) note: u32,
    pub(crate) start: Cycles,
    pub(crate) sources: Sources,
    pub(crate) offsets: [f32; OFFSETS],
    pub(crate) states: [State; VOICE_SLOTS],
    pub(crate) values: [f32; VOICE_TARGETS],
}

impl Voice {
    pub(crate) const IDLE: Self = Self {
        is_sounding: false,
        note: 0,
        start: Cycles::ZERO,
        sources: Sources::INITIAL,
        offsets: [0.0; OFFSETS],
        states: [State::new(ModulatorKind::Lfo); VOICE_SLOTS],
        values: [0.0; VOICE_TARGETS],
    };
}
