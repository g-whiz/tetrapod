//! What the pages of a hit show while a modulator moves its values in the engine.

use core::ops::Range;
use std::collections::HashSet;

use vave_demo::Sound;
use vave_mod::{Amount, Place};
use vave_seq::TrackIndex;
use vave_ui::{Button, Control, Event, HitIndex, Interface, Knob, Picture, Session, Time};

use crate::sound;

const WIDTH: usize = 240;
const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
/// The rows of the picture, and those of the dots above the values.
const PANEL: Range<usize> = 4 * WIDTH..142 * WIDTH;
const DOTS: Range<usize> = 146..155;

/// The ratio of a sound with frequency modulation. The wave has so many turns that the small
/// rest between an amount and a detent changes all of its picture, so only the dot is compared.
const RATIO: u8 = 7;

struct Device {
    sound: Sound,
    session: Box<Session>,
    interface: Interface,
    millis: u32,
}

impl Device {
    /// Opens the kit with the first modulator as a square that stays up for 50 seconds.
    fn new() -> Self {
        let mut device = Self {
            sound: sound(),
            session: Box::new(Session::new()),
            interface: Interface::new(),
            millis: 0,
        };
        device.tap(Button::Edit);
        device.event(Event::Press(Control::Button(Button::Lfo)));
        device.tap(Button::Edit);
        device.event(Event::Release(Control::Button(Button::Lfo)));
        device.tap(Button::Edit);
        device.event(Event::Turn(Knob::One, 3));
        device.event(Event::Turn(Knob::Two, -127));
        device.event(Event::Turn(Knob::Two, -127));
        for _ in 0..2 {
            device.tap(Button::Home);
        }
        device
    }

    fn event(&mut self, event: Event) {
        let now = Time::from_millis(self.millis);
        self.interface.handle(event, &mut self.session, now);
    }

    fn tap(&mut self, button: Button) {
        let control = Control::Button(button);
        self.event(Event::Press(control));
        self.event(Event::Release(control));
    }

    fn assign(&mut self, knob: Knob, percents: i8) {
        let lfo = Control::Button(Button::Lfo);
        self.event(Event::Press(lfo));
        self.event(Event::Turn(knob, percents));
        self.event(Event::Release(lfo));
    }

    fn values(&self) -> Vec<f32> {
        let parameters = self.session.sounds().kit().parameters();
        parameters.map(|(_, value)| value.to_f32()).collect()
    }

    /// Plays some blocks, and draws the display with the values that the engine reports then.
    fn play_and_draw(&mut self) -> Vec<u16> {
        let now = Time::from_millis(self.millis);
        self.interface.advance(&mut self.session, now);
        self.sound.render(&mut self.session, &mut [[0; 2]; 6 * 128]);
        self.session.sample_values();
        self.millis += 17;
        self.draw()
    }

    fn draw(&self) -> Vec<u16> {
        let now = Time::from_millis(self.millis);
        let (mut picture, mut pixels) = (Picture::new(), vec![0; WIDTH * WIDTH]);
        let mut is_complete = false;
        while !is_complete {
            is_complete = picture.draw_next(
                self.interface.shown(&self.session, now),
                |canvas| self.interface.draw(canvas, &self.session, now),
                |region| {
                    let width = usize::from(region.width());
                    let (bytes, _) = region.bytes().as_chunks::<2>();
                    for (row, bytes) in (usize::from(region.y())..).zip(bytes.chunks(width)) {
                        let start = row * WIDTH + usize::from(region.x());
                        for (pixel, bytes) in pixels[start..].iter_mut().zip(bytes) {
                            *pixel = u16::from_be_bytes(*bytes);
                        }
                    }
                },
            );
        }
        pixels
    }
}

/// Returns how much two pictures differ, as the sum over the green parts of the pixels.
fn difference(first: &[u16], second: &[u16]) -> u32 {
    let green = |pixel: &u16| *pixel >> 5 & 63;
    let pairs = first[PANEL].iter().zip(&second[PANEL]);
    pairs
        .map(|(first, second)| u32::from(green(first).abs_diff(green(second))))
        .sum()
}

/// Returns the middle of the columns above a knob in which two pictures differ.
fn dot(first: &[u16], second: &[u16], knob: usize) -> Option<f32> {
    let columns = 4 + knob * 59..59 + knob * 59;
    let is_new = |column: &usize| {
        let mut rows = DOTS.map(|row| row * WIDTH + column);
        rows.any(|place| first[place] != second[place])
    };
    let mut changed = columns.filter(is_new);
    let start = changed.next()?;
    let end = changed.next_back().unwrap_or(start);
    let ends = [start, end].map(|column| f32::from(u16::try_from(column).unwrap()));
    Some(f32::midpoint(ends[0], ends[1]))
}

