use vave_engine::{
    CHANNEL, DISTORTION, FILTER, Fault, KIT, PATCH_CHANGES, SAMPLER, SHOWN_PARAMETERS, SYNTHESIZER,
    Track, TrackInput,
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, InsertIndex, Modulator, ModulatorKind, Norm, PatchChange,
    Place, Scope, SlotIndex, Source,
};
use vave_seq::{BlockOutput, Frames, NoteSource};

use crate::song::{BLOCK, Material, Stage, bits, track};

const LEVEL: u8 = 4;

/// The blocks in which an old instrument fades out.
const FADE: usize = 2;

fn render(stage: &mut Stage<'_>, track: &mut Track, blocks: usize) -> [Vec<f32>; 2] {
    let mut sound = [Vec::new(), Vec::new()];
    for _ in 0..blocks {
        stage.next_block();
        track.render(&stage.input(0));
        stage.finish_block();
        for (sound, channel) in sound.iter_mut().zip(track.audio().channels()) {
            sound.extend(channel);
        }
    }
    sound
}

fn is_silent(sound: &[Vec<f32>; 2]) -> bool {
    sound.iter().flatten().all(|sample| *sample == 0.0)
}

#[test]
fn single_changes_and_a_whole_patch_give_the_same_track() {
    let mut material = Material::new();
    let material = material.lend();
    let insert = Place::Insert(InsertIndex::new(1).unwrap());
    let sound = |is_loaded: bool| {
        let mut stage = Stage::new(&material);
        stage.change(
            0,
            PatchChange::Module(Place::Instrument, Some(&SYNTHESIZER)),
        );
        stage.change(0, PatchChange::Module(insert, Some(&FILTER)));
        stage.change(0, PatchChange::Module(Place::Channel, Some(&CHANNEL)));
        stage.set(0, insert, 2, Norm::HALF);
        stage.set(0, Place::Channel, LEVEL, Norm::saturating(31_000));
        stage.set(0, Place::Channel, 6, Norm::HALF);
        if is_loaded {
            stage.load(0);
        }
        stage.press(0, 5, 0, (40, 100));
        let mut track = Track::new();
        let sound = render(&mut stage, &mut track, 40);
        assert_eq!(track.report().count(Fault::RefusedChange), 0);
        assert!(!is_silent(&sound));
        sound.map(|channel| bits(&channel))
    };
    assert_eq!(sound(true), sound(false));
}

#[test]
fn a_loaded_level_is_reached_from_the_one_before() {
    let mut material = Material::new();
    let material = material.lend();
    let play = |before: Norm| {
        let mut stage = Stage::new(&material);
        stage.equip(0, &SYNTHESIZER);
        stage.set(0, Place::Channel, LEVEL, before);
        stage.load(0);
        let mut track = Track::new();
        render(&mut stage, &mut track, 5);
        stage.set(0, Place::Channel, LEVEL, Norm::ONE);
        stage.load(0);
        stage.press(0, 4 * BLOCK, 0, (90, 128));
        render(&mut stage, &mut track, 1)[0].clone()
    };
    let (rising, steady) = (play(Norm::ZERO), play(Norm::ONE));
    assert!(steady[1..].iter().any(|sample| sample.abs() > 0.01));
    for (frame, (rising, steady)) in (1_u8..).zip(rising.iter().zip(&steady)) {
        let gain = f32::from(frame) / 128.0;
        assert!((rising - gain * steady).abs() < 1e-6, "frame {frame}");
    }
}

#[test]
fn a_change_is_heard_in_its_block() {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    stage.equip(0, &SYNTHESIZER);
    stage.press(0, 0, 0, (40, 128));
    let mut track = Track::new();
    render(&mut stage, &mut track, 20);
    stage.set(0, Place::Channel, LEVEL, Norm::ZERO);
    let sound = render(&mut stage, &mut track, 1);
    let has_sound = |samples: &[f32]| samples.iter().any(|sample| *sample != 0.0);
    assert!(sound[0][0] != 0.0, "the level moves over the block");
    assert!(has_sound(&sound[0][96..127]), "it moves in the last tick");
    assert!(sound.iter().all(|channel| channel[127] == 0.0));
    assert!(is_silent(&render(&mut stage, &mut track, 1)));
}

#[test]
fn a_track_takes_only_so_many_changes_in_a_block() {
    let mut patch = vave_mod::Patch::new();
    patch
        .apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))
        .unwrap();
    let level = patch.parameter(Place::Channel, LEVEL).unwrap();
    let pan = patch.parameter(Place::Channel, 5).unwrap();
    let mut changes = vec![PatchChange::Base(level, Norm::ZERO); PATCH_CHANGES - 1];
    changes.push(PatchChange::Base(level, Norm::ONE));
    let events = BlockOutput::new();
    let shown = [level, pan];
    let input = TrackInput::new(track(0), &events, &patch, &[]).with_shown(&shown);

    let mut track = Track::new();
    track.render(&input.with_load());
    track.render(&input.with_changes(&changes));
    assert_eq!(track.report().count(Fault::RefusedChange), 0);
    assert_eq!(track.report().shown(), [1.0, 0.0]);

    changes.push(PatchChange::Base(level, Norm::ZERO));
    changes.push(PatchChange::Base(pan, Norm::ONE));
    track.render(&input.with_changes(&changes));
    assert_eq!(track.report().count(Fault::RefusedChange), 1);
    assert_eq!(track.report().shown(), [1.0, 0.0]);
}

