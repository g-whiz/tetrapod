use vave_engine::TrackAudio;
use vave_mod::Norm;
use vave_seq::{Command, RecordSettings, TRACKS, Tempo};

use super::stage::{BLOCK, Stage, track};

/// The clicks of a count-in, each as its first frame and whether it is accented, and the left
/// channel of the output.
type CountIn = (Vec<(usize, bool)>, Vec<f64>);

fn count_in(hundredths: u16) -> CountIn {
    let mut stage = Stage::new();
    stage.set(6, Norm::ONE);
    stage.warm_up();
    let tempo = Tempo::new(hundredths).unwrap();
    let settings = RecordSettings::DEFAULT.with_count_in(true);
    for command in [
        Command::Tempo(tempo),
        Command::RecordSettings(settings),
        Command::Record(track(0)),
        Command::Start,
    ] {
        stage.sequencer.command(command);
    }
    let (mut clicks, mut output) = (Vec::new(), Vec::new());
    for block in 0.. {
        let left = *stage.render([&TrackAudio::SILENT; TRACKS]).left();
        output.extend(left.map(f64::from));
        if let Some(click) = stage.click() {
            let frame = block * BLOCK + usize::from(click.frame().number());
            clicks.push((frame, click.is_accented()));
        }
        if clicks
            .last()
            .is_some_and(|(frame, _)| clicks.len() == 4 && output.len() > frame + 6_000)
        {
            break;
        }
    }
    (clicks, output)
}

fn loudest(samples: &[f64]) -> f64 {
    samples
        .iter()
        .fold(0.0, |loudest, sample| sample.abs().max(loudest))
}

/// Converts a time at 750,000 / 17 frames per second.
const fn frames(millis: usize) -> usize {
    millis * 750 / 17
}

/// Returns the first frame of a click in the output, which its sine begins at 0.
fn onset(output: &[f64], from: usize) -> usize {
    from + output[from..]
        .iter()
        .position(|sample| sample.abs() > 0.02)
        .unwrap()
}

#[test]
fn a_click_starts_in_its_frame_of_the_block() {
    let mut places = Vec::new();
    let mut delays = Vec::new();
    for hundredths in [9_700, 12_300, 14_100] {
        let (clicks, output) = count_in(hundredths);
        for (frame, is_accented) in clicks {
            places.push(frame % BLOCK);
            if !is_accented {
                delays.push(onset(&output, frame) - frame);
            }
        }
    }
    places.sort_unstable();
    places.dedup();
    assert!(places.len() > 6, "{places:?}");
    assert!(delays.iter().all(|delay| *delay == delays[0]), "{delays:?}");
    assert!(delays[0] < 64, "{delays:?}");
}

#[test]
fn the_first_beat_of_a_bar_is_higher() {
    let (clicks, output) = count_in(12_000);
    let accents: Vec<_> = clicks.iter().map(|(_, is_accented)| *is_accented).collect();
    assert_eq!(accents, [true, false, false, false]);
    for (frame, is_accented) in clicks {
        let first = onset(&output, frame);
        let part = &output[first..first + frames(20)];
        let crossings = part
            .windows(2)
            .filter(|pair| pair[0] * pair[1] < 0.0)
            .count();
        let expected = if is_accented { 59..=61 } else { 39..=41 };
        assert!(expected.contains(&crossings), "{crossings} in 20 ms");
    }
}

/// Compares the steps between the frames, because the slow answer of the DC blocker to the start
/// of the sine outlasts the click.
#[test]
fn a_click_falls_to_a_hundredth_in_40_ms_and_ends_after_70() {
    let (clicks, output) = count_in(12_000);
    let steps: Vec<f64> = output.windows(2).map(|pair| pair[1] - pair[0]).collect();
    for (frame, _) in clicks {
        let first = onset(&output, frame);
        let peak = loudest(&output[first..first + frames(1)]);
        assert!((0.2..0.26).contains(&peak), "{peak}");
        let around = |millis: usize| loudest(&steps[first + frames(millis)..][..frames(1)]);
        let start = around(0);
        let ratio = around(40) / start;
        assert!((0.008..0.012).contains(&ratio), "{ratio}");
        let (before, after) = (around(66) / start, around(70) / start);
        assert!(before > 3e-4 && after < 1e-5, "{before} and {after}");
    }
}

/// The largest step between two frames of a sine of 1,500 Hz with a peak of 0.25 is 0.0535.
#[test]
fn a_click_goes_on_across_the_blocks_without_a_jump() {
    let (_, output) = count_in(12_000);
    let steps = output.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    let largest = steps.fold(0.0, f64::max);
    assert!((0.03..0.054).contains(&largest), "{largest}");
}
