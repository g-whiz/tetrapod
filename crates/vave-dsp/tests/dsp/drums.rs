use core::f64::consts::TAU;

use vave_dsp::{
    Frequency, TICK_FRAMES,
    drums::{
        Amount, FallTime, Hold, Shift, Sweep,
        clap::{self, Clap, Spacing},
        kick::{self, Kick},
        metal::{self, Loops, Metal, Oscillators},
        presets::{ALL, KICK_808, Preset, SNARE_808, Sound},
        snare::{self, Snare},
    },
    fm::Ratio,
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing_for,
    stability::assert_stays_finite,
};

const TICK: usize = TICK_FRAMES as usize;

/// The longest hit that a preset gives.
const LONGEST: usize = 8 * 44_118;

fn loops() -> Loops {
    let mut loops = Loops::silent();
    loops.fill();
    loops
}

/// One hit of any model, with oscillators of its own.
enum Hit {
    Kick(Kick),
    Snare(Snare),
    Metal(Metal, metal::Kind, Box<Loops>, Oscillators),
    Clap(Clap),
}

impl Hit {
    fn new(sound: Sound, seed: u32) -> Self {
        match sound {
            Sound::Kick(kind, settings) => Self::Kick(Kick::new(kind, seed, settings)),
            Sound::Snare(kind, settings) => Self::Snare(Snare::new(kind, seed, settings)),
            Sound::Clap(kind, settings) => Self::Clap(Clap::new(kind, seed, settings)),
            Sound::Metal(kind, settings) => Self::Metal(
                Metal::new(kind, settings),
                kind,
                Box::new(loops()),
                Oscillators::new(seed),
            ),
            _ => panic!("the sound has no model"),
        }
    }

    fn set(&mut self, sound: Sound) {
        match (self, sound) {
            (Self::Kick(hit), Sound::Kick(_, settings)) => hit.set(settings),
            (Self::Snare(hit), Sound::Snare(_, settings)) => hit.set(settings),
            (Self::Clap(hit), Sound::Clap(_, settings)) => hit.set(settings),
            (Self::Metal(hit, ..), Sound::Metal(_, settings)) => hit.set(settings),
            _ => panic!("the sound belongs to another model"),
        }
    }

    fn render(&mut self, output: &mut [f32]) {
        match self {
            Self::Kick(hit) => hit.render(output),
            Self::Snare(hit) => hit.render(output),
            Self::Clap(hit) => hit.render(output),
            Self::Metal(hit, kind, loops, oscillators) => {
                let (mut pair, mut all) = (vec![0.0; output.len()], vec![0.0; output.len()]);
                oscillators.render(loops, &mut pair, &mut all);
                let squares = if *kind == metal::Kind::Cowbell {
                    pair
                } else {
                    all
                };
                hit.render(&squares, output);
            }
        }
    }

    fn level(&self) -> f32 {
        match self {
            Self::Kick(hit) => hit.level(),
            Self::Snare(hit) => hit.level(),
            Self::Clap(hit) => hit.level(),
            Self::Metal(hit, ..) => hit.level(),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Kick(hit) => hit.is_finished(),
            Self::Snare(hit) => hit.is_finished(),
            Self::Clap(hit) => hit.is_finished(),
            Self::Metal(hit, ..) => hit.is_finished(),
        }
    }
}

fn samples(sound: Sound, seed: u32, count: usize) -> Vec<f32> {
    let mut samples = vec![0.0; count];
    Hit::new(sound, seed).render(&mut samples);
    samples
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak: f32, sample| peak.max(sample.abs()))
}

fn largest_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .fold(0.0, |step: f32, pair| step.max((pair[1] - pair[0]).abs()))
}

/// A sine at full level that neither falls nor sweeps, with no click.
fn steady_kick(hertz: f32) -> kick::Settings {
    kick::Settings {
        level: Amount::MAX,
        frequency: Frequency::new(hertz).unwrap(),
        sweep: Sweep::MIN,
        sweep_time: FallTime::MIN,
        hold: Hold::MAX,
        decay: FallTime::MAX,
        drive: Amount::MIN,
        click: Amount::MIN,
        click_tone: Shift::new(0.0).unwrap(),
        click_noise: Amount::MIN,
        click_decay: FallTime::MIN,
    }
}

