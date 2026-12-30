//! The insert effects, the delay, and the reverb, from the controls of the screens to the sound.

use vave_demo::Frame;
use vave_seq::{ClipIndex, Command, Launch, TrackIndex};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Picture, Session, Time, fill_with_demo,
};

use crate::{SECOND, peak, sound};

/// Returns what the pads or the drums play while the screens change their effects. `before`
/// leads to the sound of the first second, and `after` changes it for the next one.
fn play_with_effects(track: i8, before: &[Event], after: &[Event]) -> [Vec<Frame>; 2] {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    session.set_breaks(sound.breaks());
    fill_with_demo(&mut session).unwrap();
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    let fx = Control::Button(Button::Fx);
    let open = [
        Event::Turn(Knob::Select, track),
        Event::Press(fx),
        Event::Release(fx),
    ];
    let number = u8::try_from(track).unwrap();
    let launch = Launch::Start(ClipIndex::new(0).unwrap());
    session.command(Command::Launch(TrackIndex::new(number).unwrap(), launch));
    session.command(Command::Start);
    let mut open = open.as_slice();
    let frames = [before, after].map(|events| {
        for event in open.iter().chain(events) {
            interface.handle(*event, &mut session, time);
        }
        open = &[];
        let mut frames = vec![[0; 2]; SECOND];
        sound.render(&mut session, &mut frames);
        frames
    });
    assert!(!sound.take_refusal());
    frames
}

fn tapped(button: Button) -> [Event; 2] {
    let control = Control::Button(button);
    [Event::Press(control), Event::Release(control)]
}

#[test]
fn a_value_of_each_kind_of_effect_changes_the_sound() {
    let turns = [
        (Knob::Two, -60),
        (Knob::One, 40),
        (Knob::One, 30),
        (Knob::One, -90),
        (Knob::One, 127),
        (Knob::Two, 40),
    ];
    for (kind, (knob, detents)) in (1..).zip(turns) {
        let mut setup = vec![Event::Turn(Knob::Algorithm, kind)];
        setup.extend(tapped(Button::Edit));
        let [_, plain] = play_with_effects(0, &setup, &[]);
        let [_, turned] = play_with_effects(0, &setup, &[Event::Turn(knob, detents)]);
        assert!(peak(&turned) > 0, "kind {kind} is silent");
        assert!(plain != turned, "kind {kind} ignores its knob");
        let mut off = tapped(Button::Home).to_vec();
        off.push(Event::Turn(Knob::Four, -1));
        let mut turned_off = vec![Event::Turn(knob, detents)];
        turned_off.extend(off);
        let [_, off] = play_with_effects(0, &setup, &turned_off);
        let [_, empty] = play_with_effects(0, &[], &[]);
        let rest = SECOND / 2;
        assert!(off[rest..] != turned[rest..], "kind {kind} has no switch");
        let left = empty[rest..].as_flattened().iter();
        let left = left.zip(off[rest..].as_flattened());
        let left = left.map(|(empty, off)| (empty - off).abs()).max();
        assert!(
            left.unwrap() < peak(&empty) / 50,
            "kind {kind} is heard while it is off, beyond its echoes: {left:?}"
        );
    }
}

#[test]
fn a_setting_of_the_delay_and_of_the_reverb_changes_the_sound() {
    let mixer = Control::Key(Key::black(1).unwrap());
    let to_sends = [
        tapped(Button::Home),
        tapped(Button::Home),
        [Event::Press(mixer), Event::Release(mixer)],
        tapped(Button::Fx),
    ]
    .concat();
    let page = tapped(Button::OctaveUp);
    let [_, plain] = play_with_effects(3, &to_sends, &[]);
    for changes in [
        vec![Event::Turn(Knob::Three, 20)],
        vec![page[0], page[1], Event::Turn(Knob::Two, -40)],
    ] {
        let [_, turned] = play_with_effects(3, &to_sends, &changes);
        let is_same = plain == turned;
        assert!(!is_same, "{changes:?}");
    }
}

/// Returns the largest step from one sample to the next.
fn steepest(frames: &[Frame]) -> i32 {
    let pairs = frames.windows(2);
    let steps = pairs.map(|pair| (pair[1][0] - pair[0][0]).abs());
    steps.max().unwrap()
}

#[test]
fn a_switch_and_a_new_kind_do_not_click() {
    let mut dark = vec![Event::Turn(Knob::Algorithm, 1)];
    dark.extend(tapped(Button::Edit));
    dark.push(Event::Turn(Knob::Two, -70));
    dark.extend(tapped(Button::Home));
    let changes = [
        Event::Turn(Knob::Four, -1),
        Event::Turn(Knob::One, -127),
        Event::Turn(Knob::One, -60),
        Event::Turn(Knob::Algorithm, -1),
        Event::Turn(Knob::Algorithm, 1),
        Event::Turn(Knob::Algorithm, 2),
        Event::Turn(Knob::Algorithm, 5),
    ];
    for change in changes {
        let [before, after] = play_with_effects(3, &dark, &[change]);
        let part = SECOND / 20;
        let steady = steepest(&before[SECOND - part..]).max(steepest(&after[part..2 * part]));
        let mut around = before[SECOND - 1..].to_vec();
        around.extend(&after[..part]);
        let change_steps = steepest(&around);
        assert!(
            change_steps <= steady + steady / 4,
            "{change:?}: {change_steps} after {steady}"
        );
    }
}

/// Draws the whole display.
fn picture(interface: &Interface, session: &Session, time: Time) -> Vec<u8> {
    let mut picture = Picture::new();
    let mut bytes = Vec::new();
    let mut is_complete = false;
    while !is_complete {
        is_complete = picture.draw_next(
            interface.shown(session, time),
            |canvas| interface.draw(canvas, session, time),
            |region| bytes.extend_from_slice(region.bytes()),
        );
    }
    bytes
}

#[test]
fn the_page_of_an_effect_shows_what_the_engine_reports() {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let lfo = Control::Button(Button::Lfo);
    let mut events = vec![Event::Turn(Knob::Select, 3)];
    events.extend(tapped(Button::Fx));
    events.push(Event::Turn(Knob::Algorithm, 1));
    events.extend(tapped(Button::Edit));
    events.extend([
        Event::Press(lfo),
        Event::Turn(Knob::Two, 40),
        Event::Release(lfo),
    ]);
    for event in events {
        interface.handle(event, &mut session, Time::from_millis(0));
    }
    let track = TrackIndex::new(3).unwrap();
    let mut pictures = std::collections::HashSet::new();
    for number in 1..=10 {
        let time = Time::from_millis(100 * number);
        interface.advance(&mut session, time);
        session.sample_values();
        assert_eq!(session.shown_parameters(track).count(), 1);
        pictures.insert(picture(&interface, &session, time));
        sound.render(&mut session, &mut vec![[0; 2]; SECOND / 10]);
    }
    assert!(pictures.len() > 4, "{}", pictures.len());
    for event in tapped(Button::Home) {
        interface.handle(event, &mut session, Time::from_millis(1100));
    }
    interface.advance(&mut session, Time::from_millis(1200));
    assert_eq!(session.shown_parameters(track).count(), 0);
}
