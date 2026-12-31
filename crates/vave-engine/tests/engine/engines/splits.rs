use std::thread;

use vave_dsp::TICK_FRAMES;
use vave_engine::{
    Division, Engine, KIT, ReverbPlace, SAMPLER, SYNTHESIZER, StereoBlock, Track,
    mixer::{Echoes, MixerChange, Performance},
};
use vave_mod::{Norm, PatchChange, Place, SlotIndex};
use vave_seq::{ClipIndex, Command, Launch, TRACKS};

use crate::{
    random::Random,
    song::{BLOCK, Effects, Material, Stage, bits, random_song, render, track},
};

fn block_bits(block: &StereoBlock) -> Vec<u32> {
    bits(block.left().iter().chain(block.right()))
}

/// Does in some blocks what a performer does: a throw, a solo, another clip, and
/// another sound.
fn perform(stage: &mut Stage<'_>, performance: &mut Performance, block: usize) {
    match block % 97 {
        10 => *performance = performance.with_delay_throw(track(0), true),
        20 => *performance = performance.with_reverb_throw(track(2), true),
        40 => *performance = performance.with_solo(track(1), true),
        44 => *performance = Performance::NONE,
        60 => {
            let clip = ClipIndex::new(1).unwrap();
            let launch = Command::Launch(track(block % TRACKS), Launch::Start(clip));
            stage.sequencer.command(launch);
        }
        number @ (12 | 13 | 70 | 71) => stage.load(number % TRACKS),
        _ => {}
    }
}