/// Goes through the pages of the hit, and returns the numbers of the values that a modulator moves.
fn check_pages(device: &mut Device, name: &str) -> Vec<u8> {
    let mut numbers = Vec::new();
    device.tap(Button::Edit);
    for page in 0.. {
        numbers.extend(check_page(device, &format!("{name}, page {page}")));
        let before = device.draw();
        device.tap(Button::OctaveUp);
        if device.draw() == before {
            break;
        }
    }
    device.tap(Button::Home);
    numbers
}

/// Returns the part of the range for an amount in percent.
fn part(percents: i8) -> f32 {
    let percent = Amount::ONE.steps() / 100;
    f32::from(i16::from(percents) * percent) / f32::from(Amount::ONE.steps())
}

/// Finds an amount in percent and a number of detents that lead to nearly the same place, and
/// returns both with the place. The value first goes to a place that detents reach.
fn way_by_hand(device: &mut Device, knob: Knob, place: usize) -> (i8, i8, f32) {
    let direction: i8 = if device.values()[place] > 0.6 { -1 } else { 1 };
    for detents in [direction, -direction, direction, -direction] {
        device.event(Event::Turn(knob, detents));
    }
    let old = device.values()[place];
    let mut found = (0, 0, f32::MAX);
    let mut turns = 0_i8;
    while (device.values()[place] - old).abs() < 0.35 && turns.abs() < 120 {
        device.event(Event::Turn(knob, direction));
        turns += direction;
        let by_hand = device.values()[place];
        for percents in 15..35 {
            let error = (old + part(direction * percents) - by_hand).abs();
            if error < found.2 {
                found = (direction * percents, turns, error);
            }
        }
    }
    device.event(Event::Turn(knob, -turns));
    let (percents, turns, _) = found;
    (percents, turns, old + part(percents))
}

/// Returns the value of the kit behind a knob, if a modulator can move it.
fn movable(device: &mut Device, knob: Knob) -> Option<u8> {
    device.assign(knob, 1);
    let modulators = device.session.modulation();
    let of_track = modulators.track(TrackIndex::new(0).unwrap());
    let (place, number) = of_track.assignments().iter().flatten().next()?.target();
    assert_eq!(place, Place::Instrument);
    device.assign(knob, -1);
    Some(number)
}

/// Compares each value on the page, moved by the engine, with the same value set by hand.
/// Returns the numbers of those that a modulator moves.
fn check_page(device: &mut Device, name: &str) -> Vec<u8> {
    let mut numbers = Vec::new();
    for (column, knob) in KNOBS.into_iter().enumerate() {
        let Some(number) = movable(device, knob) else {
            continue;
        };
        numbers.push(number % 16);
        let case = format!("{name}, value {number}");
        let (percents, turns, wanted) = way_by_hand(device, knob, number.into());

        device.assign(knob, percents);
        let still = device.draw();
        let moved = device.play_and_draw();
        let shown = dot(&still, &moved, column).unwrap_or_else(|| panic!("{case}: no dot"));
        let left = f32::from(u16::try_from(4 + 59 * column + 11).unwrap());
        let expected = left + 33.0 * wanted;
        assert!(
            (shown - expected).abs() < 1.5,
            "{case}: the dot is at {shown}, not at {expected}"
        );

        device.assign(knob, -percents);
        let base = device.play_and_draw();
        device.event(Event::Turn(knob, turns));
        let by_hand = device.play_and_draw();
        let is_ratio = name.starts_with("Fm") && number == RATIO;
        let (rest, whole) = (difference(&moved, &by_hand), difference(&moved, &base));
        assert!(
            is_ratio || rest * 4 <= whole,
            "{case}: {rest} of {whole} are left to the picture of the value set by hand"
        );
        device.event(Event::Turn(knob, -turns));
    }
    numbers
}

#[test]
fn the_pages_of_every_drum_model_show_the_values_that_the_engine_applies() {
    let mut device = Device::new();
    let (mut models, mut kinds, mut numbers) = (HashSet::new(), HashSet::new(), HashSet::new());
    device.event(Event::Turn(Knob::Presets, -20));
    for _ in 0..12 {
        device.event(Event::Turn(Knob::Algorithm, -20));
        for engine in 0..4 {
            let kit = device.session.sounds().kit();
            let kind = format!("{:?}", kit.kind(HitIndex::default()));
            let name = format!("{kind} of engine {engine}");
            if models.insert(name.clone()) {
                kinds.insert(kind);
                numbers.extend(check_pages(&mut device, &name));
            }
            device.event(Event::Turn(Knob::Algorithm, 1));
        }
        device.event(Event::Turn(Knob::Presets, 1));
    }
    assert_eq!(kinds.len(), 8, "{kinds:?}");
    assert_eq!(numbers, (1..14).collect(), "a value is on no page");
}
