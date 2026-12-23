use vave_mod::{ClipTime, Interpolation, Keyframe, Norm, Segment};

use crate::{random::Random, setup::assert_close};

const STEP: f32 = 1.0 / 32_768.0;
const INTERPOLATIONS: [Interpolation; 3] = [
    Interpolation::Hold,
    Interpolation::Linear,
    Interpolation::Smooth,
];

fn norm(steps: u16) -> Norm {
    Norm::new(steps).unwrap()
}

fn value_at(keyframes: &[Keyframe], interpolation: Interpolation, position: u32) -> f32 {
    let time = ClipTime::new(1600, position, 1.0);
    Segment::in_clip(keyframes, interpolation, time)
        .unwrap()
        .value()
}

fn random_keyframes(random: &mut Random) -> Vec<(u32, Norm)> {
    let mut keyframes: Vec<_> = (0..=random.below(16))
        .map(|step| (step * 100 + random.below(50), random.norm()))
        .collect();
    keyframes.retain(|_| random.below(4) > 0);
    keyframes
}

#[test]
fn lanes_meet_their_keyframes_and_stay_between_them() {
    let mut random = Random::new(0x1f2e_3d4c);
    for _ in 0..200 {
        let points = random_keyframes(&mut random);
        let keyframes: Vec<_> = points
            .iter()
            .map(|(position, value)| Keyframe::new(*position, *value))
            .collect();
        for interpolation in INTERPOLATIONS {
            for (index, (start, from)) in points.iter().enumerate() {
                let (end, to) = points[(index + 1) % points.len()];
                let (from, to) = (from.to_f32(), to.to_f32());
                assert_close(value_at(&keyframes, interpolation, *start), from, STEP);
                let length = (end + 1600 - start - 1) % 1600 + 1;
                for elapsed in 0..length {
                    let value = value_at(&keyframes, interpolation, (start + elapsed) % 1600);
                    assert!((from.min(to)..=from.max(to)).contains(&value));
                }
            }
        }
    }
}

#[test]
fn a_segment_reaches_its_second_keyframe_on_time() {
    let keyframes = [
        Keyframe::new(0, norm(1000)),
        Keyframe::new(1200, norm(30_000)),
    ];
    for (interpolation, ticks) in [
        (Interpolation::Linear, 1200_u16),
        (Interpolation::Linear, 60_000),
        (Interpolation::Smooth, 7),
        (Interpolation::Smooth, 1000),
    ] {
        let time = ClipTime::new(1600, 0, 1200.0 / f32::from(ticks));
        let [from, to] = [1000, 30_000].map(|steps| norm(steps).to_f32());
        let mut segment = Segment::in_clip(&keyframes, interpolation, time).unwrap();
        for tick in 1..=ticks {
            segment.advance();
            let t = f32::from(tick) / f32::from(ticks);
            let t = match interpolation {
                Interpolation::Hold => 0.0,
                Interpolation::Linear => t,
                Interpolation::Smooth => t * t * (3.0 - 2.0 * t),
            };
            assert_close(segment.value(), from + (to - from) * t, STEP);
        }
        assert_close(segment.value(), norm(30_000).to_f32(), STEP);
        segment.advance();
        assert_close(segment.value(), norm(30_000).to_f32(), STEP);
    }
}

#[test]
fn the_end_of_a_pass_joins_the_next_one() {
    let keyframes = [
        Keyframe::new(1200, norm(0)),
        Keyframe::new(400, norm(32_768)),
    ];
    let linear = |position| value_at(&keyframes, Interpolation::Linear, position);
    assert_close(linear(1400), 0.25, STEP);
    assert_close(linear(1599), 399.0 / 800.0, STEP);
    assert_close(linear(0), 0.5, STEP);
    assert_close(linear(200), 0.75, STEP);
    assert_close(linear(1600), 0.5, STEP);
    let held = |position| value_at(&keyframes, Interpolation::Hold, position);
    assert_eq!(
        [held(0), held(399), held(400), held(1199)],
        [0.0, 0.0, 1.0, 1.0]
    );
}

#[test]
fn one_keyframe_gives_a_constant() {
    let keyframes = [Keyframe::new(300, norm(12_345))];
    for interpolation in INTERPOLATIONS {
        for position in [0, 299, 300, 301, 1599] {
            let value = value_at(&keyframes, interpolation, position);
            assert_eq!(value.to_bits(), norm(12_345).to_f32().to_bits());
        }
    }
}

#[test]
fn a_clip_without_keyframes_or_length_has_no_segment() {
    let time = ClipTime::new(1600, 0, 1.0);
    let past_the_end = [Keyframe::new(1600, Norm::ONE)];
    let inside = [Keyframe::new(0, Norm::ONE)];
    let hold = Interpolation::Hold;
    assert_eq!(Segment::in_clip(&[], hold, time), None);
    assert_eq!(Segment::in_clip(&past_the_end, hold, time), None);
    let empty_clip = ClipTime::new(0, 0, 1.0);
    assert_eq!(Segment::in_clip(&inside, hold, empty_clip), None);
}

#[test]
fn strange_times_give_values_in_range() {
    let mut random = Random::new(0x0bad_cafe);
    for _ in 0..10_000 {
        let keyframes = [(); 3].map(|()| Keyframe::new(random.word(), random.norm()));
        let per_tick = f32::from_bits(random.word());
        let time = ClipTime::new(random.word(), random.word(), per_tick);
        for interpolation in INTERPOLATIONS {
            if let Some(mut segment) = Segment::in_clip(&keyframes, interpolation, time) {
                assert!((0.0..=1.0).contains(&segment.value()));
                segment.advance();
                assert!((0.0..=1.0).contains(&segment.value()));
            }
        }
    }
}

#[test]
fn smooth_starts_and_ends_slowly() {
    let segment = |phase| Segment::new(Norm::ZERO, Norm::ONE, Interpolation::Smooth, phase, 0);
    for (phase, expected) in [(1 << 30, 0.15625), (1 << 31, 0.5), (3 << 30, 0.84375)] {
        assert_close(segment(phase).value(), expected, 1e-6);
    }
}
