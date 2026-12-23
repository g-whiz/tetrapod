use vave_mod::{
    Access, Amount, CHANNEL_PARAMETERS, Connection, ConnectionIndex, Curve, Descriptor,
    InsertIndex, Lane, MACRO_PARAMETERS, Modulator, ModulatorKind, Norm, Patch, PatchChange,
    PatchError, Place, SLOTS, Scope, SlotIndex, Source, StepIndex, Unit, VOICE_CONNECTIONS,
    VOICE_SLOTS,
};

use crate::{
    random::Random,
    setup::{
        FIRST_VOICE_PARAMETER, PAN, Track, channel, instrument, lane_index, leaked, macro_source,
        slot,
    },
};

const KINDS: [ModulatorKind; 4] = [
    ModulatorKind::Lfo,
    ModulatorKind::Envelope,
    ModulatorKind::Steps,
    ModulatorKind::Random,
];

fn connection_index(index: u8) -> ConnectionIndex {
    ConnectionIndex::new(index).unwrap()
}

fn slot_index(index: u8) -> SlotIndex {
    SlotIndex::new(index).unwrap()
}

fn lfo(scope: Scope) -> Modulator {
    Modulator::new(ModulatorKind::Lfo, scope)
}

/// Applies a change that must be refused without a trace.
fn refusal(track: &mut Track, change: PatchChange) -> PatchError {
    let before = track.modulation.patch().clone();
    let error = track.modulation.apply(&change).unwrap_err();
    assert_eq!(*track.modulation.patch(), before, "{change:?}");
    error
}

fn connecting(index: u8, connection: Connection) -> PatchChange {
    PatchChange::Connection(connection_index(index), Some(connection))
}

#[test]
fn a_parameter_is_found_by_its_number_in_any_table() {
    static TABLE: [Descriptor; 4] = {
        let curve = Curve::Linear { min: 0.0, max: 1.0 };
        [
            Descriptor::new(2, "C", Unit::None, curve, Norm::ZERO),
            Descriptor::new(1, "B", Unit::None, curve, Norm::ZERO),
            Descriptor::new(0, "A", Unit::None, curve, Norm::ZERO),
            Descriptor::new(9, "J", Unit::None, curve, Norm::ZERO),
        ]
    };
    let mut track = Track::new();
    let module = Some(leaked(&TABLE));
    track.apply(PatchChange::Module(Place::Instrument, module));
    let patch = track.modulation.patch();
    let name = |number| {
        let parameter = patch.parameter(Place::Instrument, number)?;
        Some(patch.descriptor(parameter)?.name())
    };
    let names = [0, 1, 2, 3, 9, 200].map(name);
    assert_eq!(
        names,
        [Some("A"), Some("B"), Some("C"), None, Some("J"), None]
    );
}

#[test]
fn a_slot_moves_only_higher_slots() {
    let mut track = Track::new();
    for index in 0..8 {
        track.set_slot(index, ModulatorKind::Lfo, Scope::Track);
    }
    for source in 0..8 {
        for target in 0..8 {
            let rate = track.parameter(Place::Slot(slot_index(target)), 1);
            for connection in [
                Connection::new(slot(source), rate, Amount::ONE),
                Connection::new(macro_source(0), rate, Amount::ONE).scaled_by(slot(source)),
            ] {
                let change = connecting(0, connection);
                if source < target {
                    track.apply(change);
                } else {
                    assert_eq!(refusal(&mut track, change), PatchError::SlotOrder);
                }
            }
        }
    }
}