#[test]
fn a_track_that_takes_the_whole_patch_leaves_out_the_changes_of_the_block() {
    let mut patch = vave_mod::Patch::new();
    patch
        .apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))
        .unwrap();
    let level = patch.parameter(Place::Channel, LEVEL).unwrap();
    patch.apply(&PatchChange::Base(level, Norm::ONE)).unwrap();
    let changes = vec![PatchChange::Base(level, Norm::ZERO); PATCH_CHANGES + 1];
    let (events, shown) = (BlockOutput::new(), [level]);
    let input = TrackInput::new(track(0), &events, &patch, &[])
        .with_shown(&shown)
        .with_changes(&changes);

    let mut track = Track::new();
    track.render(&input.with_load());
    assert_eq!(track.report().count(Fault::RefusedChange), 0);
    assert_eq!(track.report().shown(), [1.0]);
    track.render(&input);
    assert_eq!(track.report().count(Fault::RefusedChange), 1);
    assert_eq!(track.report().shown(), [0.0]);
}

#[test]
fn a_track_shows_the_values_at_the_end_of_the_block() {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    stage.equip(0, &KIT);
    stage.load(0);
    let parameters: Vec<_> = stage.patches[0]
        .parameters(Place::Channel)
        .map(|(_, parameter)| parameter)
        .collect();
    let count = SHOWN_PARAMETERS + 1;
    let parameters: Vec<_> = parameters.into_iter().cycle().take(count).collect();
    stage.next_block();
    let mut track = Track::new();
    track.render(&stage.input(0).with_shown(&parameters));
    let channel = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    let expected: Vec<f32> = channel.into_iter().cycle().take(SHOWN_PARAMETERS).collect();
    assert_eq!(track.report().shown(), expected);
    track.render(&stage.input(0));
    assert_eq!(track.report().shown(), []);
}

#[test]
fn a_track_shows_the_value_of_the_newest_voice() {
    const CUTOFF: u8 = 8;
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    stage.equip(0, &SYNTHESIZER);
    stage.set(0, Place::Instrument, CUTOFF, Norm::ZERO);
    let slot = SlotIndex::all().next().unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope, Scope::Voice);
    stage.change(0, PatchChange::Slot(slot, Some(envelope)));
    let cutoff = stage.patches[0]
        .parameter(Place::Instrument, CUTOFF)
        .unwrap();
    let connection = Connection::new(Source::Slot(slot), cutoff, Amount::ONE);
    let place = ConnectionIndex::all().next().unwrap();
    stage.change(0, PatchChange::Connection(place, Some(connection)));
    let mut track = Track::new();
    let mut shown = |stage: &mut Stage<'_>| {
        stage.next_block();
        track.render(&stage.input(0).with_shown(&[cutoff]));
        stage.finish_block();
        track.report().shown()[0]
    };
    let silent = shown(&mut stage);
    stage.press(0, BLOCK, 0, (40, 128));
    let highest = (0..20).map(|_| shown(&mut stage)).fold(0.0, f32::max);
    assert!(highest > 8.0 * silent, "{highest} after {silent}");
}

#[test]
fn a_new_instrument_ends_what_the_notes_of_the_old_one_move() {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    stage.equip(0, &SYNTHESIZER);
    let slot = SlotIndex::all().next().unwrap();
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Voice);
    stage.change(0, PatchChange::Slot(slot, Some(lfo)));
    let connect = |stage: &mut Stage<'_>| {
        let pan = stage.patches[0].parameter(Place::Channel, 5).unwrap();
        let connection = Connection::new(Source::Slot(slot), pan, Amount::new(9_000).unwrap());
        let place = ConnectionIndex::all().next().unwrap();
        stage.change(0, PatchChange::Connection(place, Some(connection)));
        pan
    };
    let pan = connect(&mut stage);
    let mut track = Track::new();
    stage.press(0, 0, 0, (40, 128));
    let mut pans = |stage: &mut Stage<'_>, pan, blocks| {
        let values = (0..blocks).map(|_| {
            stage.next_block();
            track.render(&stage.input(0).with_shown(&[pan]));
            stage.finish_block();
            track.report().shown()[0].to_bits()
        });
        let mut values: Vec<_> = values.collect();
        values.dedup();
        values.len()
    };
    assert!(pans(&mut stage, pan, 20) > 10);
    stage.change(0, PatchChange::Module(Place::Instrument, Some(&KIT)));
    let pan = connect(&mut stage);
    pans(&mut stage, pan, FADE);
    assert_eq!(pans(&mut stage, pan, 20), 1);
}

