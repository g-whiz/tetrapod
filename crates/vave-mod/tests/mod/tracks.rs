use vave_mod::{
    Amount, Connection, Interpolation, LaneMode, ModulatorKind, Norm, NoteValues, Patch,
    PatchChange, Place, Scope, Segment, SlotIndex, SongPosition, Source, StepIndex, VOICES,
};

use crate::{
    random::Random,
    setup::{
        ENGINE, FIRST_VOICE_PARAMETER, LEVEL, PAN, Track, assert_close, lane_index, macro_source,
        slot, voice_index,
    },
};

const KINDS: [ModulatorKind; 4] = [
    ModulatorKind::Lfo,
    ModulatorKind::Envelope,
    ModulatorKind::Steps,
    ModulatorKind::Random,
];

fn norm(steps: u16) -> Norm {
    Norm::new(steps).unwrap()
}

fn amount(steps: i16) -> Amount {
    Amount::new(steps).unwrap()
}

fn constant(value: Norm) -> Segment {
    Segment::new(value, value, Interpolation::Hold, 0, 0)
}

#[test]
fn a_value_follows_its_base_without_a_tick() {
    let mut track = Track::new();
    let sound = track.instrument(3);
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);
    track.apply(PatchChange::Base(sound, norm(8192)));
    assert_close(track.modulation.track_value(sound), 0.25, 0.0);
}

#[test]
fn a_lane_replaces_or_moves_the_base_value() {
    let mut track = Track::new();
    let [replaced, moved] = [0, 1].map(|number| track.instrument(number));
    for parameter in [replaced, moved] {
        track.apply(PatchChange::Base(parameter, norm(8192)));
    }
    track.automate(0, replaced, LaneMode::Replace);
    track.automate(1, moved, LaneMode::Add);
    track.tick();
    assert_close(track.modulation.track_value(replaced), 0.25, 0.0);

    for lane in 0..2 {
        let segment = Some(constant(norm(24_576)));
        track.modulation.set_segment(lane_index(lane), segment);
    }
    track.tick();
    assert_close(track.modulation.track_value(replaced), 0.75, 1e-6);
    assert_close(track.modulation.track_value(moved), 0.75, 1e-6);

    track.apply(PatchChange::Base(replaced, Norm::ONE));
    track.tick();
    assert_close(track.modulation.track_value(replaced), 0.75, 1e-6);
    track.modulation.set_segment(lane_index(0), None);
    track.apply(PatchChange::Lane(lane_index(1), None));
    track.tick();
    assert_close(track.modulation.track_value(replaced), 1.0, 0.0);
    assert_close(track.modulation.track_value(moved), 0.25, 0.0);
}

#[test]
fn a_lane_on_a_choice_holds_its_value() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    let shape = track.parameter(place, 0);
    track.automate(0, shape, LaneMode::Replace);
    let segment = Segment::new(Norm::ZERO, Norm::ONE, Interpolation::Linear, 0, 1 << 30);
    track.modulation.set_segment(lane_index(0), Some(segment));
    for _ in 0..5 {
        track.tick();
        assert_close(track.modulation.track_value(shape), 0.0, 0.0);
    }
}

#[test]
fn a_segment_without_a_lane_is_ignored() {
    let mut track = Track::new();
    let segment = Some(constant(Norm::ONE));
    track.modulation.set_segment(lane_index(0), segment);
    let sound = track.instrument(0);
    track.automate(0, sound, LaneMode::Replace);
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);

    track.modulation.set_segment(lane_index(0), segment);
    let module = track.modulation.patch().module(Place::Instrument);
    track.apply(PatchChange::Module(Place::Instrument, module));
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);
}

#[test]
fn an_automated_macro_moves_its_targets() {
    let mut track = Track::new();
    let sound = track.instrument(0);
    track.apply(PatchChange::Base(sound, Norm::ZERO));
    track.connect(Connection::new(macro_source(2), sound, Amount::ONE));
    let number = track.parameter(Place::Channel, 2);
    track.apply(PatchChange::Base(number, norm(8192)));
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.25, 1e-6);
    track.automate(0, number, LaneMode::Replace);
    let segment = Some(constant(norm(24_576)));
    track.modulation.set_segment(lane_index(0), segment);
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.75, 1e-6);
}

