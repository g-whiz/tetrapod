use core::{f64::consts::TAU, ops::Range};

use vave_dsp::{
    RingDown, StereoGain, TICK_FRAMES,
    filter::{Cutoff, Filter, Resonance, Response},
};

use crate::support::{
    SAMPLE_RATE, decibels, random::Random, spectrum::Spectrum, splits::assert_splits_change_nothing,
};

const TICK: usize = TICK_FRAMES as usize;

/// The number of samples before a cut in the measurements below, and after it.
const HALF: usize = 2048;

const FULL: StereoGain = StereoGain::new(1.0, 1.0);

fn stop(ring_down: &mut RingDown, samples: &[f32], gain: &StereoGain) {
    let last: &[f32; 2 * RingDown::PART_FRAMES] = samples.last_chunk().unwrap();
    let (older, newer) = last.split_at(RingDown::PART_FRAMES);
    ring_down.stop([older.try_into().unwrap(), newer.try_into().unwrap()], gain);
}

fn stopped(samples: &[f32], gain: &StereoGain) -> RingDown {
    let mut ring_down = RingDown::new();
    stop(&mut ring_down, samples, gain);
    ring_down
}

fn render(ring_down: &mut RingDown, frames: usize) -> [Vec<f32>; 2] {
    let [mut left, mut right] = [vec![0.0; frames], vec![0.0; frames]];
    ring_down.add(&mut left, &mut right);
    [left, right]
}

fn left_after(samples: &[f32], frames: usize) -> Vec<f32> {
    let [left, _] = render(&mut stopped(samples, &FULL), frames);
    left
}

/// A wave of full scale over its phase in turns.
type Wave = fn(f64) -> f64;

/// Returns `wave` of a tone that ends at `phase`, in turns.
#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn tone(hertz: f64, phase: f64, wave: Wave) -> Vec<f32> {
    (-2047..=0)
        .map(|frame| wave(hertz / SAMPLE_RATE * f64::from(frame) + phase) as f32)
        .collect()
}

fn round(turns: f64) -> f64 {
    (TAU * turns).sin()
}

/// The tone of an FM pair at a ratio of 1 with an index of 0.3.
fn soft_fm(turns: f64) -> f64 {
    round(turns + 0.3 * round(turns) / TAU)
}

/// The same with an index of 0.5, which has longer straight flanks.
fn bright_fm(turns: f64) -> f64 {
    round(turns + 0.5 * round(turns) / TAU)
}

fn triangle(turns: f64) -> f64 {
    4.0 * (turns.rem_euclid(1.0) - 0.5).abs() - 1.0
}

/// Returns a sine of full scale that ends at `phase`, in turns.
fn sine(hertz: f64, phase: f64) -> Vec<f32> {
    tone(hertz, phase, round)
}

/// Returns noise above 7 kHz, as in an open hi-hat, up to about full scale.
fn cymbal(seed: u32) -> Vec<f32> {
    let mut noise = vec![0.0; 2 * HALF];
    Random::new(seed).fill(&mut noise);
    let cutoff = Cutoff::new(7000.0).unwrap();
    let mut filter = Filter::new(Response::High12, cutoff, Resonance::new(0.8).unwrap());
    filter.process_mono(&mut noise);
    noise.split_off(HALF)
}

/// Returns the power in `band` of `sound` and of what follows its end, in decibels
/// relative to a sine of full scale.
fn level(sound: &[f32], after: &[f32], band: Range<f64>) -> f64 {
    let signal: Vec<f32> = sound.iter().chain(after).copied().collect();
    0.5 * decibels(Spectrum::new(&signal).power(band, &[]) / 0.5)
}

/// Returns the highest level in `band` after any of `sounds`, with the ring-down and with
/// silence.
fn worst(sounds: impl IntoIterator<Item = Vec<f32>>, band: &Range<f64>) -> [f64; 2] {
    let mut worst = [f64::NEG_INFINITY; 2];
    for sound in sounds {
        for (worst, after) in worst
            .iter_mut()
            .zip([left_after(&sound, HALF), vec![0.0; HALF]])
        {
            *worst = worst.max(level(&sound, &after, band.clone()));
        }
    }
    worst
}

/// Returns a tone that ends at each of 64 phases.
fn ends(hertz: f64, wave: Wave) -> impl Iterator<Item = Vec<f32>> {
    (0..64).map(move |step| tone(hertz, f64::from(step) / 64.0, wave))
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| peak.max(sample.abs()))
}

const THUMP: Range<f64> = 30.0..200.0;

