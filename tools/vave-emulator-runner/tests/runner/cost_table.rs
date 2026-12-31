use vave_emulator_runner::{CostFigure, CostTableError, KernelCycles, compare_cost_table};
use vave_engine::overload::{
    Cycles,
    costs::{self, InsertKind, VoiceKind},
};
use vave_kernels::{PlayedSong, load::Stage};

const VOICES: u64 = 4;

/// What a hit takes beside its model.
const HIT_WITHOUT_MODEL: u64 = 10_000;
const OSCILLATORS: u64 = 8000;

/// What the slots of a track take without an insert.
const EMPTY_SLOTS: u64 = 2500;

fn number(cycles: Cycles) -> u64 {
    cycles.number().into()
}

fn start(kind: VoiceKind) -> u64 {
    number(kind.cost().start())
}

fn running(kind: VoiceKind) -> u64 {
    number(kind.cost().running())
}

/// Returns 8 blocks, with new voices in the first one and others in their place in the
/// fifth one.
fn notes(
    name: &'static str,
    stage: Stage,
    [first, later, replacing]: [u64; 3],
    modulation: Cycles,
) -> KernelCycles {
    let block = |place| {
        let cycles = match place {
            0 => first,
            4 => replacing,
            _ => later,
        };
        vec![(Stage::Modulation, number(modulation)), (stage, cycles)]
    };
    KernelCycles {
        name,
        blocks: (0..8).map(block).collect(),
    }
}

fn synthesizer(name: &'static str, kind: VoiceKind, modulation: Cycles) -> KernelCycles {
    let (first, later) = (VOICES * start(kind), VOICES * running(kind));
    notes(name, Stage::Synthesizer, [first, later, first], modulation)
}

fn kit(name: &'static str, kinds: [VoiceKind; 4], modulation: Cycles) -> KernelCycles {
    let sum = |cost: fn(VoiceKind) -> u64| number(costs::KIT) + kinds.map(cost).iter().sum::<u64>();
    let ends = number(costs::KIT_RING_DOWN_FIRST) + 3 * number(costs::KIT_RING_DOWN_FURTHER);
    let (first, later) = (sum(start), sum(running));
    notes(name, Stage::Drums, [first, later, first + ends], modulation)
}

fn one_block(name: &'static str, stages: &[(Stage, u64)]) -> KernelCycles {
    KernelCycles {
        name,
        blocks: vec![stages.to_vec()],
    }
}

/// Returns the kernel of one hit, whose model starts anew in every fourth block.
fn hit(name: &'static str, kind: VoiceKind, shared: u64) -> KernelCycles {
    let beside = HIT_WITHOUT_MODEL + shared;
    let (first, later) = (start(kind) - beside, running(kind) - beside);
    notes(name, Stage::Drums, [first, later, first], Cycles::ZERO)
}

/// Returns the blocks of a kernel in which voices end, with what each block costs.
fn endings(name: &'static str, stage: Stage, blocks: &[u64]) -> KernelCycles {
    KernelCycles {
        name,
        blocks: blocks.iter().map(|cycles| vec![(stage, *cycles)]).collect(),
    }
}

/// Returns the kernels that run one insert, and the one without an insert.
fn inserts() -> [KernelCycles; 13] {
    let slots = |name, cycles| one_block(name, &[(Stage::Distortion, EMPTY_SLOTS + cycles)]);
    let insert = |name, kind: InsertKind| slots(name, number(kind.cost()));
    [
        slots("insert-none", 0),
        insert("insert-filter", InsertKind::Filter),
        slots(
            "insert-filter-mixed",
            number(InsertKind::Filter.cost()) + number(costs::INSERT_MIX),
        ),
        insert("insert-filter-high-24", InsertKind::SteepFilter),
        insert("insert-distortion", InsertKind::Distortion),
        insert(
            "insert-distortion-moving",
            InsertKind::DistortionWithOptions,
        ),
        insert("insert-eq-at-rest", InsertKind::EqAtRest),
        insert("insert-eq", InsertKind::Eq),
        insert("insert-eq-steep-at-rest", InsertKind::SteepEqAtRest),
        insert("insert-eq-steep", InsertKind::SteepEq),
        insert("insert-compressor", InsertKind::Compressor),
        insert("insert-gate", InsertKind::Gate),
        insert("insert-ring-modulator", InsertKind::RingModulator),
    ]
}