#[test]
fn the_values_of_a_note_need_no_connection() {
    let mut track = Track::new();
    let [level, pan, engine] = [LEVEL, PAN, ENGINE].map(|number| track.instrument(number));
    track.apply(PatchChange::Base(level, Norm::ONE));
    let quiet = NoteValues::new(0, 60.0, norm(8192))
        .with_pan(amount(-4096))
        .with_engine_value(amount(8192));
    track.modulation.note_on(voice_index(0), &quiet);
    track.note_on(1, 1);
    track.tick();
    let value = |parameter, voice| track.modulation.voice_value(parameter, voice_index(voice));
    assert_close(value(level, 0), 0.25, 1e-6);
    assert_close(value(pan, 0), 0.25, 1e-6);
    assert_close(value(engine, 0), 1.0, 1e-6);
    assert_close(value(level, 1), 1.0, 1e-6);
    assert_close(value(pan, 1), 0.5, 1e-6);
    assert_close(value(engine, 1), 0.5, 1e-6);
}

#[test]
fn a_target_of_the_track_follows_the_last_voice_and_keeps_its_value() {
    let mut track = Track::new();
    let level = track.probe(Source::NoteLevel, 0);
    let place = track.set_slot(0, ModulatorKind::Envelope, Scope::Voice);
    track.set(place, 0, Norm::ZERO);
    track.set(place, 3, Norm::ONE);
    let output = track.probe(slot(0), 1);
    for (voice, steps) in [(3, 32_768), (1, 16_384)] {
        let note = NoteValues::new(0, 60.0, norm(steps));
        track.modulation.note_on(voice_index(voice), &note);
        track.tick();
        assert_close(track.track_probe(level), norm(steps).to_f32(), 1e-6);
        assert_close(track.track_probe(output), 1.0, 1e-6);
    }
    track.modulation.end_voice(voice_index(1));
    track.modulation.note_off(voice_index(3));
    track.run(2.0);
    assert_close(track.track_probe(level), 0.5, 1e-6);
    assert_close(track.track_probe(output), 1.0, 1e-6);
}

#[test]
fn a_slot_reads_lower_slots_in_the_same_tick() {
    let mut track = Track::new();
    let steps = track.set_slot(0, ModulatorKind::Steps, Scope::Track);
    let change = |value| {
        let step = StepIndex::new(0).unwrap();
        PatchChange::Step(SlotIndex::new(0).unwrap(), step, value)
    };
    track.apply(change(Amount::ONE));
    track.set(steps, 0, Norm::ZERO);
    let envelope = track.set_slot(1, ModulatorKind::Envelope, Scope::Voice);
    for number in [0, 2] {
        track.set(envelope, number, Norm::ZERO);
    }
    let sustain = track.parameter(envelope, 3);
    track.connect(Connection::new(slot(0), sustain, Amount::ONE));
    let output = track.probe(slot(1), FIRST_VOICE_PARAMETER);
    track.note_on(0, 0);
    track.tick();
    assert_close(track.voice_probe(output, 0), 1.0, 1e-6);
    track.apply(change(amount(-8192)));
    track.tick();
    assert_close(track.voice_probe(output, 0), 0.0, 1e-6);
}

