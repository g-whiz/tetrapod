use vave_ui::{Button, Knob, Picture};

use crate::stage::{Stage, black, button, white};

#[test]
fn a_picture_without_a_change_sends_nothing() {
    let mut stage = Stage::with_demo();
    assert_eq!(stage.draw(), 240 * 240);
    assert_eq!(stage.draw(), 0);
    stage.turn(Knob::One, -4);
    let sent = stage.draw();
    assert!(
        sent > 0 && sent <= 5 * 240 * 2,
        "only the bar of the level: {sent}"
    );
}

/// Compares the display after changes with a new drawing of the same state.
#[test]
fn the_changed_regions_add_up_to_the_whole_picture() {
    let mut stage = Stage::with_demo();
    let steps: [fn(&mut Stage); 9] = [
        |stage| stage.tap(black(6)),
        |stage| stage.play(700),
        |stage| stage.tap(white(1)),
        |stage| stage.tap(black(1)),
        |stage| stage.turn(Knob::Select, 1),
        |stage| stage.tap(button(Button::Home)),
        |stage| stage.open(2, 0),
        |stage| stage.press(white(3)),
        |stage| stage.play(333),
    ];
    for step in steps {
        step(&mut stage);
        stage.draw();
        let mut fresh = Picture::new();
        let mut whole = vec![[0; 2]; 240 * 240];
        for strip in whole.chunks_mut(240 * 8) {
            fresh.draw_next(
                |canvas| {
                    stage.interface.draw(canvas, &stage.session, stage.time());
                },
                |region| strip.copy_from_slice(region.bytes().as_chunks().0),
            );
        }
        assert_eq!(whole, stage.display);
    }
}

#[test]
fn a_louder_note_in_a_melody_is_brighter_and_its_pan_changes_the_hue() {
    let mut stage = Stage::new();
    stage.open(2, 0);
    stage.press(white(4));
    let yellow = (0xfe27_u16).to_be_bytes();
    let mut note = |knob: Knob, detents: i8| {
        stage.turn(knob, detents);
        stage.draw();
        let inside = stage
            .display
            .chunks(240)
            .filter(|row| row[24] == yellow && row[27] != yellow)
            .nth(5);
        let pixel = u16::from_be_bytes(inside.unwrap()[30]);
        [pixel >> 11, pixel >> 6 & 0x1f, pixel & 0x1f]
    };
    let _ = note(Knob::Two, 0);
    let brightness = |colour: [u16; 3]| colour.iter().sum::<u16>();
    let quiet = note(Knob::One, -100);
    let loud = note(Knob::One, 100);
    let left = note(Knob::Two, -100);
    let right = note(Knob::Two, 100);
    assert!(brightness(quiet) < brightness(loud));
    assert!(
        left[2] > left[0] && right[0] > right[2],
        "{left:?} {right:?}"
    );
}
