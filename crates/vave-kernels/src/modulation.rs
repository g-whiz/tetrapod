use core::hint::black_box;

use vave_mod::{
    Amount, Connection, ConnectionIndex, Interpolation, Lane, LaneIndex, LaneMode, Modulator,
    ModulatorKind, Norm, NoteValues, ParameterIndex, PatchChange, Place, Scope, Segment, SlotIndex,
    SongPosition, Source, StepIndex, TrackModulation, VoiceIndex,
};

use crate::{bits, random::Random};

const TICKS: u32 = 300;

const SLOTS: [(ModulatorKind, Scope); 8] = [
    (ModulatorKind::Lfo, Scope::Voice),
    (ModulatorKind::Envelope, Scope::Voice),
    (ModulatorKind::Steps, Scope::Track),
    (ModulatorKind::Random, Scope::Voice),
    (ModulatorKind::Lfo, Scope::Track),
    (ModulatorKind::Envelope, Scope::Track),
    (ModulatorKind::Random, Scope::Track),
    (ModulatorKind::Steps, Scope::Voice),
];

fn norm(random: &mut Random) -> Norm {
    let [low, high, ..] = random.word().to_le_bytes();
    Norm::saturating(u16::from_le_bytes([low, high & 0x7f]))
}

fn amount(random: &mut Random) -> Amount {
    let [low, high, ..] = random.word().to_le_bytes();
    Amount::new(i16::from_le_bytes([low, high]) / 2).unwrap_or_default()
}

fn index(random: &mut Random, limit: u8) -> u8 {
    let [.., last] = random.word().to_le_bytes();
    last % limit
}

fn target(track: &TrackModulation, slot: u8, random: &mut Random) -> Option<ParameterIndex> {
    let slot = SlotIndex::new(slot).ok()?;
    track.patch().parameter(Place::Slot(slot), index(random, 7))
}

/// Sets up every modulator, and connections and lanes to random parameters. The
/// patch refuses some of them, on the device the same ones as on the host.
fn set_up(track: &mut TrackModulation, random: &mut Random, emit: &mut dyn FnMut(u32)) {
    let mut apply = |track: &mut TrackModulation, change| {
        emit(u32::from(track.apply(&change).is_ok()));
    };
    apply(track, PatchChange::Seed(black_box(0x1234_5678)));
    for (slot, (kind, scope)) in SlotIndex::all().zip(SLOTS) {
        let modulator = Modulator::new(kind, scope);
        apply(track, PatchChange::Slot(slot, Some(modulator)));
        for number in 0..7 {
            if let Some(parameter) = track.patch().parameter(Place::Slot(slot), number) {
                apply(track, PatchChange::Base(parameter, norm(random)));
            }
        }
        for step in StepIndex::all() {
            apply(track, PatchChange::Step(slot, step, amount(random)));
        }
    }
    for place in ConnectionIndex::all() {
        let slot = 1 + index(random, 7);
        let source = match index(random, 8) {
            0 => Source::NoteLevel,
            1 => Source::KeyTracking,
            2 => Source::NoteRandom,
            _ => SlotIndex::new(index(random, slot)).map_or(Source::NoteLevel, Source::Slot),
        };
        if let Some(target) = target(track, slot, random) {
            let connection = Connection::new(source, target, amount(random));
            let connection = if index(random, 2) == 0 {
                connection.scaled_by(Source::NoteLevel)
            } else {
                connection
            };
            apply(track, PatchChange::Connection(place, Some(connection)));
        }
    }
    for lane in LaneIndex::all() {
        let slot = index(random, 8);
        if let Some(target) = target(track, slot, random) {
            let mode = if index(random, 2) == 0 {
                LaneMode::Replace
            } else {
                LaneMode::Add
            };
            apply(
                track,
                PatchChange::Lane(lane, Some(Lane::new(target, mode))),
            );
            let interpolation = if index(random, 2) == 0 {
                Interpolation::Linear
            } else {
                Interpolation::Smooth
            };
            let (from, to) = (norm(random), norm(random));
            let segment = Segment::new(from, to, interpolation, random.word() >> 1, 1 << 23);
            track.set_segment(lane, Some(segment));
        }
    }
}

/// A constant needs no temporary copies of its parts, which would not fit on the
/// stack of a device image, 8 KiB, beside the track.
const EMPTY: TrackModulation = TrackModulation::new();

#[inline(never)]
pub(crate) fn track(emit: &mut dyn FnMut(u32)) {
    let mut random = Random::new();
    let mut track = EMPTY;
    set_up(&mut track, &mut random, emit);
    let mut position = SongPosition::new(black_box(3), 1 << 31);
    for tick in 0..TICKS {
        if let Some(voice) = VoiceIndex::all().nth(usize::from(index(&mut random, 64))) {
            let pitch = 60.0 + 60.0 * random.sample();
            track.note_on(voice, &NoteValues::new(tick, pitch, norm(&mut random)));
        }
        if let Some(voice) = VoiceIndex::all().nth(usize::from(index(&mut random, 64))) {
            track.note_off(voice);
        }
        position = position.advanced(6_000_000);
        track.tick(position);
        let mut digest = 0x811c_9dc5_u32;
        for parameter in ParameterIndex::all().take(64) {
            digest = (digest ^ bits(track.track_value(parameter)))
                .wrapping_mul(0x0100_0193)
                .rotate_left(5);
            for voice in VoiceIndex::all() {
                digest = (digest ^ bits(track.voice_value(parameter, voice)))
                    .wrapping_mul(0x0100_0193)
                    .rotate_left(5);
            }
        }
        emit(digest);
    }
}