/// Returns a song in which each track costs what the table says. Its first two blocks have new
/// notes and the ends of others.
fn song(name: &'static str, song: PlayedSong) -> KernelCycles {
    let mut tracks: Vec<(Stage, u64)> = Vec::new();
    for (stage, cost) in song.track_costs() {
        match tracks.iter_mut().find(|(known, _)| *known == stage) {
            Some((_, sum)) => *sum += number(cost),
            None => tracks.push((stage, number(cost))),
        }
    }
    let dear: Vec<_> = tracks
        .iter()
        .map(|(stage, cost)| (*stage, 2 * cost))
        .collect();
    let of_sum = number(costs::SUM_AND_DELAY) / 2;
    tracks.extend([(Stage::Mix, of_sum), (Stage::Delay, of_sum)]);
    KernelCycles {
        name,
        blocks: vec![dear.clone(), dear, tracks.clone(), tracks],
    }
}

fn drums() -> [KernelCycles; 12] {
    use VoiceKind::{
        Clap, Cowbell, Cymbal, Hat, Kick, LargeRecording, PlainCymbal, PlainSnare, Recording, Snare,
    };
    let plain_snares = [PlainCymbal, PlainSnare, PlainSnare, PlainSnare];
    [
        kit("kit-models", [Cymbal, Snare, Snare, Snare], Cycles::ZERO),
        kit("kit-plain", plain_snares, costs::PLAIN_KIT_MODULATION),
        kit("kit-recordings", [Recording; 4], Cycles::ZERO),
        kit("kit-recordings-4-bit", [LargeRecording; 4], Cycles::ZERO),
        one_block(
            "load-track-drums",
            &[(Stage::Modulation, number(costs::KIT_MODULATION))],
        ),
        one_block("hit-oscillators", &[(Stage::Drums, OSCILLATORS)]),
        hit("hit-kick-moving", Kick, 0),
        hit("hit-snare-moving", Snare, 0),
        hit("hit-hat-moving", Hat, OSCILLATORS),
        hit("hit-cymbal-moving", Cymbal, OSCILLATORS),
        hit("hit-cowbell-moving", Cowbell, OSCILLATORS),
        hit("hit-clap-moving", Clap, 0),
    ]
}

/// Returns the costs of an image that the table describes exactly.
fn exact() -> Vec<KernelCycles> {
    use VoiceKind::{Chop, PlainChop, PlainSynthesizer, ReplacingChop, StretchedChop, Synthesizer};
    let chops = [start(Chop), running(ReplacingChop), start(ReplacingChop)];
    let plain_chops = [start(PlainChop), running(PlainChop), start(PlainChop)];
    let decision = number(costs::DECISION);
    let note = number(costs::DECISION_NOTE);
    let sum = number(costs::EXACT_SUM);
    let of_plan = [0, 1, 4, 16].map(|notes| decision + 2 * notes * note);
    let of_kits = [0, 1, 4, 16].map(|notes| match notes {
        0 => decision,
        _ => decision + 4 * notes * note + 2 * sum,
    });
    let plans = [of_plan, of_kits, of_plan];
    let (first, later) = (
        number(costs::RING_DOWN_FIRST),
        number(costs::RING_DOWN_LATER),
    );
    let two_ends = first + number(costs::RING_DOWN_FURTHER);
    let chop = running(Chop);
    let mut with_tail = [chop; 8];
    with_tail[4] = start(ReplacingChop);
    with_tail[5] = chop + number(costs::TAIL);
    let voice = running(Synthesizer);
    let mut of_voices = [voice; 16];
    of_voices[2] = 3 * voice + first;
    of_voices[3] = 3 * voice + later;
    of_voices[4] = voice + two_ends;
    of_voices[5] = voice + later;
    let of_sum = number(costs::SUM_AND_DELAY) / 2;
    let of_reverb = number(costs::REVERB);
    let of_master = (number(costs::MIXER) - 2 * of_sum - of_reverb) / 2;
    let mut kernels = vec![
        synthesizer("synthesizer", Synthesizer, costs::SYNTHESIZER_MODULATION),
        synthesizer(
            "synthesizer-plain",
            PlainSynthesizer,
            costs::PLAIN_SYNTHESIZER_MODULATION,
        ),
        notes("sampler", Stage::Sampler, chops, costs::SAMPLER_MODULATION),
        notes(
            "sampler-plain",
            Stage::Sampler,
            plain_chops,
            costs::PLAIN_SAMPLER_MODULATION,
        ),
        one_block(
            "sampler-stretch",
            &[(Stage::Sampler, number(StretchedChop.cost().start()))],
        ),
        one_block(
            "sampler-stretch-alone",
            &[(Stage::Sampler, number(StretchedChop.cost().running()))],
        ),
        endings("sampler-tail", Stage::Sampler, &with_tail),
        endings("synthesizer-endings", Stage::Synthesizer, &of_voices),
        one_block(
            "mixer",
            &[
                (Stage::Channel, 4 * (number(costs::CHANNEL) - EMPTY_SLOTS)),
                (Stage::Mix, of_sum),
                (Stage::Delay, of_sum),
                (Stage::Reverb, of_reverb),
                (Stage::Limiter, of_master),
            ],
        ),
        one_block(
            "load",
            &[(Stage::MasterEq, of_master), (Stage::MasterCompressor, 0)],
        ),
        one_block(
            "voice-plan-quiet",
            &[(Stage::Modulation, number(costs::QUICK_SUM))],
        ),
        KernelCycles {
            name: "voice-plan",
            blocks: plans
                .into_iter()
                .flatten()
                .map(|cycles| vec![(Stage::Modulation, cycles)])
                .collect(),
        },
    ];
    kernels.extend(drums());
    kernels.extend(inserts());
    kernels.extend([
        song("song-busy", PlayedSong::Busy),
        song("song-drums", PlayedSong::Drums),
        song("song-slowest", PlayedSong::Slowest),
        song("song-tracking", PlayedSong::Tracking),
    ]);
    kernels
}

