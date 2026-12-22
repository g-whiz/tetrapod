use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, Descriptor, INSTRUMENT_PARAMETERS, Lane, LaneIndex,
    LaneMode, MACRO_PARAMETERS, MacroIndex, Modulator, ModulatorKind, ModuleDescriptor, ModuleKind,
    Norm, NoteValue, NoteValues, ParameterIndex, PatchChange, Place, Scope, SlotIndex,
    SongPosition, Source, TICK_SECONDS, TrackModulation, Unit, VoiceIndex,
};

/// The first parameter of the test instrument that has a value for each voice.
pub(crate) const FIRST_VOICE_PARAMETER: u8 = 64;
pub(crate) const LEVEL: u8 = 125;
pub(crate) const PAN: u8 = 126;
pub(crate) const ENGINE: u8 = 127;

static PARAMETERS: [Descriptor; INSTRUMENT_PARAMETERS] = {
    let curve = Curve::Linear { min: 0.0, max: 1.0 };
    let parameter = Descriptor::new(0, "P", Unit::None, curve, Norm::HALF);
    let mut table = [parameter; INSTRUMENT_PARAMETERS];
    let mut number = 0;
    while number < 128 {
        let parameter = Descriptor::new(number, "P", Unit::None, curve, Norm::HALF);
        table[number as usize] = match number {
            LEVEL => parameter.with_note_value(NoteValue::Level),
            PAN => parameter.with_note_value(NoteValue::Pan),
            ENGINE => parameter.with_note_value(NoteValue::Engine),
            FIRST_VOICE_PARAMETER.. => parameter.per_voice(),
            _ => parameter,
        };
        number += 1;
    }
    table
};

pub(crate) fn leaked(parameters: &'static [Descriptor]) -> &'static ModuleDescriptor {
    let module = ModuleDescriptor::new(ModuleKind::new(7), parameters).unwrap();
    Box::leak(Box::new(module))
}

pub(crate) fn instrument() -> &'static ModuleDescriptor {
    leaked(&PARAMETERS)
}

pub(crate) fn channel() -> &'static ModuleDescriptor {
    leaked(&MACRO_PARAMETERS)
}

pub(crate) struct Track {
    pub(crate) modulation: TrackModulation,
    pub(crate) position: SongPosition,
}

impl Track {
    pub(crate) fn new() -> Self {
        let mut track = Self {
            modulation: TrackModulation::new(),
            position: SongPosition::START,
        };
        track.apply(PatchChange::Module(Place::Instrument, Some(instrument())));
        track.apply(PatchChange::Module(Place::Channel, Some(channel())));
        track
    }

    pub(crate) fn apply(&mut self, change: PatchChange) {
        self.modulation
            .apply(&change)
            .unwrap_or_else(|error| panic!("{change:?}: {error}"));
    }

    pub(crate) fn parameter(&self, place: Place, number: u8) -> ParameterIndex {
        self.modulation.patch().parameter(place, number).unwrap()
    }

    pub(crate) fn instrument(&self, number: u8) -> ParameterIndex {
        self.parameter(Place::Instrument, number)
    }

    pub(crate) fn set(&mut self, place: Place, number: u8, value: Norm) {
        let parameter = self.parameter(place, number);
        self.apply(PatchChange::Base(parameter, value));
    }

    pub(crate) fn set_slot(&mut self, slot: u8, kind: ModulatorKind, scope: Scope) -> Place {
        let slot = SlotIndex::new(slot).unwrap();
        self.apply(PatchChange::Slot(slot, Some(Modulator::new(kind, scope))));
        Place::Slot(slot)
    }

    pub(crate) fn connect(&mut self, connection: Connection) -> ConnectionIndex {
        let index = self.modulation.patch().vacant_connection().unwrap();
        self.apply(PatchChange::Connection(index, Some(connection)));
        index
    }

    pub(crate) fn automate(&mut self, index: u8, parameter: ParameterIndex, mode: LaneMode) {
        let lane = Lane::new(parameter, mode);
        self.apply(PatchChange::Lane(lane_index(index), Some(lane)));
    }

    /// Makes a parameter whose value is 0.5 plus half of the source.
    pub(crate) fn probe(&mut self, source: Source, number: u8) -> ParameterIndex {
        let target = self.instrument(number);
        let half = Amount::new(8192).unwrap();
        self.connect(Connection::new(source, target, half));
        target
    }

    pub(crate) fn track_probe(&self, parameter: ParameterIndex) -> f32 {
        2.0 * self.modulation.track_value(parameter) - 1.0
    }

    pub(crate) fn voice_probe(&self, parameter: ParameterIndex, voice: u8) -> f32 {
        2.0 * self.modulation.voice_value(parameter, voice_index(voice)) - 1.0
    }

    pub(crate) fn tick(&mut self) {
        self.position = self.position.advanced(6_000_000);
        self.modulation.tick(self.position);
    }

    pub(crate) fn run(&mut self, seconds: f32) {
        for _ in 0..ticks(seconds) {
            self.tick();
        }
    }

    pub(crate) fn note_on(&mut self, voice: u8, count: u32) {
        self.modulation
            .note_on(voice_index(voice), &NoteValues::new(count, 60.0, Norm::ONE));
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests run for a short and positive time"
)]
pub(crate) fn ticks(seconds: f32) -> u32 {
    (seconds / TICK_SECONDS).round() as u32
}

pub(crate) fn slot(index: u8) -> Source {
    Source::Slot(SlotIndex::new(index).unwrap())
}

pub(crate) fn macro_source(index: u8) -> Source {
    Source::Macro(MacroIndex::new(index).unwrap())
}

pub(crate) fn voice_index(index: u8) -> VoiceIndex {
    VoiceIndex::new(index).unwrap()
}

pub(crate) fn lane_index(index: u8) -> LaneIndex {
    LaneIndex::new(index).unwrap()
}

pub(crate) fn assert_close(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}