#[test]
fn every_entry_can_be_in_use_at_once() {
    let mut track = Track::new();
    for number in 0..4 {
        track.set(Place::Channel, number, Norm::ONE);
    }
    let quarter = amount(4096);
    for number in 0..16 {
        let target = track.instrument(number);
        track.connect(Connection::new(macro_source(0), target, quarter));
        let target = track.instrument(FIRST_VOICE_PARAMETER + number);
        track.connect(Connection::new(Source::NoteLevel, target, quarter));
    }
    for lane in 0..8 {
        let target = track.instrument(30 + lane);
        track.automate(lane, target, LaneMode::Replace);
        let segment = Some(constant(norm(24_576)));
        track.modulation.set_segment(lane_index(lane), segment);
    }
    let note = NoteValues::new(0, 60.0, Norm::ONE)
        .with_pan(quarter)
        .with_engine_value(quarter);
    for voice in 0..8 {
        track.modulation.note_on(voice_index(voice), &note);
    }
    track.tick();
    for number in (0..16).chain(30..38) {
        let value = track.modulation.track_value(track.instrument(number));
        assert_close(value, 0.75, 1e-6);
    }
    let moved = (0..16).map(|number| FIRST_VOICE_PARAMETER + number);
    for number in moved.chain([PAN, ENGINE]) {
        for voice in 0..8 {
            let parameter = track.instrument(number);
            let value = track.modulation.voice_value(parameter, voice_index(voice));
            assert_close(value, 0.75, 1e-6);
        }
    }
    let idle = track.instrument(20);
    assert_close(track.modulation.track_value(idle), 0.5, 0.0);
}

/// Fills a track with random modulators, values, connections, and lanes.
fn random_track(random: &mut Random) -> Track {
    let mut track = Track::new();
    track.apply(PatchChange::Seed(random.word()));
    for slot in SlotIndex::all() {
        let index = slot.number();
        let scope = if random.below(2) == 0 && index < 7 {
            Scope::Track
        } else if index < 4 {
            Scope::Voice
        } else {
            Scope::Track
        };
        let place = track.set_slot(index, KINDS[usize::from(random.byte_below(4))], scope);
        for descriptor in place_parameters(track.modulation.patch(), place) {
            track.set(place, descriptor, random.norm());
        }
        for step in StepIndex::all() {
            let change = PatchChange::Step(slot, step, random.amount());
            track.modulation.apply(&change).unwrap_or_default();
        }
    }
    for number in 0..128 {
        track.set(Place::Instrument, number, random.norm());
    }
    for number in 0..4 {
        track.set(Place::Channel, number, random.norm());
    }
    for _ in 0..200 {
        let Some(index) = track.modulation.patch().vacant_connection() else {
            break;
        };
        let source = |random: &mut Random| match random.below(8) {
            0 => macro_source(random.byte_below(4)),
            1 => Source::NoteLevel,
            2 => Source::KeyTracking,
            3 => Source::NoteRandom,
            _ => slot(random.byte_below(8)),
        };
        let place = if random.below(2) == 0 {
            Place::Instrument
        } else {
            Place::Slot(SlotIndex::new(random.byte_below(8)).unwrap())
        };
        let Some(target) = track
            .modulation
            .patch()
            .parameter(place, random.byte_below(128))
        else {
            continue;
        };
        let mut connection = Connection::new(source(random), target, random.amount());
        if random.below(2) == 0 {
            connection = connection.scaled_by(source(random));
        }
        let change = PatchChange::Connection(index, Some(connection));
        track.modulation.apply(&change).unwrap_or_default();
    }
    for lane in 0..8 {
        let mode = if random.below(2) == 0 {
            LaneMode::Replace
        } else {
            LaneMode::Add
        };
        let parameter = track.instrument(lane * 16 + random.byte_below(16));
        track.automate(lane, parameter, mode);
        let segment = Segment::new(
            random.norm(),
            random.norm(),
            Interpolation::Smooth,
            random.word(),
            random.below(1 << 24),
        );
        track
            .modulation
            .set_segment(lane_index(lane), Some(segment));
    }
    track
}

fn place_parameters(patch: &Patch, place: Place) -> Vec<u8> {
    patch
        .module(place)
        .unwrap()
        .parameters()
        .iter()
        .map(vave_mod::Descriptor::number)
        .collect()
}

