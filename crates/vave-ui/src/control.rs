use vave_seq::{PULSES_PER_QUARTER, Tempo};

/// A key of the keyboard, from F3 on the left to G5 on the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(u8);

impl Key {
    /// The number of keys.
    pub const COUNT: u8 = 27;
    /// The MIDI number of the leftmost key.
    pub(crate) const FIRST_NOTE: u8 = 53;

    const WHITE: [u8; 16] = [0, 2, 4, 6, 7, 9, 11, 12, 14, 16, 18, 19, 21, 23, 24, 26];
    const BLACK: [u8; 11] = [1, 3, 5, 8, 10, 13, 15, 17, 20, 22, 25];

    /// Returns the key with this number, counted from the left from 0.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number < Self::COUNT {
            Some(Self(number))
        } else {
            None
        }
    }

    /// Returns the white key with this number, counted from the left from 0.
    #[must_use]
    pub fn white(number: u8) -> Option<Self> {
        Self::WHITE.get(usize::from(number)).copied().map(Self)
    }

    /// Returns the black key with this number, counted from the left from 0.
    #[must_use]
    pub fn black(number: u8) -> Option<Self> {
        Self::BLACK.get(usize::from(number)).copied().map(Self)
    }

    /// Returns every key, from left to right.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT).map(Self)
    }

    /// Returns the number of the key, counted from the left from 0.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }

    pub(crate) fn place(self) -> Place {
        for number in 0..Self::COUNT {
            if Self::black(number) == Some(self) {
                return Place::Black(number);
            }
            if Self::white(number) == Some(self) {
                return Place::White(number);
            }
        }
        Place::White(0)
    }
}

/// The place of a key among those of its colour, counted from the left from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    White(u8),
    Black(u8),
}

/// A button of the device.
#[expect(
    clippy::exhaustive_enums,
    reason = "the device has no other buttons, and its driver matches all of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    /// The button OCT-.
    OctaveDown,
    /// The button OCT+.
    OctaveUp,
    /// The button FX.
    Fx,
    /// The button SEL.
    Sel,
    /// The button ENV.
    Env,
    /// The button LFO.
    Lfo,
    /// The button EDIT.
    Edit,
    /// The button GLO.
    Glo,
    /// The button HOME.
    Home,
    /// The button SAVE.
    Save,
    /// The button ARP.
    Arp,
    /// The button SEQ.
    Seq,
    /// The button PLAY/STOP.
    Play,
    /// The button REC.
    Rec,
}

impl Button {
    /// Returns every button, in the order of their variants.
    pub fn all() -> impl Iterator<Item = Self> {
        BUTTONS.into_iter()
    }
}

/// An endless knob of the device.
#[expect(
    clippy::exhaustive_enums,
    reason = "the device has no other knobs, and its driver matches all of them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    /// The knob SELECT.
    Select,
    /// The knob PRESETS.
    Presets,
    /// The knob ALGORITHM.
    Algorithm,
    /// The knob 1.
    One,
    /// The knob 2.
    Two,
    /// The knob 3.
    Three,
    /// The knob 4.
    Four,
}

/// A control that can be held.
#[expect(
    clippy::exhaustive_enums,
    reason = "the device has only keys and buttons to hold"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    /// A key of the keyboard.
    Key(Key),
    /// A button.
    Button(Button),
}

impl Control {
    /// The number of keys and buttons.
    pub const COUNT: u8 = 41;

    /// Returns the key or button with this number. The 27 keys come first, from left to
    /// right. The buttons follow in the order of the panel, from OCT- to REC.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        match number.checked_sub(Key::COUNT) {
            None => Key::new(number).map(Self::Key),
            Some(button) => BUTTONS.get(usize::from(button)).copied().map(Self::Button),
        }
    }
}

impl Knob {
    /// Returns the knob with this number, in the order SELECT, PRESETS, ALGORITHM, and 1 to 4.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        KNOBS.get(usize::from(number)).copied()
    }
}

const BUTTONS: [Button; 14] = [
    Button::OctaveDown,
    Button::OctaveUp,
    Button::Fx,
    Button::Sel,
    Button::Env,
    Button::Lfo,
    Button::Edit,
    Button::Glo,
    Button::Home,
    Button::Save,
    Button::Arp,
    Button::Seq,
    Button::Play,
    Button::Rec,
];
const KNOBS: [Knob; 7] = [
    Knob::Select,
    Knob::Presets,
    Knob::Algorithm,
    Knob::One,
    Knob::Two,
    Knob::Three,
    Knob::Four,
];
const _: () = assert!(Control::COUNT as usize == Key::COUNT as usize + BUTTONS.len());

