use std::collections::HashSet;

use vave_app::{CONTROLS, Input, PacketKind};
use vave_ui::{Button, Control, Event, Knob};

fn press(number: u8) -> Option<Input> {
    Input::from_packet([PacketKind::Press as u8, number, 0, 0])
}

#[test]
fn every_number_of_a_control_names_another_one() {
    let controls: HashSet<Control> = (0..CONTROLS)
        .map(|number| match press(number) {
            Some(Input::Event(Event::Press(control))) => control,
            other => panic!("{number} gives {other:?}"),
        })
        .collect();
    assert_eq!(controls.len(), usize::from(CONTROLS));
    for (number, button) in [
        (27, Button::OctaveDown),
        (39, Button::Play),
        (40, Button::Rec),
    ] {
        let control = Control::Button(button);
        assert_eq!(press(number), Some(Input::Event(Event::Press(control))));
        let release = [PacketKind::Release as u8, number, 0, 0];
        let released = Some(Input::Event(Event::Release(control)));
        assert_eq!(Input::from_packet(release), released);
    }
}

#[test]
fn a_turn_keeps_its_direction() {
    let turn = |number, detents: i8| {
        Input::from_packet([PacketKind::Turn as u8, number, detents.cast_unsigned(), 0])
    };
    let expected = |knob, detents| Some(Input::Event(Event::Turn(knob, detents)));
    assert_eq!(turn(0, -3), expected(Knob::Select, -3));
    assert_eq!(turn(6, 2), expected(Knob::Four, 2));
    assert_eq!(turn(7, 1), None);
}

#[test]
fn the_volume_stays_between_0_and_1() {
    for (raw, volume) in [(0_u16, 0.0), (1023, 1.0), (u16::MAX, 1.0)] {
        let [high, low] = raw.to_be_bytes();
        let packet = [PacketKind::Volume as u8, high, low, 0];
        assert_eq!(Input::from_packet(packet), Some(Input::Volume(volume)));
    }
}

#[test]
fn packets_that_name_nothing_are_ignored() {
    assert_eq!(press(CONTROLS), None);
    assert_eq!(press(u8::MAX), None);
    assert_eq!(Input::from_packet([4, 0, 0, 0]), None);
}
