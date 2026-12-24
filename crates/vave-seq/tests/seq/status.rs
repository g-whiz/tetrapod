use vave_seq::{
    ClipId, ClipPosition, ClipSettings, ClipSwing, Command, Edit, Launch, LaunchQuantization,
    Sequencer, StepCount, StepLength, Swing, SwingGrid, Tempo, TrackStatus,
};

use crate::{
    random::Random,
    stage::{Stage, clip, note, track},
};

const STEP_LENGTHS: [StepLength; 7] = [
    StepLength::Quarter,
    StepLength::Eighth,
    StepLength::EighthTriplet,
    StepLength::Sixteenth,
    StepLength::SixteenthTriplet,
    StepLength::ThirtySecond,
    StepLength::ThirtySecondTriplet,
];

fn status(stage: &Stage, on: u8) -> TrackStatus {
    stage.sequencer.status().track(track(on))
}

fn position(stage: &Stage, on: u8) -> ClipPosition {
    status(stage, on).position().unwrap()
}

fn set_up_clip(stage: &mut Stage, on: u8, steps: u8, length: StepLength, swing: ClipSwing) {
    let settings = ClipSettings::new(StepCount::new(steps).unwrap(), length, swing);
    stage.edit(Edit::Settings(ClipId::new(track(on), clip(0)), settings));
    stage.add_notes(on, 0, (0..steps).map(|step| note(step, 1, step)));
}

/// Returns the pulses from the start of the song to a frame at a constant tempo.
fn pulses_at(frame: u32, tempo: Tempo) -> u32 {
    let units = u64::from(frame) * 17 * u64::from(tempo.hundredths());
    u32::try_from(units / 4_687_500).unwrap()
}

/// Returns the first frame at or after a pulse at a constant tempo.
fn frame_of(pulse: u32, tempo: Tempo) -> u32 {
    let units = u64::from(pulse) * 4_687_500;
    u32::try_from(units.div_ceil(17 * u64::from(tempo.hundredths()))).unwrap()
}

#[test]
fn the_step_is_the_one_whose_notes_played_last() {
    let mut random = Random::new(0x5eed_0007);
    for round in 0..40_usize {
        let mut stage = Stage::new();
        let grid = random.item(&[SwingGrid::Eighth, SwingGrid::Sixteenth]);
        let swing = Swing::new(grid, 50 + random.byte_below(26)).unwrap();
        stage.sequencer.command(Command::Swing(swing));
        let off = Command::Quantization(LaunchQuantization::Off);
        stage.sequencer.command(off);
        stage.sequencer.command(Command::Start);
        let steps = [0; 4].map(|_: u8| 1 + random.byte_below(64));
        for (on, steps) in (0..4).zip(steps) {
            let length = STEP_LENGTHS[(round + usize::from(on)) % 7];
            let clip_swing = random.item(&[ClipSwing::Follows, ClipSwing::Ignores]);
            set_up_clip(&mut stage, on, steps, length, clip_swing);
            stage.blocks(random.below(40));
            stage.launch(on, 0);
        }
        stage.block();
        let mut last = [0; 4];
        let mut before = [0, 1, 2, 3].map(|on| position(&stage, on));
        for block in 0..400 {
            if block % 50 == 0 {
                stage.sequencer.command(Command::Tempo(random.tempo()));
            }
            let shown = [0, 1, 2, 3].map(|on| position(&stage, on));
            let now = stage.frame;
            let played = stage.block();
            for (on, played) in played.iter().enumerate() {
                let notes = played.notes();
                let number = |note: Option<&(u32, i32)>| note.map(|(_, number)| *number);
                let at_start = notes.iter().rfind(|(frame, _)| *frame == now);
                last[on] = number(at_start).unwrap_or(last[on]);
                let step = i32::from(shown[on].step().number());
                if block > 0 && (last[on] != 0 || block > 200) {
                    assert_eq!(step, last[on], "round {round}, block {block}, track {on}");
                }
                last[on] = number(notes.last()).unwrap_or(last[on]);

                let progress = f64::from(shown[on].progress().steps()) / 32_768.0;
                let in_steps = progress * f64::from(steps[on]) - f64::from(step);
                assert!((-0.01..1.0).contains(&in_steps), "{in_steps}");
                if before[on].step() == shown[on].step() && steps[on] > 1 {
                    assert!(before[on].progress() <= shown[on].progress());
                }
            }
            before = shown;
        }
    }
}

#[test]
fn the_progress_without_swing_is_the_exact_part_of_the_clip() {
    let tempo = Tempo::new(17_321).unwrap();
    for (steps, length) in [
        (1, StepLength::ThirtySecondTriplet),
        (3, StepLength::Sixteenth),
        (16, StepLength::Sixteenth),
        (64, StepLength::Quarter),
    ] {
        let mut stage = Stage::new();
        set_up_clip(&mut stage, 0, steps, length, ClipSwing::Follows);
        stage.sequencer.command(Command::Tempo(tempo));
        stage.play(1);
        let step_length = u32::from(length.pulses());
        let clip_length = u32::from(steps) * step_length;
        for _ in 0..9_000 {
            stage.block();
            let passed = pulses_at(stage.frame, tempo) % clip_length;
            let shown = position(&stage, 0);
            let progress = u64::from(passed) * 32_768 / u64::from(clip_length);
            assert_eq!(u64::from(shown.progress().steps()), progress);
            assert_eq!(u32::from(shown.step().number()), passed / step_length);
        }
    }
}

