//! Tests of the notes that the keys play together on the pads.

use vave_demo::Frame;
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Session, Time};

use crate::{SECOND, sound, tap};

/// White keys inside an octave, so that no harmonic of one is the fundamental of another.
const KEYS: [u8; 4] = [0, 2, 3, 5];
/// Their distances from the first white key in semitones.
const SEMITONES: [u8; 4] = [0, 4, 6, 9];
/// The number of the first white key on the pads.
const FIRST_NOTE: u8 = 53;

/// Holds the first `count` keys, one after the other, on the pads, whose page of the voices gets
/// `mode` detents on the first knob and `unison` on the second. Then releases the keys `released`.
/// Returns the sound at the end. The pads play one oscillator without a detune, so that no beating
/// hides a note.
fn hold(count: usize, [mode, unison]: [i8; 2], released: &[usize]) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(Session::new());
    let mut interface = Interface::new();
    let time = Time::from_millis(0);
    let mut send = |event| interface.handle(event, &mut session, time);
    send(Event::Turn(Knob::Select, 3));
    (0..2).for_each(|_| tap(&mut send, Button::Edit));
    tap(&mut send, Button::OctaveUp);
    send(Event::Turn(Knob::Three, i8::MIN));
    (0..4).for_each(|_| tap(&mut send, Button::OctaveUp));
    send(Event::Turn(Knob::One, mode));
    send(Event::Turn(Knob::Two, unison));
    send(Event::Turn(Knob::Three, i8::MIN));
    let keys = KEYS.map(|key| Control::Key(Key::white(key).unwrap()));
    for key in &keys[..count] {
        interface.handle(Event::Press(*key), &mut session, time);
        sound.render(&mut session, &mut vec![[0; 2]; SECOND / 16]);
    }
    for key in released {
        interface.handle(Event::Release(keys[*key]), &mut session, time);
    }
    sound.render(&mut session, &mut vec![[0; 2]; 2 * SECOND]);
    let mut frames = vec![[0; 2]; SECOND / 2];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

/// Returns the size of the fundamental of each key, as a part of 24 bits.
fn sizes(frames: &[Frame]) -> [f64; 4] {
    SEMITONES.map(|semitones| {
        let hertz = 440.0 * ((f64::from(FIRST_NOTE + semitones) - 69.0) / 12.0).exp2();
        let step = core::f64::consts::TAU * hertz / 44_100.0;
        let [sine, cosine] = (0_u32..)
            .zip(frames)
            .fold([0.0; 2], |sum, (place, [left, _])| {
                let (sine, cosine) = (step * f64::from(place)).sin_cos();
                let left = f64::from(*left) / f64::from(1 << 23);
                [sum[0] + sine * left, sum[1] + cosine * left]
            });
        2.0 * sine.hypot(cosine) / f64::from(u32::try_from(frames.len()).unwrap())
    })
}

fn sounding(frames: &[Frame]) -> [bool; 4] {
    sizes(frames).map(|size| size > 0.01)
}

#[test]
fn every_key_of_a_chord_sounds_on_the_pads() {
    for count in 1..=4 {
        let expected = [0, 1, 2, 3].map(|key| key < count);
        let frames = hold(count, [0, 0], &[]);
        assert_eq!(sounding(&frames), expected, "{:?}", sizes(&frames));
    }
}

#[test]
fn a_chord_keeps_as_many_whole_notes_as_the_voices_can_play() {
    for (turns, expected) in [
        ([0, 1], [false, false, true, true]),
        ([0, 2], [false, false, false, true]),
        ([0, 3], [false, false, false, true]),
        ([-1, 0], [false, false, false, true]),
        ([-1, 3], [false, false, false, true]),
    ] {
        let frames = hold(4, turns, &[]);
        assert_eq!(
            sounding(&frames),
            expected,
            "{turns:?} {:?}",
            sizes(&frames)
        );
    }
}

#[test]
fn a_key_that_goes_up_ends_only_its_own_note() {
    let expected = [true, false, true, false];
    assert_eq!(sounding(&hold(4, [0, 0], &[1, 3])), expected);
    let expected = [false, false, true, false];
    assert_eq!(sounding(&hold(4, [0, 1], &[3])), expected);
    assert_eq!(sounding(&hold(4, [0, 0], &[0, 1, 2, 3])), [false; 4]);
}