fn random_change(random: &mut Random, patch: &Patch) -> Option<PatchChange> {
    let slot = slot_index(random.byte_below(SLOTS));
    let place = match random.below(3) {
        0 => Place::Instrument,
        1 => Place::Channel,
        _ => Place::Slot(slot),
    };
    let parameter = patch.parameter(place, random.byte_below(128));
    let source = |random: &mut Random| match random.below(8) {
        0 => macro_source(random.byte_below(4)),
        1 => Source::NoteLevel,
        2 => Source::KeyTracking,
        3 => Source::NoteRandom,
        _ => Source::Slot(slot_index(random.byte_below(SLOTS))),
    };
    Some(match random.below(12) {
        0 | 1 => {
            let scope = if random.below(2) == 0 {
                Scope::Track
            } else {
                Scope::Voice
            };
            let kind = KINDS[usize::from(random.byte_below(4))];
            PatchChange::Slot(slot, Some(Modulator::new(kind, scope)))
        }
        2 => PatchChange::Slot(slot, None),
        3 => PatchChange::Base(parameter?, random.norm()),
        4 => {
            let lane = Lane::new(parameter?);
            PatchChange::Lane(lane_index(random.byte_below(8)), Some(lane))
        }
        5 if random.below(20) == 0 => PatchChange::Module(Place::Instrument, Some(instrument())),
        _ => {
            let connection = Connection::new(source(random), parameter?, random.amount());
            let connection = if random.below(2) == 0 {
                connection.scaled_by(source(random))
            } else {
                connection
            };
            connecting(random.byte_below(32), connection)
        }
    })
}

fn assert_valid(patch: &Patch) {
    let modulators = SlotIndex::all().filter_map(|slot| patch.slot(slot));
    let per_voice = modulators.filter(|modulator| modulator.scope() == Scope::Voice);
    assert!(per_voice.count() <= VOICE_SLOTS);

    let connections: Vec<_> = ConnectionIndex::all()
        .filter_map(|index| patch.connection(index))
        .collect();
    let per_voice = connections
        .iter()
        .filter(|connection| patch.runs_per_voice(**connection));
    assert!(per_voice.count() <= VOICE_CONNECTIONS);
    for connection in connections {
        let descriptor = patch.descriptor(connection.target()).unwrap();
        assert_eq!(descriptor.access(), Access::Modulated);
        for source in [Some(connection.source()), connection.scaling()] {
            let Some(Source::Slot(source)) = source else {
                continue;
            };
            assert!(patch.slot(source).is_some());
            let first_target = usize::from(connection.target().number()) / 8;
            assert!(first_target > usize::from(source.number()) || first_target >= SLOTS);
        }
    }
}

#[test]
fn random_edits_never_break_a_rule() {
    let mut random = Random::new(0x6a09_e667);
    let mut accepted = 0;
    for _ in 0..50 {
        let mut track = Track::new();
        for _ in 0..500 {
            let patch = track.modulation.patch().clone();
            let Some(change) = random_change(&mut random, &patch) else {
                continue;
            };
            match track.modulation.apply(&change) {
                Ok(()) => accepted += 1,
                Err(_) => assert_eq!(*track.modulation.patch(), patch),
            }
            assert_valid(track.modulation.patch());
        }
    }
    assert!(accepted > 5000, "only {accepted} edits were accepted");
}

#[test]
fn the_limits_per_voice_hold_for_connections_and_slots() {
    let mut track = Track::new();
    let target = track.instrument(FIRST_VOICE_PARAMETER);
    let connection = Connection::new(Source::NoteLevel, target, Amount::ONE);
    for _ in 0..VOICE_CONNECTIONS {
        track.connect(connection);
    }
    assert_eq!(
        refusal(&mut track, connecting(20, connection)),
        PatchError::TooManyVoiceConnections
    );
    track.apply(connecting(3, connection));

    track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    track.connect(Connection::new(slot(0), target, Amount::ONE));
    let change = PatchChange::Slot(slot_index(0), Some(lfo(Scope::Voice)));
    assert_eq!(
        refusal(&mut track, change),
        PatchError::TooManyVoiceConnections
    );

    for index in 1..5 {
        track.set_slot(index, ModulatorKind::Lfo, Scope::Voice);
    }
    let change = PatchChange::Slot(slot_index(5), Some(lfo(Scope::Voice)));
    assert_eq!(refusal(&mut track, change), PatchError::TooManyVoiceSlots);
}