fn plain_hat() -> metal::Settings {
    metal::Settings {
        level: Amount::MAX,
        decay: FallTime::MAX,
        second: Amount::MIN,
        second_decay: FallTime::MIN,
        tone: Shift::new(0.0).unwrap(),
        low_cut: Shift::new(0.0).unwrap(),
        bite: Amount::MIN,
    }
}

/// Returns the same model with every setting anywhere in its range.
fn any_settings(random: &mut Random, sound: Sound) -> Sound {
    let mut amount = || Amount::new(random.between(0.0, 1.0)).unwrap();
    let [first, second, third, fourth] = [(); 4].map(|()| amount());
    let mut time = || FallTime::new(random.between(0.0, 8.0)).unwrap();
    let [decay, other_decay, sweep_time] = [(); 3].map(|()| time());
    let mut shift = || Shift::new(random.between(-64.0, 64.0)).unwrap();
    let [tone, low_cut] = [(); 2].map(|()| shift());
    let sweep = Sweep::new(random.between(0.0, 48.0)).unwrap();
    let frequency = Frequency::new(random.between(1.0, 20_000.0)).unwrap();
    match sound {
        Sound::Kick(kind, _) => Sound::Kick(
            kind,
            kick::Settings {
                level: first,
                frequency,
                sweep,
                sweep_time,
                hold: Hold::new(random.between(0.0, 0.25)).unwrap(),
                decay,
                drive: second,
                click: third,
                click_tone: tone,
                click_noise: fourth,
                click_decay: other_decay,
            },
        ),
        Sound::Snare(kind, _) => Sound::Snare(
            kind,
            snare::Settings {
                level: first,
                frequency,
                ratio: Ratio::new(random.between(0.125, 16.0)).unwrap(),
                balance: second,
                sweep,
                sweep_time,
                decay,
                drive: third,
                noise: fourth,
                noise_tone: tone,
                noise_decay: other_decay,
            },
        ),
        Sound::Metal(kind, _) => Sound::Metal(
            kind,
            metal::Settings {
                level: first,
                decay,
                second,
                second_decay: other_decay,
                tone,
                low_cut,
                bite: third,
            },
        ),
        Sound::Clap(kind, _) => Sound::Clap(
            kind,
            clap::Settings {
                level: first,
                spacing: Spacing::new(random.between(0.002, 0.05)).unwrap(),
                decay,
                tail: second,
                tail_decay: other_decay,
                tone,
                low_cut,
            },
        ),
        _ => panic!("the sound has no model"),
    }
}

#[test]
fn every_parameter_keeps_its_range() {
    assert_range(Sweep::new, Sweep::semitones, 0.0, 48.0);
    assert_range(FallTime::new, FallTime::seconds, 0.0, 8.0);
    assert_range(Hold::new, Hold::seconds, 0.0, 0.25);
    assert_range(Amount::new, Amount::value, 0.0, 1.0);
    assert_range(Shift::new, Shift::semitones, -64.0, 64.0);
    assert_range(Spacing::new, Spacing::seconds, 0.002, 0.05);
}

#[test]
fn splitting_a_block_changes_nothing() {
    for Preset { name, sound, .. } in ALL {
        println!("{name}");
        assert_splits_change_nothing_for(200, || {
            let mut hit = Hit::new(*sound, 1);
            move |left, _| hit.render(left)
        });
    }
}