#[test]
fn a_new_instrument_plays_and_the_old_one_is_gone() {
    let mut material = Material::new();
    let material = material.lend();
    for (first, second) in [
        (&SYNTHESIZER, &KIT),
        (&KIT, &SAMPLER),
        (&SAMPLER, &SYNTHESIZER),
    ] {
        let mut stage = Stage::new(&material);
        stage.equip(0, first);
        stage.load(0);
        let mut track = Track::new();
        stage.press(0, 0, 0, (2, 128));
        assert!(!is_silent(&render(&mut stage, &mut track, 6)));

        stage.equip(0, second);
        stage.load(0);
        let end = Frames::new(6 * 128);
        stage.sequencer.note_off(NoteSource::Key(0), end).unwrap();
        render(&mut stage, &mut track, FADE);
        assert!(is_silent(&render(&mut stage, &mut track, 6 - FADE)));
        stage.press(0, 12 * BLOCK, 0, (2, 128));
        assert!(!is_silent(&render(&mut stage, &mut track, 6)));
        assert_eq!(track.report().count(Fault::DroppedNote), 0);
    }
}

#[test]
fn a_loaded_patch_ends_the_notes_of_the_same_instrument() {
    let mut material = Material::new();
    let material = material.lend();
    for instrument in [&SYNTHESIZER, &KIT, &SAMPLER] {
        let mut stage = Stage::new(&material);
        stage.equip(0, instrument);
        stage.load(0);
        let mut track = Track::new();
        stage.press(0, 0, 0, (5, 128));
        assert!(!is_silent(&render(&mut stage, &mut track, 6)));
        stage.load(0);
        assert!(!is_silent(&render(&mut stage, &mut track, FADE)));
        assert!(is_silent(&render(&mut stage, &mut track, 20)));
    }
}

#[test]
fn the_same_instrument_set_by_a_single_change_keeps_its_notes() {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    stage.equip(0, &SYNTHESIZER);
    let mut track = Track::new();
    stage.press(0, 0, 0, (40, 128));
    render(&mut stage, &mut track, 20);
    stage.change(
        0,
        PatchChange::Module(Place::Instrument, Some(&SYNTHESIZER)),
    );
    assert!(!is_silent(&render(&mut stage, &mut track, 1)));
}

#[test]
fn the_sound_goes_through_every_insert_in_the_order_of_the_slots() {
    let mut material = Material::new();
    let material = material.lend();
    let play = |modules: [Option<&'static _>; 3]| {
        let mut stage = Stage::new(&material);
        stage.equip(0, &SYNTHESIZER);
        for (index, module) in InsertIndex::all().zip(modules) {
            stage.change(0, PatchChange::Module(Place::Insert(index), module));
            if module.is_some() {
                let value = if module == Some(&FILTER) {
                    12_000
                } else {
                    32_768
                };
                stage.set(0, Place::Insert(index), 2, Norm::saturating(value));
            }
        }
        stage.press(0, 0, 0, (33, 128));
        let mut track = Track::new();
        bits(&render(&mut stage, &mut track, 30)[0])
    };
    let (filter, distortion) = (Some(&FILTER), Some(&DISTORTION));
    let sounds = [
        play([None, None, None]),
        play([filter, None, None]),
        play([distortion, None, None]),
        play([filter, distortion, None]),
        play([distortion, filter, None]),
        play([distortion, filter, distortion]),
    ];
    for (place, sound) in sounds.iter().enumerate() {
        assert!(!sounds[..place].contains(sound), "{place}");
    }
    assert_eq!(play([None, filter, None]), sounds[1]);
    assert_eq!(play([None, None, filter]), sounds[1]);
}

/// The first distortion is silent and the second one is not.
#[test]
fn a_new_insert_of_the_same_kind_fades_in_and_a_new_level_does_not() {
    let mut material = Material::new();
    let material = material.lend();
    let place = Place::Insert(InsertIndex::all().next().unwrap());
    let module = PatchChange::Module(place, Some(&DISTORTION));
    let play = |level_before: Norm, is_new: bool| {
        let mut stage = Stage::new(&material);
        stage.equip(0, &SYNTHESIZER);
        stage.change(0, module);
        stage.set(0, place, 6, level_before);
        stage.press(0, 0, 0, (80, 128));
        let mut track = Track::new();
        render(&mut stage, &mut track, 20);
        if is_new {
            stage.change(0, module);
        }
        stage.set(0, place, 6, Norm::ONE);
        render(&mut stage, &mut track, 3)[0].clone()
    };
    let energy = |sound: &[f32]| sound.iter().map(|sample| sample * sample).sum::<f32>();
    for is_new in [true, false] {
        let (changed, steady) = (play(Norm::ZERO, is_new), play(Norm::ONE, is_new));
        let [early, late] = [32..64, 2 * BLOCK..3 * BLOCK]
            .map(|frames| energy(&changed[frames.clone()]) / energy(&steady[frames]));
        println!("new {is_new}: {early} and {late}");
        assert_eq!(early < 0.1, is_new, "{early}");
        assert!((late - 1.0).abs() < 1e-3, "{late}");
    }
}
