use core::{hint::black_box, iter};

use vave_engine::{
    COMPRESSOR, DISTORTION, EQ, FILTER, GATE, RING_MODULATOR, TrackReport, added_mix,
    context::TickContext,
    slot::{InsertTicks, Inserts},
};
use vave_mod::{
    Access, Amount, Connection, ConnectionIndex, Curve, Descriptor, INSERTS, InsertIndex,
    Modulator, ModulatorKind, ModuleDescriptor, Norm, PatchChange, Place, SlotIndex, SongPosition,
    Source, TrackModulation,
};
use vave_seq::TICKS;

use super::TICK;
use crate::{Digest, Event, Memory, bits, load::Stage, random::Random};

const BLOCKS: usize = 24;

/// The ticks of one channel in a block.
type Channel = [[f32; TICK]; TICKS];

/// The setting of each parameter of an insert at rest, at which an equalizer changes the
/// signal.
const AT_REST: Norm = Norm::saturating(3 << 13);

/// The blocks at which every slot changes its module at once, and to which one.
const CHANGES: [(usize, [Option<&ModuleDescriptor>; INSERTS]); 6] = [
    (0, [Some(&DISTORTION), Some(&FILTER), Some(&DISTORTION)]),
    (4, [Some(&FILTER), Some(&DISTORTION), Some(&FILTER)]),
    (8, [Some(&DISTORTION); INSERTS]),
    (12, [Some(&EQ), Some(&COMPRESSOR), Some(&GATE)]),
    (16, [Some(&RING_MODULATOR), Some(&EQ), Some(&COMPRESSOR)]),
    (20, [None; INSERTS]),
];

/// Three slots, the modulation of their track, and the block that they change, which are too
/// large for the stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    modulation: TrackModulation,
    inserts: Option<Inserts>,
    left: Channel,
    right: Channel,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            inserts: None,
            left: [[0.0; TICK]; TICKS],
            right: [[0.0; TICK]; TICKS],
        }
    }
}

/// Which parameters of an insert move, of those that a modulator can move.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Moves {
    /// None of them.
    Nothing,
    /// The usual ones, which leave a distortion its plain curve.
    Usual,
    /// All of them.
    Everything,
}

/// What the first slot holds in a kernel, while the others are empty.
pub(super) struct Single {
    module: Option<&'static ModuleDescriptor>,
    moves: Moves,
    /// Values of parameters by their numbers, over those that every kernel sets.
    settings: &'static [(u8, Norm)],
    /// The largest sample.
    level: f32,
}

impl Single {
    const fn moving(module: &'static ModuleDescriptor) -> Self {
        Self {
            module: Some(module),
            ..NONE
        }
    }
}

pub(super) const NONE: Single = Single {
    module: None,
    moves: Moves::Usual,
    settings: &[],
    level: 1.0,
};

pub(super) const ONE_FILTER: Single = Single::moving(&FILTER);

/// A filter with other settings.
const fn one_filter_of(settings: &'static [(u8, Norm)]) -> Single {
    Single {
        settings,
        ..ONE_FILTER
    }
}

pub(super) const FILTER_MIXED: Single = one_filter_of(&[(5, Norm::HALF)]);
pub(super) const LOW_6: Single = one_filter_of(&[(1, Norm::ZERO), (4, Norm::ZERO)]);
pub(super) const LOW_24: Single = one_filter_of(&[(1, Norm::ZERO), (4, Norm::ONE)]);
pub(super) const HIGH_24: Single = one_filter_of(&[(1, Norm::ONE), (4, Norm::ONE)]);

/// The driven signal has steps on both sides of the length from which a distortion needs the areas
/// under its curve, which takes the longest.
pub(super) const ONE_DISTORTION: Single = Single {
    level: 0.003,
    ..Single::moving(&DISTORTION)
};

/// The entries of the list of types that a distortion has.
const DISTORTION_TYPES: u8 = 8;

/// A distortion with other settings.
const fn one_distortion_of(settings: &'static [(u8, Norm)]) -> Single {
    Single {
        settings,
        ..ONE_DISTORTION
    }
}

