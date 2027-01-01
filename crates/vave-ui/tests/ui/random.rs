//! Random presses that overlap, turns, and playback in the step editors.

use vave_seq::{Command, Note, StepCount};
use vave_ui::{Button, Control, Knob, Screen};

use crate::stage::{Stage, black, button, clip, white};

const ROUNDS: u32 = 24;
const EVENTS: u32 = 120;
const BUTTONS: [Button; 7] = [
    Button::OctaveDown,
    Button::OctaveUp,
    Button::Edit,
    Button::Home,
    Button::Seq,
    Button::Play,
    Button::Glo,
];
const KNOBS: [Knob; 7] = [
    Knob::Select,
    Knob::Select,
    Knob::Presets,
    Knob::One,
    Knob::Two,
    Knob::Three,
    Knob::Four,
];

pub(crate) struct Random(pub(crate) u32);

impl Random {
    pub(crate) fn below(&mut self, end: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % end
    }

    fn of<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(1 << 24) as usize % values.len()]
    }
}

/// Returns the length and the notes of every clip.
fn song(stage: &Stage) -> Vec<(StepCount, Vec<Note>)> {
    let clips = (0..4).flat_map(|on| (0..4).map(move |place| (on, place)));
    clips
        .map(|(on, place)| {
            let steps = stage
                .session
                .song()
                .clip(clip(on, place))
                .settings()
                .steps();
            let mut notes = stage.raw_notes(on, place);
            notes.sort_by_key(|note| (note.step(), format!("{:?}", note.pitch())));
            (steps, notes)
        })
        .collect()
}

/// Goes back, or forward, by at most `most` steps, as far as the lights promise. Returns the
/// number of steps.
fn go(stage: &mut Stage, way: Button, most: usize) -> usize {
    let mut steps = 0;
    stage.press(button(Button::Glo));
    while steps < most && stage.is_lit(button(way)) {
        stage.tap(button(way));
        steps += 1;
    }
    stage.release(button(Button::Glo));
    steps
}

#[test]
fn the_step_editors_stay_whole_under_random_events() {
    let keys = (0..16).map(white).chain((0..11).map(black));
    let controls: Vec<Control> = keys.chain(BUTTONS.map(button)).collect();
    for round in 0..ROUNDS {
        let mut random = Random(round);
        let mut stage = Stage::new();
        let on = u8::try_from(round % 4).unwrap();
        stage.open(on, 0);
        let empty = song(&stage);
        for event in 0..EVENTS {
            let down = stage.held.clone();
            match random.below(10) {
                0..4 => {
                    let control = random.of(&controls);
                    if !down.contains(&control) {
                        stage.press(control);
                    }
                }
                4..7 if !down.is_empty() => stage.release(random.of(&down)),
                7..9 => {
                    let detents = i8::try_from(random.below(19)).unwrap() - 9;
                    stage.turn(random.of(&KNOBS), detents);
                }
                _ => stage.play(random.below(400)),
            }
            if stage.interface.screen() == Screen::Overview && stage.held.is_empty() {
                stage.open(on, 0);
            }
            if random.below(6) == 0 {
                stage.draw();
                let is_same = stage.drawn_from(0) == stage.display;
                assert!(is_same, "round {round}, event {event}");
            }
        }
        for control in stage.held.clone() {
            stage.release(control);
        }
        stage.session.command(Command::Stop);
        stage.wait(1_000);
        stage.tap(button(Button::Home));
        stage.play(300);
        assert_eq!(stage.sounding(), [], "round {round}");

        let last = song(&stage);
        let steps = go(&mut stage, Button::OctaveDown, usize::MAX);
        assert_eq!(song(&stage), empty, "round {round}: {steps} steps back");
        assert_eq!(go(&mut stage, Button::OctaveUp, steps), steps);
        assert_eq!(song(&stage), last, "round {round}: {steps} steps forward");
    }
}
