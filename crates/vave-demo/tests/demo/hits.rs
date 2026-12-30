//! The sound of the types and the engines that PRESETS and ALGORITHM choose for a hit.

use vave_ui::{Button, Event, Knob, Session};

use super::{
    Control, Frame, Interface, KNOBS, Key, SECOND, Time, first_difference, peak, play_keys, sound,
    tap,
};

/// Opens the first screen of the drums, lets the sound of a new session fade in, does what
/// `change` does, and plays a hit with its key. A preview of the change has ended before the key.
fn play_hit(hit: u8, change: impl FnOnce(&mut dyn FnMut(Event))) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    tap(
        &mut |event| interface.handle(event, &mut session, time),
        Button::Edit,
    );
    sound.render(&mut session, &mut vec![[0; 2]; SECOND / 2]);
    change(&mut |event| interface.handle(event, &mut session, time));
    sound.render(&mut session, &mut vec![[0; 2]; 8 * SECOND]);
    let key = Control::Key(Key::white(hit).unwrap());
    interface.handle(Event::Press(key), &mut session, time);
    let mut frames = vec![[0; 2]; SECOND / 4];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

/// The number of engines that have a sound for each type.
const ENGINES: [i8; 10] = [3, 4, 3, 3, 3, 3, 3, 3, 2, 2];

fn choose(send: &mut dyn FnMut(Event), hit: i8, kind: i8, engine: i8) {
    send(Event::Turn(Knob::Select, hit));
    for (knob, detents) in [(Knob::Presets, kind), (Knob::Algorithm, engine)] {
        send(Event::Turn(knob, -100));
        for _ in 0..detents {
            send(Event::Turn(knob, 1));
        }
    }
}

#[test]
fn every_type_sounds_with_each_of_its_engines_and_differs_from_the_others() {
    let mut heard: Vec<Vec<Frame>> = Vec::new();
    for (kind, engines) in (0..).zip(ENGINES) {
        for engine in 0..engines {
            let frames = play_hit(2, |send| choose(send, 2, kind, engine));
            let peak = peak(&frames);
            assert!(peak > 1 << 19, "type {kind}, engine {engine}: {peak}");
            assert!(!heard.contains(&frames), "type {kind}, engine {engine}");
            heard.push(frames);
        }
    }
    assert_eq!(heard.len(), 29);
}

/// The FM claves have no noise, which differs from one hit to the next.
#[test]
fn the_undo_of_a_sound_brings_the_old_one_back() {
    let play = |changes: usize| {
        play_hit(1, |send| {
            choose(send, 1, 8, 1);
            send(Event::Turn(Knob::Four, 3));
            for knob in [Knob::Presets, Knob::Algorithm].into_iter().take(changes) {
                send(Event::Turn(knob, -3));
            }
            send(Event::Press(Control::Button(Button::Glo)));
            for _ in 0..changes {
                tap(send, Button::OctaveDown);
            }
            send(Event::Release(Control::Button(Button::Glo)));
        })
    };
    let expected = play(0);
    assert!(peak(&expected) > 1 << 19);
    assert_eq!(first_difference(&play(2), &expected), None);
}

#[test]
fn every_value_on_the_pages_of_the_engines_without_a_machine_is_heard() {
    let play = |engine: i8, page: u8, knob: Knob, detents: i8| {
        play_keys(0, &[1], SECOND / 16, |send| {
            choose(send, 1, 1, engine);
            tap(send, Button::Edit);
            for _ in 1..page {
                tap(send, Button::OctaveUp);
            }
            send(Event::Turn(knob, detents));
        })
    };
    let mut wrong = Vec::new();
    for (engine, count) in [(2, 4), (3, 2)] {
        for (page, knob) in (1..=count).flat_map(|page| KNOBS.map(|knob| (page, knob))) {
            let is_free = match knob {
                Knob::One => page == count,
                Knob::Three => page >= count - 1,
                _ => false,
            };
            let unchanged = play(engine, page, knob, 0);
            let is_same = [-9, 9].map(|detents| play(engine, page, knob, detents) == unchanged);
            if (is_same == [true; 2]) != is_free {
                wrong.push((engine, page, knob));
            }
        }
    }
    assert_eq!(wrong, []);
}

/// Plays a clip with one hit, and changes the sound of this hit 50 ms after it began.
fn play_change(hit: u8, change: impl FnOnce(&mut dyn FnMut(Event))) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    let mut send = |event| interface.handle(event, &mut session, time);
    let key = |number| Control::Key(Key::white(number).unwrap());
    send(Event::Press(key(0)));
    tap(&mut send, Button::Edit);
    send(Event::Release(key(0)));
    send(Event::Turn(Knob::Select, hit.cast_signed()));
    send(Event::Press(key(0)));
    send(Event::Release(key(0)));
    tap(&mut send, Button::Home);
    tap(&mut send, Button::Edit);
    sound.render(&mut session, &mut vec![[0; 2]; SECOND / 2]);
    let mut send = |event| interface.handle(event, &mut session, time);
    tap(&mut send, Button::Play);
    let mut before = vec![[0; 2]; SECOND / 20 / 128 * 128];
    sound.render(&mut session, &mut before);
    change(&mut |event| interface.handle(event, &mut session, time));
    let mut after = vec![[0; 2]; 5 * SECOND / 2];
    sound.render(&mut session, &mut after);
    assert!(!sound.take_refusal());
    [before, after].concat()
}

#[test]
fn a_sounding_hit_ends_as_it_began_and_the_next_one_has_the_new_sound() {
    for hit in 0..8 {
        let expected = play_change(hit, |_| {});
        assert!(peak(&expected[..SECOND / 20]) > 1 << 17, "hit {hit}");
        let last_type = hit == 7;
        for (knob, detents) in [
            (Knob::Presets, if last_type { -1 } else { 1 }),
            (Knob::Algorithm, 1),
        ] {
            let changed = play_change(hit, |send| send(Event::Turn(knob, detents)));
            let difference = first_difference(&expected, &changed).unwrap();
            assert!(
                difference > 3 * SECOND / 2,
                "hit {hit}, {knob:?}: {difference}"
            );
        }
    }
}