pub(super) const TUBE: Single = one_distortion_of(&[(1, Norm::for_choice(1, DISTORTION_TYPES))]);
pub(super) const HARD: Single = one_distortion_of(&[(1, Norm::for_choice(2, DISTORTION_TYPES))]);
pub(super) const FOLD: Single = one_distortion_of(&[(1, Norm::for_choice(3, DISTORTION_TYPES))]);
pub(super) const SINE_FOLD: Single =
    one_distortion_of(&[(1, Norm::for_choice(4, DISTORTION_TYPES))]);
pub(super) const RECTIFY: Single = one_distortion_of(&[(1, Norm::for_choice(5, DISTORTION_TYPES))]);
pub(super) const BITS: Single = one_distortion_of(&[(1, Norm::for_choice(6, DISTORTION_TYPES))]);
pub(super) const RATE: Single = one_distortion_of(&[(1, Norm::for_choice(7, DISTORTION_TYPES))]);
pub(super) const BIASED: Single = one_distortion_of(&[(3, AT_REST)]);
pub(super) const TILTED: Single = one_distortion_of(&[(4, AT_REST)]);
pub(super) const MIXED: Single = one_distortion_of(&[(5, AT_REST)]);

/// A distortion whose parameters all move, with the curve that takes the longest.
pub(super) const DISTORTION_MOVING: Single = Single {
    moves: Moves::Everything,
    ..SINE_FOLD
};

pub(super) const ONE_EQ_AT_REST: Single = Single {
    moves: Moves::Nothing,
    ..ONE_EQ
};

pub(super) const ONE_EQ: Single = Single::moving(&EQ);

/// A band with a steep type, which is all that an equalizer may have: a bell with 12 dB per octave.
const STEEP: &[(u8, Norm)] = &[(13, Norm::for_choice(1, 4))];

pub(super) const STEEP_EQ: Single = Single {
    settings: STEEP,
    ..ONE_EQ
};

pub(super) const STEEP_EQ_AT_REST: Single = Single {
    settings: STEEP,
    ..ONE_EQ_AT_REST
};

pub(super) const ONE_COMPRESSOR: Single = Single::moving(&COMPRESSOR);
pub(super) const ONE_GATE: Single = Single::moving(&GATE);
pub(super) const ONE_RING_MODULATOR: Single = Single::moving(&RING_MODULATOR);

/// Reports two blocks of one insert, after the block in which it enters the slot.
pub(super) fn run_single(memory: &mut Memory, single: &Single, emit: &mut dyn FnMut(Event)) {
    let state = start(memory);
    load(
        &mut state.modulation,
        [single.module, None, None],
        single.moves,
    );
    let place = InsertIndex::all().map(Place::Insert).next();
    for (number, value) in single.settings {
        if let Some(place) = place
            && let Some(target) = state.modulation.patch().parameter(place, *number)
        {
            change(&mut state.modulation, &PatchChange::Base(target, *value));
        }
    }
    follow(state);
    if single.moves == Moves::Nothing {
        for index in ConnectionIndex::all() {
            change(&mut state.modulation, &PatchChange::Connection(index, None));
        }
        if let Some((place, module)) = place.zip(single.module) {
            for number in numbers(module) {
                if let Some(target) = state.modulation.patch().parameter(place, number) {
                    change(&mut state.modulation, &PatchChange::Base(target, AT_REST));
                }
            }
        }
    }
    let mut random = Random::new();
    for block in 0..3 {
        for (left, right) in samples_mut(&mut state.left).zip(samples_mut(&mut state.right)) {
            (*left, *right) = (
                single.level * random.sample(),
                single.level * random.sample(),
            );
        }
        if block == 0 {
            process(state, &mut |_| {});
        } else {
            process(state, emit);
        }
    }
}

/// Returns empty slots, and a modulation whose slots all hold LFOs of the track.
fn start(memory: &mut Memory) -> &mut State {
    let state: &mut State = memory.start().state;
    state.inserts = Some(Inserts::new());
    let lfo = Modulator::new(ModulatorKind::Lfo);
    for slot in SlotIndex::all() {
        change(&mut state.modulation, &PatchChange::Slot(slot, Some(lfo)));
    }
    state
}

pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let state = start(memory);
    let mut random = Random::new();
    for block in 0..BLOCKS {
        for (start, modules) in &CHANGES {
            if *start == block {
                load(&mut state.modulation, *modules, Moves::Usual);
                if let Some(inserts) = &mut state.inserts {
                    InsertIndex::all().for_each(|index| inserts.renew(index));
                }
                follow(state);
            }
        }
        for (left, right) in samples_mut(&mut state.left).zip(samples_mut(&mut state.right)) {
            (*left, *right) = (random.sample(), random.sample());
        }
        process(state, emit);
    }
}

fn change(modulation: &mut TrackModulation, change: &PatchChange) {
    let result = modulation.apply(black_box(change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
}

/// Returns whether a kernel with the usual patch sets this parameter of an insert.
fn is_usual(module: &ModuleDescriptor, number: u8) -> bool {
    module.kind() != DISTORTION.kind() || matches!(number, 2 | 6)
}

/// Returns the numbers of all parameters of an insert, except its switch, the types of an
/// equalizer, and a mix that is added behind it. That mix has the same cost for each insert and a
/// kernel of its own.
fn numbers(module: &ModuleDescriptor) -> impl Iterator<Item = u8> {
    let added = added_mix(module.kind());
    let is_eq = module.kind() == EQ.kind();
    let is_type =
        move |parameter: &Descriptor| is_eq && matches!(parameter.curve(), Curve::Choices(_));
    let parameters = module.parameters().iter();
    let numbers = parameters.filter(move |parameter| !is_type(parameter));
    let numbers = numbers.map(Descriptor::number);
    numbers.filter(move |number| *number != 0 && Some(*number) != added)
}

/// Gives the slots their modules and moves the parameters that a modulator can move.
#[inline(never)]
fn load(
    modulation: &mut TrackModulation,
    modules: [Option<&'static ModuleDescriptor>; INSERTS],
    moves: Moves,
) {
    for index in ConnectionIndex::all() {
        change(modulation, &PatchChange::Connection(index, None));
    }
    let mut connections = ConnectionIndex::all();
    for (index, module) in InsertIndex::all().zip(modules) {
        let place = Place::Insert(index);
        change(modulation, &PatchChange::Module(place, module));
        let slots = iter::repeat_with(SlotIndex::all).flatten();
        let numbers = module.into_iter().flat_map(|module| {
            numbers(module)
                .filter(move |number| moves == Moves::Everything || is_usual(module, *number))
        });
        for (number, slot) in numbers.zip(slots) {
            let Some(target) = modulation.patch().parameter(place, number) else {
                continue;
            };
            change(modulation, &PatchChange::Base(target, Norm::HALF));
            let access = modulation
                .patch()
                .descriptor(target)
                .map(Descriptor::access);
            if access == Some(Access::Modulated)
                && let Some(connection) = connections.next()
                && let Ok(amount) = Amount::new(black_box(1500))
            {
                let item = Connection::new(Source::Slot(slot), target, amount);
                change(modulation, &PatchChange::Connection(connection, Some(item)));
            }
        }
    }
}

/// Tells the slots which modules the patch has.
fn follow(state: &mut State) {
    if let Some(inserts) = &mut state.inserts {
        inserts.follow(state.modulation.patch(), &mut TrackReport::new());
    }
}

fn samples_mut(channel: &mut Channel) -> impl Iterator<Item = &mut f32> {
    channel.as_flattened_mut().iter_mut()
}

/// Reads all ticks and then plays them, as a track does.
#[inline(never)]
fn process(state: &mut State, emit: &mut dyn FnMut(Event)) {
    let Some(inserts) = &mut state.inserts else {
        return;
    };
    let modulation = &mut state.modulation;
    let mut ticks = InsertTicks::new();
    emit(Event::BlockStart);
    for (tick, number) in ticks.ticks_mut().zip(1..) {
        modulation.tick(SongPosition::START);
        emit(Event::StageEnd(Stage::Modulation));
        let context = TickContext::new(modulation, &[], 0.0);
        inserts.read(&context, tick);
        if number < TICKS {
            emit(Event::StageEnd(Stage::Distortion));
        }
    }
    inserts.play(&ticks, &mut state.left, &mut state.right, None);
    emit(Event::StageEnd(Stage::Distortion));
    let mut digest = Digest::new();
    for channel in [&state.left, &state.right] {
        for sample in channel.as_flattened() {
            digest.add(bits(*sample));
        }
    }
    emit(Event::Result(digest.value()));
}
