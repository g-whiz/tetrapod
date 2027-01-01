//! Random controls for the tests of what follows the screens.

extern crate alloc;

use alloc::vec::Vec;

use vave_ui::{Button, Control, Event, Key, Knob};

const KNOBS: [Knob; 6] = [
    Knob::One,
    Knob::Two,
    Knob::Three,
    Knob::Four,
    Knob::Presets,
    Knob::Algorithm,
];

pub(crate) struct Random(u32);

impl Random {
    pub(crate) const fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub(crate) fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) % limit
    }

    pub(crate) fn of<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(u32::try_from(list.len()).unwrap()) as usize]
    }
}

fn tap(send: &mut impl FnMut(Event), control: Control) {
    send(Event::Press(control));
    send(Event::Release(control));
}

/// Changes a session like somebody who plays with its controls, mostly with the knobs.
pub(crate) fn play(random: &mut Random, send: &mut impl FnMut(Event)) {
    let buttons = [
        Button::Home,
        Button::Edit,
        Button::Env,
        Button::Lfo,
        Button::Fx,
    ];
    match random.below(16) {
        0 => tap(send, Control::Button(random.of(&buttons))),
        1 => send(Event::Turn(Knob::Select, random.of(&[-3, -1, 1, 2]))),
        2 => tap(
            send,
            Control::Key(random.of(&Key::all().collect::<Vec<_>>())),
        ),
        3 => {
            send(Event::Press(Control::Button(Button::Glo)));
            let direction = random.of(&[Button::OctaveDown, Button::OctaveUp]);
            tap(send, Control::Button(direction));
            send(Event::Release(Control::Button(Button::Glo)));
        }
        _ => send(Event::Turn(random.of(&KNOBS), random.of(&[-20, -1, 1, 5]))),
    }
}