#[test]
fn a_clip_that_waits_for_its_delayed_first_step_stays_at_its_start() {
    let mut stage = Stage::new();
    set_up_clip(&mut stage, 0, 16, StepLength::Sixteenth, ClipSwing::Follows);
    let swing = Swing::new(SwingGrid::Sixteenth, 75).unwrap();
    stage.sequencer.command(Command::Swing(swing));
    let off = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(off);
    stage.sequencer.command(Command::Start);
    stage.blocks(20);
    stage.launch(0, 0);
    let mut waited = 0;
    while stage.block()[0].starts.is_empty() {
        let shown = position(&stage, 0);
        assert_eq!((shown.step().number(), shown.progress().steps()), (0, 0));
        waited += 1;
    }
    assert!(waited > 5);
}

#[test]
fn the_pulses_until_a_launch_lead_to_the_frame_of_its_first_note() {
    let tempo = Tempo::new(13_337).unwrap();
    for quantization in [
        LaunchQuantization::Off,
        LaunchQuantization::Sixteenth,
        LaunchQuantization::Quarter,
        LaunchQuantization::Bar,
        LaunchQuantization::FourBars,
    ] {
        for blocks in [1, 2, 63, 700] {
            let mut stage = Stage::new();
            stage.add_notes(1, 2, [note(0, 1, 60)]);
            stage.sequencer.command(Command::Tempo(tempo));
            stage.play(1);
            stage.sequencer.command(Command::Quantization(quantization));
            stage.blocks(blocks);
            assert_eq!(status(&stage, 1).pulses_until_launch(), None);
            stage.launch(1, 2);
            let mut expected = Vec::new();
            let start = loop {
                let shown = status(&stage, 1);
                assert_eq!(shown.waiting(), Launch::Start(clip(2)));
                assert_eq!((shown.clip(), shown.position()), (None, None));
                let pulses = shown.pulses_until_launch().unwrap();
                expected.push(frame_of(pulses_at(stage.frame, tempo) + pulses, tempo));
                if let [_, played, ..] = stage.block()
                    && let Some((frame, _)) = played.starts.first()
                {
                    break *frame;
                }
            };
            assert!(expected.iter().all(|frame| *frame == start), "{expected:?}");
            let shown = status(&stage, 1);
            assert_eq!(shown.clip(), Some(clip(2)));
            assert_eq!(shown.waiting(), Launch::Keep);
            assert_eq!(shown.pulses_until_launch(), None);
        }
    }
}

#[test]
fn a_stopped_song_has_clips_and_launches_but_no_times() {
    let mut stage = Stage::new();
    let shown = stage.sequencer.status();
    assert!(!shown.is_running());
    assert_eq!(shown.track(track(3)).clip(), None);
    stage.play(1);
    stage.blocks(100);
    assert!(stage.sequencer.status().is_running());
    stage.launch(1, 3);
    let stop = Command::Launch(track(2), Launch::Stop);
    stage.sequencer.command(stop);
    assert_eq!(status(&stage, 2).waiting(), Launch::Stop);
    stage.sequencer.command(Command::Stop);
    stage.blocks(100);
    assert!(!stage.sequencer.status().is_running());
    let [first, second] = [status(&stage, 0), status(&stage, 1)];
    assert_eq!((first.clip(), first.position()), (Some(clip(0)), None));
    assert_eq!(first.waiting(), Launch::Keep);
    assert_eq!(second.waiting(), Launch::Start(clip(3)));
    assert_eq!(second.pulses_until_launch(), None);
}

#[test]
fn a_reset_empties_the_status_at_once() {
    let mut stage = Stage::new();
    stage.play(3);
    stage.blocks(100);
    stage.launch(1, 3);
    stage.sequencer.reset();
    assert_eq!(stage.sequencer.status(), Sequencer::new().status());
    stage.blocks(3);
    assert_eq!(stage.sequencer.status(), Sequencer::new().status());
}

#[test]
fn a_start_shows_no_old_position_before_its_block() {
    let mut stage = Stage::new();
    stage.play(1);
    stage.blocks(100);
    stage.launch(1, 3);
    stage.sequencer.command(Command::Start);
    let [first, second] = [status(&stage, 0), status(&stage, 1)];
    assert_eq!((first.clip(), first.position()), (Some(clip(0)), None));
    assert_eq!(first.waiting(), Launch::Keep);
    assert_eq!(second.pulses_until_launch(), Some(0));
    stage.block();
    assert_eq!(position(&stage, 0).step().number(), 0);
    assert_eq!(status(&stage, 1).clip(), Some(clip(3)));
}