#[test]
fn every_model_stays_finite_while_its_settings_jump() {
    for sound in [0, 1, 2, 3].map(|model| {
        let of_model = |preset: &&Preset| match preset.sound {
            Sound::Kick(..) => model == 0,
            Sound::Snare(..) => model == 1,
            Sound::Metal(metal::Kind::Cymbal, _) => model == 2,
            Sound::Clap(..) => model == 3,
            _ => false,
        };
        ALL.iter().find(of_model).unwrap().sound
    }) {
        let mut hit = Hit::new(sound, 1);
        assert_stays_finite(|random, left, _| {
            if hit.is_finished() {
                hit = Hit::new(any_settings(random, sound), random.word());
            }
            hit.set(any_settings(random, sound));
            hit.render(left);
            assert!(peak(left) < 300.0, "a peak of {}", peak(left));
        });
    }
}

#[test]
fn every_preset_is_loud_enough_and_ends() {
    for Preset { name, sound, .. } in ALL {
        let mut hit = Hit::new(*sound, 1);
        let (mut loudest, mut frames) = (0.0_f32, 0);
        while !hit.is_finished() {
            let mut block = [0.0; TICK];
            hit.render(&mut block);
            loudest = loudest.max(peak(&block));
            frames += TICK;
            assert!(frames < LONGEST, "{name} does not end");
        }
        assert!((0.5..1.05).contains(&loudest), "{name} peaks at {loudest}");
        let mut rest = [0.0; 4096];
        hit.render(&mut rest);
        assert!(peak(&rest) < 0.001, "{name} ends at {}", peak(&rest));
        assert!(hit.is_finished(), "{name} starts again");
    }
}

#[test]
fn the_level_of_a_hit_follows_its_sound() {
    for Preset { name, sound, .. } in ALL {
        let mut hit = Hit::new(*sound, 1);
        let mut last = f32::INFINITY;
        while !hit.is_finished() {
            let level = hit.level();
            let mut block = [0.0; 16 * TICK];
            hit.render(&mut block);
            let rises = matches!(sound, Sound::Clap(..));
            assert!(rises || level <= last, "{name} rises to {level}");
            assert!(
                last.is_infinite() || peak(&block) <= 3.0 * level + 0.02,
                "{name} reaches {} at a level of {level}",
                peak(&block)
            );
            last = level;
        }
        assert!(hit.level() < 0.001, "{name} ends at {}", hit.level());
    }
}

#[test]
fn a_seed_gives_the_same_hit_and_another_one_a_different_hit() {
    for Preset { name, sound, .. } in ALL {
        let hit = bits(&samples(*sound, 7, 2048));
        assert_eq!(hit, bits(&samples(*sound, 7, 2048)), "{name}");
        let differs = hit != bits(&samples(*sound, 8, 2048));
        let has_noise = match sound {
            Sound::Kick(_, settings) => settings.click_noise > Amount::MIN,
            _ => true,
        };
        assert_eq!(differs, has_noise, "{name}");
    }
}

#[test]
fn a_kick_sounds_at_its_pitch_and_level() {
    for hertz in [40.0, 110.0, 440.0] {
        let kick = samples(Sound::Kick(kick::Kind::Tom808, steady_kick(hertz)), 1, 8192);
        let error = decibels(amplitude(&kick, hertz.into()));
        assert!(error.abs() < 0.1, "{hertz} Hz has {error} dB");
        let rest = Spectrum::new(&kick).peak(0.0..20_000.0, &[hertz.into()]);
        assert!(decibels(rest) < -50.0, "{} dB beside it", decibels(rest));
    }
}

#[test]
fn drive_adds_overtones_and_keeps_the_peak() {
    let with_drive = |drive: f32| {
        let settings = kick::Settings {
            drive: Amount::new(drive).unwrap(),
            ..steady_kick(110.0)
        };
        samples(Sound::Kick(kick::Kind::Tom808, settings), 1, 8192)
    };
    let mut last = 0.0;
    for drive in [0.0, 0.5, 0.75, 1.0] {
        let kick = with_drive(drive);
        let peak = peak(&kick);
        assert!((peak - 1.0).abs() < 0.01, "{drive} peaks at {peak}");
        let third = amplitude(&kick, 330.0);
        assert!(third > last, "{drive} has {third}");
        last = third;
    }
}