#[test]
fn a_new_kind_of_modulator_makes_room_for_its_dropped_connections() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    let rate = track.parameter(place, 1);
    let into = track.connect(Connection::new(Source::NoteLevel, rate, Amount::ONE));
    let target = track.instrument(FIRST_VOICE_PARAMETER);
    for _ in 0..VOICE_CONNECTIONS {
        track.connect(Connection::new(Source::NoteLevel, target, Amount::ONE));
    }
    let change = PatchChange::Slot(slot_index(0), Some(lfo(Scope::Voice)));
    assert_eq!(
        refusal(&mut track, change),
        PatchError::TooManyVoiceConnections
    );
    track.set_slot(0, ModulatorKind::Envelope, Scope::Voice);
    assert_eq!(track.modulation.patch().connection(into), None);
}

#[test]
fn a_new_kind_of_modulator_drops_what_moved_the_old_one() {
    let mut track = Track::new();
    track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    let place = track.set_slot(1, ModulatorKind::Steps, Scope::Track);
    let step = StepIndex::new(3).unwrap();
    track.apply(PatchChange::Step(slot_index(1), step, Amount::ONE));
    let rate = track.parameter(place, 1);
    let sound = track.instrument(0);
    track.set(place, 1, Norm::ONE);
    let into = track.connect(Connection::new(slot(0), rate, Amount::ONE));
    let out = track.connect(Connection::new(slot(1), sound, Amount::ONE));
    let scaled = Connection::new(macro_source(0), sound, Amount::ONE).scaled_by(slot(1));
    let scaled = track.connect(scaled);
    track.automate(0, rate);

    track.set_slot(1, ModulatorKind::Steps, Scope::Voice);
    let patch = track.modulation.patch();
    assert!(patch.connection(into).is_some());
    assert_eq!(patch.base(rate), Norm::ONE);
    assert_eq!(patch.steps(slot_index(1))[3], Amount::ONE);

    track.set_slot(1, ModulatorKind::Lfo, Scope::Voice);
    let patch = track.modulation.patch();
    assert_eq!(patch.connection(into), None);
    assert_eq!(patch.lane(lane_index(0)), None);
    assert_ne!(patch.base(rate), Norm::ONE);
    assert_eq!(patch.steps(slot_index(1))[3], Amount::ZERO);
    assert!(patch.connection(out).is_some());

    track.apply(PatchChange::Slot(slot_index(1), None));
    let patch = track.modulation.patch();
    assert_eq!(patch.connection(out), None);
    assert_eq!(patch.connection(scaled), None);
}

#[test]
fn a_new_module_drops_what_moved_the_old_one() {
    let mut track = Track::new();
    let sound = track.instrument(5);
    track.apply(PatchChange::Base(sound, Norm::ONE));
    let connection = track.connect(Connection::new(macro_source(0), sound, Amount::ONE));
    track.automate(0, sound);
    track.apply(PatchChange::Module(Place::Instrument, Some(instrument())));
    let patch = track.modulation.patch();
    assert_eq!(patch.base(sound), Norm::HALF);
    assert_eq!(patch.connection(connection), None);
    assert_eq!(patch.lane(lane_index(0)), None);
}

