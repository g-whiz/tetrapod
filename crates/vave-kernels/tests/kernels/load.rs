use vave_kernels::{
    BLOCK_FRAMES, Event, Kernel, Memory,
    load::{CPU0_TRACKS, FullLoad, Stage},
};

const TICKS: usize = BLOCK_FRAMES / vave_dsp::TICK_FRAMES as usize;

type Block = [[f32; BLOCK_FRAMES]; 2];

fn render(blocks: usize, render_tracks: impl Fn(&mut FullLoad)) -> Vec<Block> {
    let mut memory = Memory::new();
    let (load, mut lines) = memory.full_load();
    load.start();
    (0..blocks)
        .map(|_| {
            render_tracks(load);
            let [mut left, mut right] = [[0.0; BLOCK_FRAMES]; 2];
            let (cpu0, cpu1, master) = load.split();
            master.mix([cpu0, cpu1], &mut lines, &mut left, &mut right, &mut |_| {});
            [left, right]
        })
        .collect()
}

fn on_one_core(load: &mut FullLoad) {
    let (cpu0, cpu1, _) = load.split();
    for track in cpu0.iter_mut().chain(cpu1) {
        track.render(&mut |_| {});
    }
}

fn on_two_cores(load: &mut FullLoad) {
    let (cpu0, cpu1, _) = load.split();
    std::thread::scope(|scope| {
        for tracks in [cpu0, cpu1] {
            scope.spawn(|| {
                for track in tracks {
                    track.render(&mut |_| {});
                }
            });
        }
    });
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

fn events(name: &str) -> Vec<Event> {
    let kernel = Kernel::ALL
        .into_iter()
        .find(|kernel| kernel.name() == name)
        .unwrap();
    let mut events = Vec::new();
    kernel.trace(&mut Memory::new(), &mut |event| events.push(event));
    events
}

fn count(events: &[Event], stage: Stage) -> usize {
    events
        .iter()
        .filter(|event| **event == Event::StageEnd(stage))
        .count()
}

#[test]
fn two_cores_give_the_same_sound_as_one() {
    assert_eq!(render(40, on_one_core), render(40, on_two_cores));
}

#[test]
fn the_load_stays_loud_and_finite() {
    let blocks = render(3000, on_one_core);
    for (number, block) in blocks.iter().enumerate() {
        let peak = block
            .as_flattened()
            .iter()
            .fold(0.0, |peak: f32, sample| peak.max(sample.abs()));
        assert!(block.as_flattened().iter().all(|sample| sample.is_finite()));
        assert!(
            (0.01..8.0).contains(&peak),
            "block {number} has the peak {peak}"
        );
    }
}

#[test]
fn every_track_sounds_and_no_two_are_alike() {
    let mut memory = Memory::new();
    let (load, _) = memory.full_load();
    load.start();
    for _ in 0..8 {
        on_one_core(load);
    }
    let (cpu0, cpu1, _) = load.split();
    assert_eq!((cpu0.len(), cpu1.len()), (CPU0_TRACKS, 4 - CPU0_TRACKS));
    let outputs: Vec<_> = cpu0
        .iter()
        .chain(&*cpu1)
        .map(vave_kernels::load::Track::output)
        .collect();
    for (number, (left, right)) in outputs.iter().enumerate() {
        assert!(
            left.iter().chain(*right).any(|sample| sample.abs() > 1e-4),
            "track {number}"
        );
        assert!(
            outputs[..number]
                .iter()
                .all(|other| bits(other.0) != bits(*left)),
            "track {number}"
        );
    }
}

#[test]
fn both_shares_together_have_the_stages_of_the_whole() {
    check_shares(["load", "load-cpu0", "load-cpu1"], [1, 2, 1]);
    check_shares(["load-busy", "load-busy-cpu0", "load-busy-cpu1"], [1, 1, 2]);
}

/// Checks the stages of a load with these numbers of tracks of each instrument.
fn check_shares(names: [&str; 3], [breaks, drums, synthesizer]: [usize; 3]) {
    let [whole, cpu0, cpu1] = names.map(events);
    for (stage, per_block) in [
        (Stage::Modulation, 4 * TICKS),
        (Stage::Breaks, breaks * TICKS),
        (Stage::Drums, drums * TICKS),
        (Stage::Synthesizer, synthesizer * TICKS),
        (Stage::Distortion, 4 * TICKS),
        (Stage::Compressor, 4 * TICKS),
        (Stage::Eq, 4 * TICKS),
        (Stage::Channel, 4 * TICKS),
        (Stage::Mix, 1),
        (Stage::Delay, 1),
        (Stage::Reverb, 1),
        (Stage::MasterEq, 1),
        (Stage::MasterCompressor, 1),
        (Stage::Limiter, 1),
    ] {
        assert_eq!(count(&whole, stage), 8 * per_block, "{stage:?}");
        assert_eq!(
            count(&cpu0, stage) + count(&cpu1, stage),
            8 * per_block,
            "{stage:?}"
        );
    }
}

#[test]
fn the_busy_load_sounds_different_from_the_slowest_one() {
    for (busy, slowest) in [
        ("load-busy", "load"),
        ("load-busy-cpu0", "load-cpu0"),
        ("load-busy-cpu1", "load-cpu1"),
    ] {
        assert_ne!(events(busy), events(slowest), "{busy}");
    }
}

#[test]
fn a_scene_and_a_changed_connection_change_the_values() {
    for (usual, changed) in [
        ("mod-load", "mod-load-scene"),
        ("mod-dense", "mod-dense-scene"),
    ] {
        assert_ne!(events(usual), events(changed), "{changed}");
    }
}
