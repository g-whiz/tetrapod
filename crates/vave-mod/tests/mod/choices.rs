use vave_mod::{
    Access, ClipTime, Curve, Descriptor, Interpolation, Keyframe, ModuleDescriptor, ModuleKind,
    Norm, PatchChange, Place, Segment, Unit,
};

use crate::{
    random::Random,
    setup::{Track, lane_index},
};

const NAMES: &[&str] = &["1", "2", "4", "8", "16", "32", "64"];
const LINE: Curve = Curve::Linear { min: 0.0, max: 1.0 };

static MODULE: ModuleDescriptor = ModuleDescriptor::declare(
    ModuleKind::new(9),
    &[
        Descriptor::new(0, "Line", Unit::None, LINE, Norm::ZERO),
        Descriptor::new(1, "Slices", Unit::None, Curve::Choices(NAMES), Norm::ONE)
            .with_access(Access::AutomatedOnly),
    ],
);

fn track() -> Track {
    let mut track = Track::new();
    track.apply(PatchChange::Module(Place::Instrument, Some(&MODULE)));
    track
}

fn random_segment(random: &mut Random) -> Option<Segment> {
    let keyframes = [0, 1 << 20].map(|position| Keyframe::new(position, random.norm()));
    let time = ClipTime::new(1 << 21, random.word() >> 11, 90_000.0);
    Segment::in_clip(&keyframes, Interpolation::Linear, time)
}

#[test]
fn the_next_choice_is_the_one_of_the_next_tick() {
    for has_other_lane in [true, false] {
        follow_choices(has_other_lane);
    }
}

fn follow_choices(has_other_lane: bool) {
    let mut random = Random::new(5);
    let mut track = track();
    let slices = track.instrument(1);
    let without_lane = track.modulation.patch().clone();
    track.automate(5, slices);
    let with_lane = track.modulation.patch().clone();
    if has_other_lane {
        track.automate(3, track.instrument(0));
    }
    let mut seen = [false; NAMES.len()];
    for tick in 0..20_000 {
        match random.below(9) {
            0 => track.set(Place::Instrument, 1, random.norm()),
            1 => track
                .modulation
                .set_segment(lane_index(5), random_segment(&mut random)),
            2 => track.modulation.set_segment(lane_index(5), None),
            3 => {
                track.automate(5, slices);
                let segment = random_segment(&mut random);
                track.modulation.set_segment(lane_index(5), segment);
            }
            4 => track.apply(PatchChange::Lane(lane_index(5), None)),
            5 if !has_other_lane => {
                let patches = [&with_lane, &without_lane];
                track.modulation.load(patches[random.below(2) as usize]);
                if random.below(2) == 0 {
                    let segment = random_segment(&mut random);
                    track.modulation.set_segment(lane_index(5), segment);
                }
            }
            _ => track
                .modulation
                .set_segment(lane_index(3), random_segment(&mut random)),
        }
        let next = track.modulation.next_choice(slices).unwrap();
        track.tick();
        assert_eq!(
            f32::from(next),
            track.modulation.track_value(slices),
            "{tick}"
        );
        seen[usize::from(next)] = true;
    }
    assert_eq!(seen, [true; NAMES.len()]);
}

#[test]
fn only_a_list_has_a_next_choice() {
    let track = track();
    assert_eq!(track.modulation.next_choice(track.instrument(1)), Some(6));
    assert_eq!(track.modulation.next_choice(track.instrument(0)), None);
    let undeclared = Track::new().instrument(100);
    assert_eq!(track.modulation.next_choice(undeclared), None);
}