/// Renders random songs once in the usual way and once with `render_split`, which gets the
/// number of the block, and compares every block.
fn compare(
    blocks: usize,
    render_split: impl Fn(usize, &mut Engine, &Stage<'_>, &mut Effects, &Performance) -> StereoBlock,
) {
    let mut material = Material::new();
    let material = material.lend();
    for seed in 1..=2 {
        let (mut stage, mut other) = (random_song(&material, seed), random_song(&material, seed));
        let mut engines = [Box::new(Engine::new()), Box::new(Engine::new())];
        let [engine, split_engine] = &mut engines;
        let (mut effects, mut split_effects) = (Effects::new(), Effects::new());
        let mut performance = Performance::NONE;
        let mut is_heard = false;
        for block in 0..blocks {
            perform(&mut stage, &mut performance, block);
            perform(&mut other, &mut performance, block);
            let expected = render(engine, &mut stage, &mut effects, &performance);
            other.next_block();
            let sound = render_split(
                block,
                split_engine,
                &other,
                &mut split_effects,
                &performance,
            );
            other.finish_block();
            assert!(
                block_bits(&sound) == block_bits(&expected),
                "block {block} with the seed {seed}"
            );
            is_heard |= expected.left().iter().any(|sample| sample.abs() > 0.01);
        }
        assert!(is_heard);
    }
}

/// Returns the order with a number below 24.
fn order(mut number: usize) -> [usize; TRACKS] {
    let mut rest: Vec<usize> = (0..TRACKS).collect();
    [4, 3, 2, 1].map(|count| {
        let choice = rest.remove(number % count);
        number /= count;
        choice
    })
}

#[test]
fn every_order_of_the_tracks_and_the_reverb_gives_the_same_bits() {
    let mut orders: Vec<_> = (0..24).map(order).collect();
    orders.sort_unstable();
    orders.dedup();
    assert_eq!(orders.len(), 24);
    compare(24 * 5 * 5, |block, engine, stage, effects, performance| {
        let (tracks, mixer) = engine.split();
        let (delay_line, reverb_line) = effects.split();
        for (place, number) in order(block / 5 % 24).into_iter().enumerate() {
            if place == block % 5 {
                mixer.reverb_work(reverb_line).run();
            }
            tracks[number].render(&stage.input(number));
        }
        if block % 5 == TRACKS {
            mixer.reverb_work(reverb_line).run();
        }
        let audio = tracks.each_ref().map(Track::audio);
        let (events, echoes) = (&stage.events, Echoes::Rendered);
        let mut output = StereoBlock::SILENT;
        mixer.finish(audio, performance, events, delay_line, echoes, &mut output);
        output
    });
}

/// Each block uses another one of the 48 divisions, and copies what goes from one thread to the
/// other. After all of them, they follow in another order, so each place of the reverb comes
/// after each other one.
#[test]
fn every_division_between_two_cores_gives_the_same_bits() {
    let count = usize::from(Division::COUNT);
    compare(count * 10, |block, engine, stage, effects, performance| {
        let number = block * [1, 17][block / count % 2] % count;
        let division = Division::from_number(u8::try_from(number).unwrap()).unwrap();
        let (tracks, mixer) = engine.split();
        let inputs: Vec<_> = (0..TRACKS).map(|number| stage.input(number)).collect();
        let (mut here, mut there) = (Vec::new(), Vec::new());
        let sounds = tracks.iter_mut().zip(&inputs).zip(division.are_second());
        for (number, ((sound, input), is_second)) in sounds.enumerate() {
            if is_second {
                there.push((number, sound, input));
            } else {
                here.push((number, sound, input));
            }
        }
        let run = |tracks: Vec<(usize, &mut Track, &_)>| {
            let audio = tracks.into_iter().map(|(number, track, input)| {
                track.render(input);
                (number, track.audio().clone())
            });
            audio.collect::<Vec<_>>()
        };
        let mut lines = effects.lines();
        let (mut sum, mut reverb) = mixer.works(&mut lines);
        let place = division.reverb();
        let mut audio = thread::scope(|scope| {
            let other = scope.spawn(|| {
                let audio = run(there);
                if place == ReverbPlace::Second {
                    reverb.run();
                }
                audio
            });
            let mut audio = run(here);
            audio.extend(other.join().unwrap());
            audio
        });
        if place == ReverbPlace::First {
            reverb.run();
        }
        audio.sort_by_key(|(number, _)| *number);
        let audio = core::array::from_fn(|number| &audio[number].1);
        thread::scope(|scope| {
            if place == ReverbPlace::SecondBesideSum {
                scope.spawn(|| reverb.run());
            }
            sum.run(audio, performance, &stage.events);
        });
        let mut output = StereoBlock::SILENT;
        mixer.end(&stage.events, Echoes::Rendered, &mut output);
        output
    });
}

/// Plays random notes on four tracks from `shift` frames after the start, and returns the
/// mix from there.
///
/// It leaves out what moves with the time since the start and not with the notes: the echoes
/// of the reverb, and the modulators.
fn play(material: &mut Material, seed: u32, shift: usize) -> Vec<u32> {
    let material = material.lend();
    let mut random = Random::new(seed);
    let mut stage = Stage::new(&material);
    for (number, module) in [&KIT, &SAMPLER, &SYNTHESIZER, &SYNTHESIZER]
        .into_iter()
        .enumerate()
    {
        stage.randomize(&mut random, number, module);
        for send in [6, 7] {
            stage.set(number, Place::Channel, send, Norm::saturating(25_000));
        }
        for slot in SlotIndex::all() {
            stage.change(number, PatchChange::Slot(slot, None));
        }
        stage.load(number);
    }
    let mut frame = 40 * BLOCK + shift;
    let mut presses = Vec::new();
    for key in 0..40 {
        frame += usize::try_from(random.below(500)).unwrap();
        let number = usize::from(random.byte_below(4));
        let note = if number < 2 {
            random.byte_below(8)
        } else {
            30 + random.byte_below(50)
        };
        presses.push((number, frame, key, (note, 1 + random.byte_below(128))));
    }
    let (mut engine, mut effects) = (Box::new(Engine::new()), Effects::new());
    let no_reverb = MixerChange::new(5, Norm::ZERO);
    engine.split().1.apply(no_reverb).unwrap();
    engine
        .split()
        .1
        .apply(MixerChange::new(3, Norm::ZERO))
        .unwrap();
    let mut sound = Vec::new();
    for block in 0..200 {
        for (number, frame, key, note) in presses.iter().copied() {
            if frame / BLOCK + 1 == block {
                stage.press(number, frame, key, note);
            }
        }
        let output = render(&mut engine, &mut stage, &mut effects, &Performance::NONE);
        for (left, right) in output.left().iter().zip(output.right()) {
            sound.extend([left.to_bits(), right.to_bits()]);
        }
    }
    sound[2 * (40 * BLOCK + shift)..][..2 * 150 * BLOCK].to_vec()
}

#[test]
fn a_mix_gives_the_same_bits_wherever_the_calls_divide_it() {
    let mut material = Material::new();
    for seed in 1..=3 {
        let expected = play(&mut material, seed, 0);
        assert!(
            expected
                .iter()
                .any(|bits| f32::from_bits(*bits).abs() > 0.01)
        );
        for ticks in 1..=5 {
            let shift = ticks * usize::from(TICK_FRAMES);
            let sound = play(&mut material, seed, shift);
            assert!(
                sound == expected,
                "{ticks} ticks later with the seed {seed}"
            );
        }
    }
}