#[test]
fn a_low_tone_stops_without_a_click() {
    for (hertz, band, limit) in [
        (55.0, 500.0..8000.0, -52.0),
        (55.0, 2000.0..8000.0, -80.0),
        (130.0, 2000.0..8000.0, -72.0),
        (200.0, 500.0..8000.0, -39.0),
        (200.0, 2000.0..8000.0, -67.0),
    ] {
        let [ring_down, cut] = worst(ends(hertz, round), &band);
        assert!(ring_down < limit, "{hertz} Hz leaves {ring_down} dB");
        assert!(cut > -30.0, "a cut at {hertz} Hz leaves only {cut} dB");
    }
}

#[test]
fn a_higher_sound_thumps_no_more_than_after_a_hard_cut() {
    let tones: [(f64, Wave, f64); 11] = [
        (210.0, round, 3.3),
        (220.0, round, 2.3),
        (240.0, round, 2.0),
        (262.0, round, 2.0),
        (300.0, round, 2.0),
        (340.0, round, 2.0),
        (400.0, round, 2.0),
        (600.0, round, 2.0),
        (1200.0, round, 1.0),
        (450.0, triangle, 1.5),
        (600.0, triangle, 1.0),
    ];
    for (hertz, wave, more) in tones {
        let [thump, cut] = worst(ends(hertz, wave), &THUMP);
        assert!(thump < cut + more, "{hertz} Hz thumps with {thump} dB");
    }
    let [thump, cut] = worst((1..=64).map(cymbal), &THUMP);
    assert!(thump < cut + 3.0, "a cymbal thumps with {thump} dB");
}

/// The long straight flanks of these tones look like a low tone, so the ring-down thumps
/// more than a hard cut. The limits keep this from getting worse.
#[test]
fn a_tone_with_long_straight_flanks_thumps_only_as_much_as_is_known() {
    let tones: [(f64, Wave, f64); 5] = [
        (262.0, soft_fm, -5.2),
        (300.0, bright_fm, -4.5),
        (350.0, bright_fm, -3.7),
        (262.0, triangle, -4.1),
        (350.0, triangle, -3.2),
    ];
    for (hertz, wave, limit) in tones {
        let [thump, cut] = worst(ends(hertz, wave), &THUMP);
        assert!(thump < limit, "{hertz} Hz thumps with {thump} dB");
        assert!(cut < -16.0, "a cut at {hertz} Hz thumps with {cut} dB");
    }
}

#[test]
fn a_higher_tone_clicks_less_than_after_a_hard_cut() {
    let [click, cut] = worst(ends(262.0, round), &(500.0..8000.0));
    assert!(click < -23.1, "262 Hz clicks with {click} dB");
    assert!(click < cut - 3.0, "a cut at 262 Hz clicks with {cut} dB");
    for (hertz, less) in [
        (220.0, 20.0),
        (240.0, 14.0),
        (300.0, 13.0),
        (450.0, 9.0),
        (800.0, 1.0),
    ] {
        let [click, cut] = worst(ends(hertz, round), &(2000.0..8000.0));
        assert!(click < cut - less, "{hertz} Hz clicks with {click} dB");
    }
}

#[test]
fn only_a_low_tone_goes_on_for_long() {
    const LONG: usize = 200;
    for hertz in [235.0, 262.0, 340.0, 600.0, 1200.0] {
        for sound in ends(hertz, round) {
            assert_eq!(
                left_after(&sound, LONG)[96..],
                [0.0; LONG - 96],
                "{hertz} Hz"
            );
        }
    }
    for hertz in [40.0, 100.0, 200.0] {
        for sound in ends(hertz, round) {
            assert!(peak(&left_after(&sound, LONG)[96..]) > 0.02, "{hertz} Hz");
        }
    }
}

/// A sine that rises goes on rising, so its peak lies above that of its last samples.
#[test]
fn the_peak_after_a_stop_stays_near_that_of_the_tone() {
    let tones: [(f64, Wave, f32); 10] = [
        (55.0, round, 1.01),
        (110.0, round, 1.01),
        (200.0, round, 1.2),
        (262.0, round, 1.0),
        (600.0, round, 1.0),
        (110.0, triangle, 1.2),
        (450.0, triangle, 1.0),
        (600.0, triangle, 1.0),
        (689.0, triangle, 1.0),
        (300.0, bright_fm, 1.45),
    ];
    for (hertz, wave, limit) in tones {
        for sound in ends(hertz, wave) {
            let after = peak(&left_after(&sound, RingDown::FRAMES));
            assert!(after < limit, "{hertz} Hz reaches {after}");
            if hertz > 235.0 && limit <= 1.0 {
                let before = peak(&sound[HALF - TICK..]);
                assert!(after <= before, "{hertz} Hz rises from {before} to {after}");
            }
        }
    }
}