fn find<'a>(kernels: &'a mut [KernelCycles], name: &str) -> &'a mut KernelCycles {
    let mut kernels = kernels.iter_mut();
    kernels.find(|kernel| kernel.name == name).unwrap()
}

/// Makes a stage of some kernels take this many percent of its cycles.
fn scale(kernels: &mut [KernelCycles], prefix: &str, stage: Stage, percent: u64) {
    let kernels = kernels.iter_mut();
    let kernels = kernels.filter(|kernel| kernel.name.starts_with(prefix));
    for (known, cycles) in kernels.flat_map(|kernel| kernel.blocks.iter_mut().flatten()) {
        if *known == stage {
            *cycles = *cycles * percent / 100;
        }
    }
}

fn wrong(kernels: &[KernelCycles]) -> Vec<String> {
    let figures = compare_cost_table(kernels).unwrap().into_iter();
    let wrong = figures.filter(|figure| !figure.is_right());
    wrong.map(|figure| figure.to_string()).collect()
}

#[test]
fn a_table_that_equals_the_estimates_is_right() {
    let kernels = exact();
    assert_eq!(wrong(&kernels), <[String; 0]>::default());
    assert_eq!(compare_cost_table(&kernels).unwrap().len(), 83);
}

#[test]
fn a_plan_that_gets_faster_does_not_fail_the_check() {
    let mut kernels = exact();
    scale(&mut kernels, "voice-plan", Stage::Modulation, 60);
    assert_eq!(wrong(&kernels), <[String; 0]>::default());
    scale(&mut kernels, "voice-plan", Stage::Modulation, 80);
    assert!(
        wrong(&kernels)
            .iter()
            .all(|line| line.ends_with("too high"))
    );
    assert_eq!(wrong(&kernels).len(), 13);
}

#[test]
fn each_part_that_costs_more_than_the_table_says_is_too_low() {
    for (name, stage) in [
        ("synthesizer-plain", Stage::Synthesizer),
        ("sampler-plain", Stage::Sampler),
        ("sampler", Stage::Sampler),
        ("sampler-stretch", Stage::Sampler),
        ("sampler-stretch-alone", Stage::Sampler),
        ("synthesizer", Stage::Synthesizer),
        ("kit-recordings", Stage::Drums),
        ("kit-models", Stage::Drums),
        ("kit-plain", Stage::Modulation),
        ("hit-kick-moving", Stage::Drums),
        ("hit-hat-moving", Stage::Drums),
        ("insert-eq", Stage::Distortion),
        ("insert-gate", Stage::Distortion),
        ("mixer", Stage::Reverb),
        ("mixer", Stage::Delay),
        ("song-drums", Stage::Drums),
        ("voice-plan-quiet", Stage::Modulation),
    ] {
        let mut kernels = exact();
        scale(&mut kernels, name, stage, 115);
        let wrong = wrong(&kernels);
        assert!(!wrong.is_empty(), "{name}");
        assert!(
            wrong.iter().all(|line| line.ends_with("too low")),
            "{wrong:?}"
        );
    }
}