/// Plays random notes, in which note `n` takes the voice `voices[n % 8]`, and
/// returns the bits of every value by note.
fn play(track: &mut Track, random: &mut Random, voices: [u8; VOICES]) -> Vec<u32> {
    let mut bits = Vec::new();
    for tick in 0..400_u32 {
        if tick % 25 == 0 {
            let count = tick / 25;
            let voice = voice_index(voices[count as usize % VOICES]);
            let note = NoteValues::new(
                count,
                40.0 + f32::from(random.byte_below(50)),
                random.norm(),
            )
            .with_pan(random.amount())
            .with_engine_value(random.amount());
            track.modulation.end_voice(voice);
            track.modulation.note_on(voice, &note);
        }
        if tick % 60 == 59 {
            let voice = voices[usize::from(random.byte_below(VOICES))];
            track.modulation.note_off(voice_index(voice));
        }
        if tick == 200 {
            track.modulation.start_clip();
        }
        track.tick();
        for number in 0..128 {
            let parameter = track.instrument(number);
            bits.push(track.modulation.track_value(parameter).to_bits());
            for voice in voices.into_iter().take(tick as usize / 25 + 1) {
                let value = track.modulation.voice_value(parameter, voice_index(voice));
                assert!((0.0..=1.0).contains(&value), "{value} in tick {tick}");
                bits.push(value.to_bits());
            }
        }
        for index in SlotIndex::all() {
            for number in place_parameters(track.modulation.patch(), Place::Slot(index)) {
                let parameter = track.parameter(Place::Slot(index), number);
                let value = track.modulation.track_value(parameter);
                assert!(value.is_finite(), "{value} in tick {tick}");
            }
        }
    }
    bits
}

#[test]
fn random_patches_give_the_same_bits_for_any_voice_allocation() {
    for seed in 0..12 {
        let run = |voices| {
            let mut random = Random::new(0xbb67_ae85 ^ (seed << 8));
            let mut track = random_track(&mut random);
            play(&mut track, &mut random, voices)
        };
        let first = run([0, 1, 2, 3, 4, 5, 6, 7]);
        assert!(first == run([0, 1, 2, 3, 4, 5, 6, 7]), "seed {seed}");
        assert!(first == run([5, 2, 7, 0, 3, 6, 1, 4]), "seed {seed}");
    }
}

#[test]
fn random_connections_match_a_sum_in_f64() {
    let mut random = Random::new(0xa54f_f53a);
    for _ in 0..200 {
        let mut track = Track::new();
        let macros = [(); 4].map(|()| random.norm());
        for (number, value) in (0..).zip(macros) {
            track.set(Place::Channel, number, value);
        }
        let (level, pitch) = (random.norm(), f32::from(random.byte_below(120)));
        let sources = |index: u8| match index {
            0..4 => (
                macro_source(index),
                f64::from(macros[usize::from(index)].to_f32()),
            ),
            4 => (Source::NoteLevel, f64::from(level.to_f32())),
            _ => (Source::KeyTracking, (f64::from(pitch) - 60.0) / 60.0),
        };
        let parameter = track.instrument(PAN);
        let (base, lane, pan) = (random.norm(), random.norm(), random.amount());
        track.apply(PatchChange::Base(parameter, base));
        track.automate(0, parameter, LaneMode::Add);
        track
            .modulation
            .set_segment(lane_index(0), Some(constant(lane)));
        let mut exact = f64::from(base.to_f32()) + 2.0 * f64::from(lane.to_f32()) - 1.0
            + f64::from(pan.to_f32());
        for number in 0..32 {
            let (source, value) = sources(random.byte_below(if number < 16 { 4 } else { 6 }));
            let (scaling, factor) = sources(random.byte_below(4));
            let amount = random.amount();
            let connection = Connection::new(source, parameter, amount).scaled_by(scaling);
            track.connect(connection);
            exact += f64::from(amount.to_f32()) * value * factor;
        }
        let note = NoteValues::new(0, pitch, level).with_pan(pan);
        track.modulation.note_on(voice_index(2), &note);
        track.modulation.tick(SongPosition::START);
        let value = f64::from(track.modulation.voice_value(parameter, voice_index(2)));
        let error = (value - exact.clamp(0.0, 1.0)).abs();
        assert!(error <= 1e-4, "the error is {error}");
    }
}

#[test]
fn a_connection_ends_with_its_source() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    track.set(place, 0, Norm::ONE);
    let sound = track.probe(slot(0), 0);
    track.tick();
    assert_close(track.modulation.track_value(sound), 1.0, 1e-6);
    track.apply(PatchChange::Slot(SlotIndex::new(0).unwrap(), None));
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);
}
