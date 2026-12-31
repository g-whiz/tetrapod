use core::hint::black_box;

use vave_dsp::TICK_FRAMES;
use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, Descriptor, Interpolation, Lane, LaneIndex,
    MACRO_PARAMETERS, MacroIndex, Modulator, ModulatorKind, ModuleDescriptor, ModuleKind, Norm,
    NoteValue, NoteValues, PatchChange, Place, Scope, Segment, SlotIndex, SongPosition, Source,
    TrackModulation, Unit, VoiceIndex, modulator_numbers::random,
};

/// The part of a quarter note that passes in one control tick at 120 BPM, which is
/// 6,230,000 for 32 frames.
pub(super) const TICK_ADVANCE: u32 = 6_230_000 * (TICK_FRAMES as u32) / 32;

/// The first parameter that has a value for each voice.
const VOICE_PARAMETERS: u8 = 64;

/// The first parameters that the lanes of the two clips of a track move.
const CLIPS: [u8; 2] = [30, 45];

static SOUND: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(1), &PARAMETERS);
static CHANNEL: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(0), &MACRO_PARAMETERS);

/// Parameters with four curves in turn, of which the last three follow the values
/// of the notes.
static PARAMETERS: [Descriptor; 128] = {
    const CURVES: [Curve; 4] = [
        Curve::Exponential {
            min: 20.0,
            octaves: 9.965_784,
        },
        Curve::Linear {
            min: -1.0,
            max: 1.0,
        },
        Curve::Decibels {
            min: -60.0,
            max: 0.0,
        },
        Curve::Square { max: 10.0 },
    ];
    let mut parameters = [Descriptor::new(0, "P", Unit::None, CURVES[0], Norm::HALF); 128];
    let mut number = 0_u8;
    while number < 128 {
        let default = if number % 4 == 2 {
            Norm::saturating(30_000)
        } else {
            Norm::HALF
        };
        let curve = CURVES[(number % 4) as usize];
        let parameter = Descriptor::new(number, "P", Unit::None, curve, default);
        parameters[number as usize] = match number {
            125 => parameter.with_note_value(NoteValue::Level),
            126 => parameter.with_note_value(NoteValue::Pan),
            127 => parameter.with_note_value(NoteValue::Engine),
            _ if number >= VOICE_PARAMETERS => parameter.per_voice(),
            _ => parameter,
        };
        number += 1;
    }
    parameters
};

/// The modulators of a track.
#[derive(Clone, Copy, Debug)]
pub(super) enum Slots {
    /// None.
    Empty,
    /// This number of the same modulator.
    Same(ModulatorKind, u8),
    /// Random modulators in every slot, whose values change at the highest rate, by
    /// the smallest step, and all the time.
    Wandering,
    /// One of each kind.
    Full,
}

/// The connections of a track.
#[derive(Clone, Copy, Debug)]
pub(super) enum Wires {
    /// None.
    Empty,
    /// This number from the first slot, to parameters that lie this far apart and
    /// start at this one. Key tracking scales those to parameters of a voice, so they run
    /// for each voice.
    Same(u8, u8, u8),
    /// 16 from the slots to parameters of a voice, scaled by key tracking, and 16 from the
    /// slots and the macros to parameters of the track. Each kind of modulator reaches each
    /// kind of curve.
    Full,
}

/// What the modulation of a track holds.
#[derive(Clone, Copy, Debug)]
pub(super) struct Filling {
    pub(super) slots: Slots,
    pub(super) wires: Wires,
    pub(super) has_lanes: bool,
}

/// All slots, connections, targets, and lanes.
pub(super) const FULL: Filling = Filling {
    slots: Slots::Full,
    wires: Wires::Full,
    has_lanes: true,
};