/// Returns what a critically damped filter leaves of `value` and `slope`.
fn fall(value: f64, slope: f64, time: f64, frames: usize) -> impl Iterator<Item = f64> {
    (1_u32..).take(frames).map(move |frame| {
        let frame = f64::from(frame);
        (value + (slope + value / time) * frame) * (-frame / time).exp()
    })
}

fn assert_follows(samples: &[f32], expected: impl Iterator<Item = f64>) {
    for (frame, (sample, expected)) in samples.iter().zip(expected).enumerate() {
        let error = (f64::from(*sample) - expected).abs();
        assert!(
            error < 2e-5,
            "{sample} instead of {expected} in frame {frame}"
        );
    }
}

#[test]
#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn both_parts_fall_with_their_own_time_constant() {
    let line: Vec<f32> = (-63..=0)
        .map(|frame| (0.4 + 0.004 * f64::from(frame)) as f32)
        .collect();
    let after = left_after(&line, RingDown::FRAMES);
    assert_follows(&after, fall(0.4, 0.004, 72.0, RingDown::FRAMES));

    let mut spike = [0.0; 64];
    spike[63] = 0.8;
    let after = left_after(&spike, 97);
    assert_follows(&after, fall(0.8, -0.8 / 3.0, 6.0, 96));
    assert_ne!(after[95], 0.0);
    assert_eq!(after[96], 0.0);
}

#[test]
fn each_channel_has_its_own_gain() {
    for sound in [sine(90.0, 0.1), cymbal(4)] {
        let [left, right] = render(&mut stopped(&sound, &StereoGain::new(0.25, 1.0)), 300);
        let full = left_after(&sound, 300);
        for (sample, full) in left.iter().zip(&full) {
            assert!((sample - 0.25 * full).abs() < 1e-6);
        }
        assert_eq!(right, full);
    }
}

#[test]
fn the_sound_goes_on_from_its_last_sample_through_the_present_gains() {
    let mut gain = StereoGain::new(0.0, 1.0);
    gain.set(1.0, 0.0);
    let half = TICK / 2;
    gain.render(&vec![0.0; half], &mut vec![0.0; half], &mut vec![0.0; half]);
    for sound in [sine(55.0, 0.2), sine(700.0, 0.2), cymbal(3)] {
        let last = sound.last().unwrap();
        for channel in render(&mut stopped(&sound, &gain), 1) {
            let part = channel[0] / (0.5 * last);
            assert!((0.7..1.05).contains(&part), "{part} of {last} is left");
        }
    }
}

#[test]
fn a_split_changes_nothing_while_voices_stop() {
    let sounds = [sine(55.0, 0.3), sine(130.0, 0.6), cymbal(5)];
    assert_splits_change_nothing(|| {
        let (mut ring_down, mut frame) = (RingDown::new(), 0_usize);
        let sounds = &sounds;
        move |left: &mut [f32], right: &mut [f32]| {
            let (mut left, mut right) = (left, right);
            while !left.is_empty() {
                if frame.is_multiple_of(700) {
                    stop(
                        &mut ring_down,
                        &sounds[frame / 700 % 3],
                        &StereoGain::new(0.7, 0.2),
                    );
                }
                let length = left.len().min(700 - frame % 700);
                let (left_part, left_rest) = left.split_at_mut(length);
                let (right_part, right_rest) = right.split_at_mut(length);
                ring_down.add(left_part, right_part);
                frame += length;
                (left, right) = (left_rest, right_rest);
            }
        }
    });
}

#[test]
fn voices_that_stop_together_or_later_leave_the_sum_of_what_each_leaves() {
    let sounds = [
        (sine(55.0, 0.3), 0),
        (cymbal(5), 0),
        (sine(300.0, 0.7), 0),
        (sine(90.0, 0.2), 500),
    ];
    let gain = StereoGain::new(0.6, 0.9);
    let mut expected = [vec![0.0_f32; 2000], vec![0.0; 2000]];
    let mut together = RingDown::new();
    let mut sums = [Vec::new(), Vec::new()];
    for (start, frames) in [(0, 500), (500, 1500)] {
        for (sound, _) in sounds.iter().filter(|(_, at)| *at == start) {
            stop(&mut together, sound, &gain);
            for (sum, alone) in expected
                .iter_mut()
                .zip(render(&mut stopped(sound, &gain), 1500))
            {
                for (sum, sample) in sum[start..].iter_mut().zip(alone) {
                    *sum += sample;
                }
            }
        }
        for (sum, part) in sums.iter_mut().zip(render(&mut together, frames)) {
            sum.extend(part);
        }
    }
    for (sum, expected) in sums.iter().flatten().zip(expected.iter().flatten()) {
        assert!((sum - expected).abs() < 2e-6, "{sum} instead of {expected}");
    }
}

