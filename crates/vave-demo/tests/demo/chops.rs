//! The settings of a chop that sounds while a knob turns them.

use vave_ui::{Button, Event, Knob, Session};

use super::{
    Control, Frame, Interface, Key, SECOND, Time, fill_with_demo, first_difference, sound, tap,
};

const BLOCK: usize = 128;
/// A cycle of the usual length, which has 48 ticks, and the frames of a tick.
const CYCLE: usize = 48 * TICK;
const TICK: usize = 32;

/// A page of a chop, from 1 to 4, a knob on it, and its detents.
type Turn = (u8, Knob, i8);

/// Whether the key of the chop is still down when a knob turns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChopKey {
    Held,
    Released,
}

/// Turns a free chop to its longest length and does what `before` says while it is silent. Then
/// plays it with its key for 20 blocks, turns the last knob, and returns the sound from one block
/// before the turn on.
fn play_turned(before: &[Turn], key: ChopKey, (page, knob, detents): Turn) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut interface = Interface::new();
    let mut send = |session: &mut Session, event| {
        interface.handle(event, session, Time::from_millis(0));
    };
    send(&mut session, Event::Turn(Knob::Select, 1));
    tap(&mut |event| send(&mut session, event), Button::Edit);
    let free = [(2, Knob::One, 2), (2, Knob::Four, 60)];
    let mut present = 0;
    for (page, knob, detents) in free.iter().chain(before).chain([&(page, knob, 0)]) {
        while present != *page {
            let is_up = *page > present;
            present = if is_up { present + 1 } else { present - 1 };
            let way = if is_up {
                Button::OctaveUp
            } else {
                Button::OctaveDown
            };
            tap(&mut |event| send(&mut session, event), way);
        }
        send(&mut session, Event::Turn(*knob, *detents));
    }
    sound.render(&mut session, &mut vec![[0; 2]; SECOND]);
    let control = Control::Key(Key::white(0).unwrap());
    send(&mut session, Event::Press(control));
    let mut before_turn = [[0; 2]; BLOCK];
    for _ in 0..20 {
        sound.render(&mut session, &mut before_turn);
    }
    if key == ChopKey::Released {
        send(&mut session, Event::Release(control));
        for _ in 0..4 {
            sound.render(&mut session, &mut before_turn);
        }
    }
    send(&mut session, Event::Turn(knob, detents));
    let mut frames = vec![[0; 2]; SECOND];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    [&before_turn[..], &frames].concat()
}

/// What a turn changes, which decides when it is heard and how the sound may differ at first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// A gain, which moves in a ramp from the next tick on.
    Gain,
    /// The speed at which the recording is read, from the next tick on.
    Reading,
    /// The place in the recording or the length of a piece, from the next cycle on.
    NextCycle,
}

/// The effective level of each channel of a turned sound, compared with the one without the turn.
type Levels = [f64; 2];

/// The name of a value, the turns before the chop starts, the key while the last knob turns, that
/// turn, what it changes, and how the chop goes on.
type Case<'a> = (
    &'a str,
    &'a [Turn],
    ChopKey,
    Turn,
    Change,
    fn(Levels) -> bool,
);

fn levels(turned: &[Frame], as_before: &[Frame]) -> Levels {
    let energy = |frames: &[Frame], channel: usize| {
        let squares = frames.iter().map(|frame| f64::from(frame[channel]).powi(2));
        squares.sum::<f64>()
    };
    [0, 1].map(|channel| (energy(turned, channel) / energy(as_before, channel)).sqrt())
}

/// Returns the largest step from one frame to the next.
fn largest_step(frames: &[Frame]) -> i32 {
    let steps = frames.windows(2).map(|pair| {
        let [[left, right], [next_left, next_right]] = [pair[0], pair[1]];
        (next_left - left).abs().max((next_right - right).abs())
    });
    steps.max().unwrap()
}

#[test]
fn a_chop_that_sounds_follows_each_of_its_knobs_without_a_jump() {
    use Change::{Gain, NextCycle, Reading};
    use ChopKey::{Held, Released};

    let envelope = (4, Knob::One, 1);
    let long_attack = [envelope, (4, Knob::Three, 90)];
    let long_release = [envelope, (4, Knob::Four, 90)];
    let is_quieter: fn(Levels) -> bool =
        |levels| levels.iter().all(|level| (0.5..0.95).contains(level));
    let is_further_right: fn(Levels) -> bool = |[left, right]| left < 0.98 && right > 1.02;
    let has_ended: fn(Levels) -> bool = |levels| levels.iter().all(|level| *level < 0.01);
    let goes_on: fn(Levels) -> bool = |levels| levels.iter().all(|level| *level > 0.2);
    let cases: [Case<'_>; 10] = [
        ("speed", &[], Held, (2, Knob::One, -1), NextCycle, goes_on),
        ("pitch", &[], Held, (2, Knob::Two, -2), Reading, goes_on),
        ("level", &[], Held, (1, Knob::Three, -2), Gain, is_quieter),
        ("pan", &[], Held, (1, Knob::Four, 2), Gain, is_further_right),
        (
            "cycle",
            &[],
            Held,
            (2, Knob::Three, -12),
            NextCycle,
            goes_on,
        ),
        (
            "length",
            &[],
            Held,
            (2, Knob::Four, -12),
            NextCycle,
            goes_on,
        ),
        ("mode", &[], Released, envelope, Gain, has_ended),
        ("fade-out", &[], Held, (4, Knob::Two, 100), Gain, is_quieter),
        (
            "attack",
            &long_attack,
            Held,
            (4, Knob::Three, -2),
            Gain,
            goes_on,
        ),
        (
            "release",
            &long_release,
            Released,
            (4, Knob::Four, -2),
            Gain,
            goes_on,
        ),
    ];
    for (name, before, key, turn, change, is_expected) in cases {
        let (page, knob, _) = turn;
        let as_before = play_turned(before, key, (page, knob, 0));
        let turned = play_turned(before, key, turn);
        let latest = if change == NextCycle { 2 * CYCLE } else { TICK };
        let first = first_difference(&turned, &as_before).unwrap();
        assert!(
            (BLOCK..=BLOCK + latest).contains(&first),
            "{name} is heard from frame {first} on"
        );
        let steps = |ticks: usize| {
            let window = first - 1..first + ticks * TICK;
            let [turned, as_before] = [&turned, &as_before].map(|frames| &frames[window.clone()]);
            let pairs = turned.iter().zip(as_before);
            let difference: Vec<_> = pairs
                .map(|(turned, before)| [turned[0] - before[0], turned[1] - before[1]])
                .collect();
            [turned, as_before, &difference].map(largest_step)
        };
        if change == Gain {
            let [_, as_before, difference] = steps(1);
            assert!(
                5 * difference < as_before,
                "{name} jumps by {difference}, and the sound by {as_before}"
            );
        } else {
            let [turned, as_before, _] = steps(4);
            assert!(
                turned < 2 * as_before,
                "{name} jumps by {turned}, and by {as_before} without the turn"
            );
        }
        let late = BLOCK + 4_000..BLOCK + 6_000;
        let levels = levels(&turned[late.clone()], &as_before[late]);
        assert!(is_expected(levels), "{name} plays on with {levels:?}");
    }
}
