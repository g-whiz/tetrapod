//! Lights that only a test build shows, on buttons that the interface leaves dark, so that
//! somebody at the device can compare them.

use fm1::panel::{Button, PianoKey};
use vave_app::{PanelLights, Time};

const PULSING: Button = Button::Fx;
const BLINKING: Button = Button::Sel;
const BLINK_MILLIS: u32 = 2_000;
const LIT_MILLIS: u32 = 1_600;

/// Adds a light that pulses, and one that blinks slowly.
pub(crate) fn add_to(mut lights: PanelLights, now: Time) -> PanelLights {
    switch_on(&mut lights.pulsing, PULSING);
    if now.millis_since(Time::from_millis(0)) % BLINK_MILLIS < LIT_MILLIS {
        switch_on(&mut lights.on, BLINKING);
    }
    lights
}

fn switch_on(words: &mut [u32; 2], button: Button) {
    let mut buttons = (PianoKey::COUNT..).zip(Button::ALL);
    if let Some((number, _)) = buttons.find(|(_, other)| *other == button) {
        words[usize::from(number / 32)] |= 1 << (number % 32);
    }
}