#[test]
fn it_ends_in_exact_silence_without_a_step() {
    for sound in [sine(40.0, 0.25), sine(200.0, 0.0), cymbal(9)] {
        let mut ring_down = stopped(&sound, &FULL);
        let [left, _] = render(&mut ring_down, RingDown::FRAMES);
        for steps in left[100..].windows(2) {
            let step = (steps[1] - steps[0]).abs();
            assert!(step < 0.02, "it jumps by {step}");
        }
        let end = left.last().unwrap().abs();
        assert!(end < 1e-5, "it ends with a step of {end}");
        let (mut left, mut right) = ([-0.0; 200], [-0.0; 200]);
        ring_down.add(&mut left, &mut right);
        for sample in left.into_iter().chain(right) {
            assert_eq!(sample.to_bits(), (-0.0_f32).to_bits());
        }
    }
}

#[test]
fn silence_leaves_nothing_and_frames_that_only_one_channel_has_stay() {
    let mut ring_down = stopped(&[0.0; 64], &FULL);
    assert_eq!(render(&mut ring_down, 64), [[0.0; 64], [0.0; 64]]);

    let mut ring_down = stopped(&[1.0; 64], &FULL);
    let (mut left, mut right) = ([0.0; 3], [0.0; 9]);
    ring_down.add(&mut left, &mut right);
    assert_eq!(right[..3], left);
    assert_eq!(right[3..], [0.0; 6]);
}

#[test]
fn extreme_samples_stay_in_proportion_and_a_bad_one_is_forgotten() {
    let mut random = Random::new(11);
    for _ in 0..500 {
        let mut noise = [0.0; 64];
        random.fill(&mut noise);
        for scale in [1e-20, 1.0, 1000.0, 1e18] {
            let loud = noise.map(|sample| sample * scale);
            let left = left_after(&loud, RingDown::FRAMES);
            assert!(left.iter().all(|sample| sample.abs() <= 4.0 * scale));
            assert!(left.iter().all(|sample| !sample.is_subnormal()));
        }
    }

    let good = [0.5; 64];
    for bad in [f32::NAN, f32::INFINITY] {
        for place in [3, 40, 63] {
            let mut sound = good;
            sound[place] = bad;
            let mut ring_down = stopped(&good, &FULL);
            stop(&mut ring_down, &sound, &FULL);
            stop(&mut ring_down, &good, &FULL);
            let [left, _] = render(&mut ring_down, RingDown::FRAMES);
            assert!(
                left.iter().all(|sample| sample.abs() < 2.0),
                "{bad} at {place}"
            );
        }
    }

    let mut spike = [0.0; 64];
    spike[63] = f32::MAX;
    let mut ring_down = stopped(&spike, &FULL);
    stop(&mut ring_down, &spike, &FULL);
    let [left, _] = render(&mut ring_down, 1);
    assert!(!left[0].is_finite());
    spike[63] = 0.5;
    stop(&mut ring_down, &spike, &FULL);
    let [left, _] = render(&mut ring_down, 64);
    assert_eq!(left, left_after(&spike, 64));
}

#[test]
fn a_silent_stop_changes_nothing() {
    let mut ring_down = stopped(&sine(55.0, 0.2), &FULL);
    let mut same = ring_down;
    for _ in 0..30 {
        stop(&mut ring_down, &[0.0; 64], &FULL);
        assert_eq!(render(&mut ring_down, 50), render(&mut same, 50));
    }
    let [left, _] = render(&mut ring_down, 1);
    assert_eq!(left, [0.0]);
}

#[test]
fn a_voice_with_a_gain_of_0_does_not_keep_an_old_sound_alive() {
    for sound in [sine(55.0, 0.2), sine(700.0, 0.2)] {
        let mut ring_down = stopped(&sound, &FULL);
        for _ in 0..40 {
            for sample in render(&mut ring_down, 1024).iter().flatten() {
                assert!(!sample.is_subnormal());
            }
            stop(&mut ring_down, &[0.5; 64], &StereoGain::new(0.0, 0.0));
        }
        assert_eq!(render(&mut ring_down, 64), [[0.0; 64], [0.0; 64]]);
    }
}