/// The sum of 4 hits would hide both.
#[test]
fn a_single_hit_and_the_ring_down_are_compared_alone() {
    let mut kernels = exact();
    scale(&mut kernels, "hit-cymbal", Stage::Drums, 70);
    let [first, later] = &wrong(&kernels)[..] else {
        panic!("two figures are wrong");
    };
    assert!(first.starts_with("hit-cymbal-moving, start") && first.ends_with("too high"));
    assert!(later.starts_with("hit-cymbal-moving, later") && later.ends_with("too high"));

    for (name, start) in [
        ("hit-kick-moving", "hit-kick-moving, start"),
        ("hit-hat-moving", "hit-hat-moving, start"),
        ("hit-cowbell-moving", "hit-cowbell-moving, start"),
    ] {
        let mut kernels = exact();
        find(&mut kernels, name).blocks[0][1].1 += 3000;
        let [line] = &wrong(&kernels)[..] else {
            panic!("one figure is wrong");
        };
        assert!(line.starts_with(start) && line.ends_with("too low"));
    }

    let mut kernels = exact();
    let kit = &mut find(&mut kernels, "kit-models").blocks;
    kit[4][1].1 += 3000;
    let [line] = &wrong(&kernels)[..] else {
        panic!("one figure is wrong");
    };
    assert!(line.starts_with("kit-models, ring-down") && line.ends_with("too low"));
}

/// Another figure of the same kernel would hide each of them.
#[test]
fn the_tail_and_each_part_of_a_ring_down_are_compared_alone() {
    for (kernel, changes, name) in [
        ("sampler-tail", &[(5, 5000)][..], "sampler-tail "),
        (
            "synthesizer-endings",
            &[(2, 2000)],
            "ring-down, end of a voice",
        ),
        (
            "synthesizer-endings",
            &[(4, 2000)],
            "ring-down, two further ends",
        ),
        (
            "synthesizer-endings",
            &[(3, 1000), (4, 1000), (5, 1000)],
            "ring-down, later block",
        ),
    ] {
        let mut kernels = exact();
        let blocks = &mut find(&mut kernels, kernel).blocks;
        for (block, cycles) in changes {
            blocks[*block][0].1 += cycles;
        }
        let [line] = &wrong(&kernels)[..] else {
            panic!("one figure is wrong for {name}: {:?}", wrong(&kernels));
        };
        assert!(
            line.starts_with(name) && line.ends_with("too low"),
            "{line}"
        );
    }
}

#[test]
fn a_line_shows_the_range_that_the_estimate_allows() {
    let mut kernels = exact();
    scale(&mut kernels, "hit-kick", Stage::Drums, 0);
    let figures = compare_cost_table(&kernels).unwrap();
    let kick = figures
        .iter()
        .find(|figure| figure.name() == "hit-kick-moving, later");
    let line = kick.map(CostFigure::to_string).unwrap();
    let words: Vec<&str> = line.split_whitespace().collect();
    let table = running(VoiceKind::Kick).to_string();
    assert_eq!(
        words,
        [
            "hit-kick-moving,",
            "later",
            &table,
            "10000",
            "9800",
            "to",
            "11000",
            "too",
            "high"
        ]
    );
}

#[test]
fn what_is_missing_is_named() {
    for place in 0..exact().len() {
        let mut kernels = exact();
        let missing = kernels.remove(place).name;
        let error = compare_cost_table(&kernels).unwrap_err();
        assert_eq!(error, CostTableError::Kernel(missing));
        assert_eq!(
            error.to_string(),
            format!("the image has no kernel {missing}")
        );
    }
    let mut kernels = exact();
    find(&mut kernels, "mixer").blocks[0].retain(|(stage, _)| *stage != Stage::Delay);
    let error = compare_cost_table(&kernels).unwrap_err();
    assert_eq!(error, CostTableError::Stage("mixer", Stage::Delay));
}