#[test]
fn invalid_changes_are_refused() {
    let mut track = Track::new();
    let insert = Place::Insert(InsertIndex::new(2).unwrap());
    let sound = track.instrument(0);
    let first_macro = track.parameter(Place::Channel, 0);
    let place = track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    let restart = track.parameter(place, 6);
    track.apply(PatchChange::Module(Place::Instrument, None));

    let connect = |source, target| connecting(0, Connection::new(source, target, Amount::ONE));
    let automate = |target| {
        let lane = Lane::new(target);
        PatchChange::Lane(lane_index(0), Some(lane))
    };
    let step = StepIndex::new(0).unwrap();
    let mut macros = MACRO_PARAMETERS;
    macros[2] = macros[2].with_access(Access::Modulated);
    let modulated_macro = leaked(Box::leak(Box::new(macros)));
    for (change, expected) in [
        (
            PatchChange::Module(place, Some(channel())),
            PatchError::NotAModulePlace,
        ),
        (
            PatchChange::Module(place, Some(instrument())),
            PatchError::NotAModulePlace,
        ),
        (
            PatchChange::Module(Place::Channel, Some(modulated_macro)),
            PatchError::MissingMacros,
        ),
        (
            PatchChange::Module(insert, Some(instrument())),
            PatchError::ModuleTooLarge,
        ),
        (
            PatchChange::Module(Place::Channel, Some(leaked(&[]))),
            PatchError::MissingMacros,
        ),
        (
            PatchChange::Base(sound, Norm::ONE),
            PatchError::UnknownParameter,
        ),
        (
            connect(macro_source(0), sound),
            PatchError::UnknownParameter,
        ),
        (automate(sound), PatchError::UnknownParameter),
        (connect(slot(0), first_macro), PatchError::NotModulatable),
        (automate(restart), PatchError::NotAutomatable),
        (connect(slot(1), restart), PatchError::NotModulatable),
        (
            PatchChange::Step(slot_index(0), step, Amount::ONE),
            PatchError::NotASequence,
        ),
        (
            PatchChange::Step(slot_index(1), step, Amount::ONE),
            PatchError::EmptySlot,
        ),
    ] {
        assert_eq!(refusal(&mut track, change), expected, "{change:?}");
    }

    track.apply(PatchChange::Module(Place::Instrument, Some(instrument())));
    assert_eq!(
        refusal(&mut track, connect(slot(1), sound)),
        PatchError::EmptySlot
    );
    track.automate(1, sound);
    assert_eq!(
        refusal(&mut track, automate(sound)),
        PatchError::AlreadyAutomated
    );
}

#[test]
fn every_place_finds_its_parameters_by_their_number() {
    static TABLE: [Descriptor; CHANNEL_PARAMETERS] = {
        const CURVE: Curve = Curve::Linear { min: 0.0, max: 1.0 };
        const fn parameter(number: u8) -> Descriptor {
            Descriptor::new(number, "P", Unit::None, CURVE, Norm::ZERO)
                .with_access(Access::AutomatedOnly)
        }
        [
            parameter(70),
            parameter(60),
            parameter(50),
            parameter(40),
            parameter(30),
            parameter(20),
            parameter(10),
            parameter(0),
        ]
    };
    let mut patch = Patch::new();
    let places = [
        Place::Instrument,
        Place::Insert(InsertIndex::new(0).unwrap()),
        Place::Insert(InsertIndex::new(1).unwrap()),
        Place::Insert(InsertIndex::new(2).unwrap()),
        Place::NoteEffects,
        Place::Channel,
    ];
    let mut found = Vec::new();
    for place in places {
        assert_eq!(patch.parameter(place, 0), None);
        let module = leaked(&TABLE);
        patch
            .apply(&PatchChange::Module(place, Some(module)))
            .unwrap();
        assert_eq!(patch.module(place), Some(module));
        assert_eq!(patch.parameter(place, 1), None);
        for descriptor in &TABLE {
            let parameter = patch.parameter(place, descriptor.number()).unwrap();
            assert_eq!(patch.descriptor(parameter), Some(descriptor));
            found.push(parameter);
        }
    }
    found.sort();
    found.dedup();
    assert_eq!(found.len(), places.len() * TABLE.len());
}

#[test]
fn only_a_voice_source_with_a_voice_target_runs_per_voice() {
    let mut track = Track::new();
    track.set_slot(0, ModulatorKind::Envelope, Scope::Voice);
    let place = track.set_slot(1, ModulatorKind::Lfo, Scope::Voice);
    let patch = track.modulation.patch();
    let (sound, pan) = (track.instrument(0), track.instrument(PAN));
    let rate = track.parameter(place, 1);
    let connect = |source, target| Connection::new(source, target, Amount::ONE);
    assert!(patch.runs_per_voice(connect(slot(0), pan)));
    assert!(patch.runs_per_voice(connect(slot(0), rate)));
    assert!(!patch.runs_per_voice(connect(slot(0), sound)));
    assert!(!patch.runs_per_voice(connect(macro_source(0), pan)));
    let scaled = connect(macro_source(0), pan).scaled_by(Source::NoteLevel);
    assert!(patch.runs_per_voice(scaled));
}