#[test]
fn a_kick_falls_by_60_db_in_its_decay_after_the_hold() {
    let settings = kick::Settings {
        hold: Hold::new(0.1).unwrap(),
        decay: FallTime::new(0.5).unwrap(),
        ..steady_kick(441.0)
    };
    let kick = samples(Sound::Kick(kick::Kind::Tom808, settings), 1, 44_118);
    let around = |seconds: f32| {
        let middle = rounded(seconds * 44_117.65);
        decibels(peak(&kick[middle - 60..middle + 60]).into())
    };
    assert!(around(0.09).abs() < 0.2, "{}", around(0.09));
    let fallen = around(0.35) - around(0.6);
    assert!((fallen - 30.0).abs() < 0.5, "{fallen} dB in half the time");
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests pass numbers of frames below 100,000"
)]
fn rounded(frames: f32) -> usize {
    frames.round() as usize
}

#[test]
fn a_sweep_starts_above_the_pitch_by_its_interval() {
    let settings = kick::Settings {
        sweep: Sweep::new(12.0).unwrap(),
        sweep_time: FallTime::MAX,
        ..steady_kick(1000.0)
    };
    let kick = samples(Sound::Kick(kick::Kind::Tom808, settings), 1, 441);
    let cycles = kick
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
        .count();
    assert!((19..=20).contains(&cycles), "{cycles} cycles in 10 ms");
}

#[test]
fn a_change_of_the_settings_does_not_click() {
    let loud = steady_kick(100.0);
    let quiet = kick::Settings {
        level: Amount::MIN,
        frequency: Frequency::new(50.0).unwrap(),
        drive: Amount::MAX,
        ..loud
    };
    let mut kick = Kick::new(kick::Kind::Tom808, 1, loud);
    let mut output = [0.0; 1024];
    for (number, tick) in output.chunks_mut(TICK).enumerate() {
        kick.set(if number % 4 < 2 { loud } else { quiet });
        kick.render(tick);
    }
    let step = largest_step(&output);
    assert!(step < 0.12, "a step of {step}");
}

#[test]
fn a_snare_holds_both_of_its_sines_at_their_levels() {
    let Sound::Snare(kind, settings) = SNARE_808.sound else {
        panic!("the preset is no snare");
    };
    let settings = snare::Settings {
        ratio: Ratio::new(2.5).unwrap(),
        balance: Amount::new(0.25).unwrap(),
        sweep: Sweep::MIN,
        decay: FallTime::MAX,
        drive: Amount::MIN,
        noise: Amount::MIN,
        frequency: Frequency::new(400.0).unwrap(),
        level: Amount::MAX,
        ..settings
    };
    let snare = samples(Sound::Snare(kind, settings), 1, 4096);
    let ratio = decibels(amplitude(&snare, 400.0) / amplitude(&snare, 1000.0));
    assert!((9.0..11.0).contains(&ratio), "{ratio} dB apart");
}

#[test]
fn the_loops_hold_the_six_oscillators_and_no_aliases() {
    let (mut pair, mut all) = (vec![0.0; 65_536], vec![0.0; 65_536]);
    Oscillators::new(3).render(&loops(), &mut pair, &mut all);
    let fundamentals = [558.46, 823.86, 345.44, 486.2, 630.56, 851.98];
    let expected = 2.0 / core::f64::consts::PI * (0.18 * TAU / 2.0).sin();
    let mut found = Vec::new();
    for hertz in fundamentals {
        let kept = exact(hertz);
        let cents = 1200.0 * (kept / hertz).log2();
        assert!(cents.abs() < 5.0, "{hertz} Hz is off by {cents} cents");
        let error = decibels(amplitude(&all, kept) / expected);
        assert!(error.abs() < 0.1, "{hertz} Hz has {error} dB");
        found.push(kept);
    }
    let harmonics: Vec<f64> = found
        .iter()
        .flat_map(|hertz| (0..80).map(move |number| f64::from(number) * hertz))
        .collect();
    let rest = decibels(Spectrum::new(&all).peak(0.0..20_000.0, &harmonics) / expected);
    assert!(rest < -65.0, "{rest} dB lie beside the harmonics");

    let other = decibels(Spectrum::new(&pair).peak(340.0..350.0, &[]) / expected);
    assert!(other < -65.0, "the pair holds {other} dB of the third");
}