/// Something that the user does with a control.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller creates events and never matches them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A key or a button goes down.
    Press(Control),
    /// A key or a button goes up.
    Release(Control),
    /// A knob turns by a number of detents, clockwise if it is positive.
    Turn(Knob, i8),
}

/// A count of milliseconds, which wraps around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Time(u32);

impl Time {
    /// Creates a time.
    #[must_use]
    pub const fn from_millis(millis: u32) -> Self {
        Self(millis)
    }

    /// Returns the number of milliseconds since an earlier time.
    #[must_use]
    pub const fn millis_since(self, earlier: Self) -> u32 {
        self.0.wrapping_sub(earlier.0)
    }

    pub(crate) const fn after(self, millis: u32) -> Self {
        Self(self.0.wrapping_add(millis))
    }

    /// Returns the pulses since the last beat of a clock that runs with this tempo and is only
    /// for the eye.
    pub(crate) fn pulse_at(self, tempo: Tempo) -> u16 {
        let beat_millis = 6_000_000 / u32::from(tempo.hundredths());
        let pulse = self.0 % beat_millis * u32::from(PULSES_PER_QUARTER) / beat_millis;
        u16::try_from(pulse).unwrap_or(0)
    }

    /// Returns whether something that blinks is on now.
    pub(crate) const fn is_blink_on(self) -> bool {
        (self.0 / 250).is_multiple_of(2)
    }
}

/// What the light of a button tells, or that of a key that selects something. A button without
/// a light does nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Light {
    /// The button does nothing here.
    Off,
    /// A press does something.
    Solid,
    /// The button is held to work with other controls, or the key belongs to the selected thing.
    Pulse,
    /// The song plays, a track is armed, or a take runs, and the light follows the beat.
    Beat,
    /// A take waits for the song or for its clip, and the light flashes twice in each beat.
    Fast,
}

impl Light {
    /// The time from one pulse to the next, and the part of it in which the light is on, in
    /// milliseconds.
    const PULSE_MILLIS: u32 = 2_000;
    const PULSE_ON_MILLIS: u32 = 1_600;

    pub(crate) const fn solid_if(works: bool) -> Self {
        if works { Self::Solid } else { Self::Off }
    }

    /// Returns whether the light is on now. `beat` holds the pulses since the last beat.
    pub(crate) const fn is_on(self, beat: u16, now: Time) -> bool {
        const HALF_BEAT: u16 = PULSES_PER_QUARTER / 2;
        match self {
            Self::Off => false,
            Self::Solid => true,
            Self::Pulse => now.0 % Self::PULSE_MILLIS < Self::PULSE_ON_MILLIS,
            Self::Beat => beat < HALF_BEAT,
            Self::Fast => beat % HALF_BEAT < HALF_BEAT / 2,
        }
    }
}

/// The lights of the keys and buttons that are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lights([u32; 2]);

impl Lights {
    /// Returns whether the light of a control is on.
    #[must_use]
    pub fn is_on(self, control: Control) -> bool {
        let [word, bit] = place(control);
        self.0[word] & (1 << bit) != 0
    }

    /// Returns the lights as bits, with bit `n % 32` of word `n / 32` for the control with the
    /// number `n` (see [`Control::from_number`]).
    #[must_use]
    pub fn by_number(self) -> [u32; 2] {
        (0..Control::COUNT)
            .filter(|number| {
                Control::from_number(*number).is_some_and(|control| self.is_on(control))
            })
            .fold([0; 2], |[low, high], number| match number.checked_sub(32) {
                None => [low | 1 << number, high],
                Some(bit) => [low, high | 1 << bit],
            })
    }

    pub(crate) fn switch_on(&mut self, control: Control) {
        let [word, bit] = place(control);
        self.0[word] |= 1 << bit;
    }
}

/// Returns the word and the bit of a light.
fn place(control: Control) -> [usize; 2] {
    match control {
        Control::Key(key) => [0, usize::from(key.0)],
        Control::Button(button) => [1, button as usize],
    }
}