/// Applies a change that the patch accepts, which the tests confirm.
fn apply(track: &mut TrackModulation, change: PatchChange) {
    let result = track.apply(black_box(&change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
}

pub(super) fn set_seed(track: &mut TrackModulation, number: u8) {
    let seed = PatchChange::Seed {
        project: black_box(0x0bad_5eed),
        track: number,
    };
    apply(track, seed);
}

/// Fills a track that holds nothing but its seed.
pub(super) fn set_up(track: &mut TrackModulation, filling: Filling) {
    const KINDS: [ModulatorKind; 4] = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Random,
    ];
    apply(track, PatchChange::Module(Place::Instrument, Some(&SOUND)));
    apply(track, PatchChange::Module(Place::Channel, Some(&CHANNEL)));
    for slot in SlotIndex::all() {
        let number = slot.number();
        let modulator = match filling.slots {
            Slots::Same(kind, count) if number < count => Modulator::new(kind),
            Slots::Empty | Slots::Same(..) => continue,
            Slots::Wandering => Modulator::new(ModulatorKind::Random),
            Slots::Full => Modulator::new(KINDS[usize::from(number % 4)]),
        };
        apply(track, PatchChange::Slot(slot, Some(modulator)));
        if matches!(filling.slots, Slots::Wandering) {
            for parameter in modulator.kind().descriptor().parameters() {
                let value = match parameter.number() {
                    random::RATE | random::SMOOTHNESS => Norm::ONE,
                    random::STEP => Norm::ZERO,
                    _ => continue,
                };
                let place = Place::Slot(slot);
                if let Some(parameter) = track.patch().parameter(place, parameter.number()) {
                    apply(track, PatchChange::Base(parameter, value));
                }
            }
        }
    }
    for place in ConnectionIndex::all() {
        let number = place.number();
        let mixed = (number + number / 4) % 4;
        let (source, target) = match filling.wires {
            Wires::Same(count, first, distance) if number < count => {
                (slot(0), first + number * distance)
            }
            Wires::Empty | Wires::Same(..) => continue,
            Wires::Full if number < 16 => (slot(mixed), VOICE_PARAMETERS + number),
            Wires::Full if number < 28 => (slot(mixed), number - 16),
            Wires::Full => {
                let source = MacroIndex::new(number % 4).map_or(Source::NoteLevel, Source::Macro);
                (source, number - 16)
            }
        };
        connect(track, place, source, target);
    }
    if filling.has_lanes {
        start_clip(track, 0, SongPosition::START);
    }
}

fn slot(number: u8) -> Source {
    SlotIndex::new(number).map_or(Source::NoteLevel, Source::Slot)
}

fn connect(track: &mut TrackModulation, place: ConnectionIndex, source: Source, target: u8) {
    if let (Some(target), Ok(amount)) = (
        track.patch().parameter(Place::Instrument, target),
        Amount::new(black_box(3000)),
    ) {
        let connection = Connection::new(source, target, amount);
        let connection = if track.patch().scope(target) == Scope::Voice {
            connection.scaled_by(black_box(Source::KeyTracking))
        } else {
            connection
        };
        apply(track, PatchChange::Connection(place, Some(connection)));
    }
}

/// Removes a connection and makes it again, so the next tick prepares every
/// target.
pub(super) fn change_patch(track: &mut TrackModulation) {
    if let Some(place) = ConnectionIndex::all().last() {
        let connection = track.patch().connection(place);
        apply(track, PatchChange::Connection(place, None));
        apply(track, PatchChange::Connection(place, connection));
    }
}

/// Starts one of two clips, which move 8 parameters each and none in common.
pub(super) fn start_clip(track: &mut TrackModulation, clip: usize, position: SongPosition) {
    for lane in LaneIndex::all() {
        apply(track, PatchChange::Lane(lane, None));
    }
    let first = CLIPS[clip % CLIPS.len()];
    for lane in LaneIndex::all() {
        let number = first + lane.number();
        if let Some(parameter) = track.patch().parameter(Place::Instrument, number) {
            apply(track, PatchChange::Lane(lane, Some(Lane::new(parameter))));
            let (from, to) = (black_box(Norm::ZERO), black_box(Norm::ONE));
            let segment = Segment::new(from, to, Interpolation::Smooth, 0, 1 << 20);
            track.set_segment(lane, Some(segment));
        }
    }
    track.start_clip(position);
}

/// Starts a note in each of the first `voices` voices.
pub(super) fn start_notes(track: &mut TrackModulation, voices: usize, position: SongPosition) {
    track.set_position(position);
    for voice in VoiceIndex::all().take(voices) {
        let number = voice.number();
        let pitch = black_box(48.0) + 3.0 * f32::from(number);
        let level = Norm::saturating(black_box(26_000));
        track.note_on(voice, &NoteValues::new(number.into(), pitch, level));
    }
}