/// Returns the frequency that the loops keep for one of `fundamentals`.
fn exact(hertz: f64) -> f64 {
    let loops: [(f64, [f64; 2]); 3] = [
        (1660.0, [21.0, 31.0]),
        (637.0, [5.0, 7.0]),
        (1399.0, [20.0, 27.0]),
    ];
    loops
        .iter()
        .flat_map(|(frames, cycles)| cycles.map(|cycles| cycles * SAMPLE_RATE / frames))
        .min_by(|a, b| (a - hertz).abs().total_cmp(&(b - hertz).abs()))
        .unwrap()
}

#[test]
fn silent_loops_stay_silent() {
    let (mut pair, mut all) = (vec![1.0; 5000], vec![1.0; 5000]);
    Oscillators::new(1).render(&Loops::silent(), &mut pair, &mut all);
    assert_eq!((peak(&pair), peak(&all)), (0.0, 0.0));
    Oscillators::new(1).render(&Loops::default(), &mut pair, &mut all);
    assert_eq!((peak(&pair), peak(&all)), (0.0, 0.0));
}

#[test]
fn slices_of_different_lengths_keep_the_frames_that_only_one_has() {
    let (mut pair, mut all) = ([9.0; 20], [9.0; 40]);
    Oscillators::new(1).render(&loops(), &mut pair, &mut all);
    assert!(peak(&pair) < 6.0);
    assert_eq!(all[20..], [9.0; 20]);

    let mut output = [9.0; 40];
    Metal::new(metal::Kind::ClosedHat, plain_hat()).render(&pair, &mut output);
    assert_eq!(output[20..], [9.0; 20]);
}

#[test]
fn a_hat_has_little_below_its_low_cut() {
    let hat = samples(Sound::Metal(metal::Kind::ClosedHat, plain_hat()), 1, 16_384);
    let spectrum = Spectrum::new(&hat);
    let low = decibels(
        (spectrum.power(20.0..2000.0, &[]) / spectrum.power(4000.0..20_000.0, &[])).sqrt(),
    );
    assert!(low < -30.0, "{low} dB below 2 kHz");
}

#[test]
fn a_clap_has_four_bursts_at_its_spacing() {
    let settings = clap::Settings {
        level: Amount::MAX,
        spacing: Spacing::new(0.02).unwrap(),
        decay: FallTime::new(0.01).unwrap(),
        tail: Amount::MIN,
        tail_decay: FallTime::MIN,
        tone: Shift::new(12.0).unwrap(),
        low_cut: Shift::new(0.0).unwrap(),
    };
    for kind in [clap::Kind::Clap808, clap::Kind::Clap909] {
        let clap = samples(Sound::Clap(kind, settings), 1, 5 * 882);
        let bursts: Vec<bool> = clap
            .chunks(441)
            .map(|part| peak(part) > 0.1 * peak(&clap))
            .collect();
        assert_eq!(bursts[..7], [true, false, true, false, true, false, true]);
        assert!(!bursts[9], "{kind:?} has a fifth burst");
    }
}

#[test]
fn the_click_of_a_kick_is_brighter_with_a_higher_tone() {
    let Sound::Kick(kind, settings) = KICK_808.sound else {
        panic!("the preset is no kick");
    };
    let bright_part = |semitones: f32| {
        let settings = kick::Settings {
            click: Amount::MAX,
            click_tone: Shift::new(semitones).unwrap(),
            ..settings
        };
        Spectrum::new(&samples(Sound::Kick(kind, settings), 1, 4096)).power(2000.0..10_000.0, &[])
    };
    let gain = bright_part(24.0) / bright_part(0.0);
    assert!(gain > 2.0, "only {gain} times");
}
