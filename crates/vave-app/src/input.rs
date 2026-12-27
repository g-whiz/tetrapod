use vave_ui::{Control, Event, Knob};

const HIGHEST_VOLUME: u16 = 1023;

/// What a packet of the panel reports, as its first byte.
#[expect(
    clippy::exhaustive_enums,
    reason = "the driver of the panel creates every kind and matches none"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PacketKind {
    /// A key or a button goes down. The next byte is its number
    /// (see [`Control::from_number`]).
    Press = 0,
    /// A key or a button goes up. The next byte is its number.
    Release = 1,
    /// A knob turns. The next bytes are its number, in the order SELECT, PRESETS,
    /// ALGORITHM, and 1 to 4, and the signed number of detents.
    Turn = 2,
    /// MASTER moves. The next bytes are its position, from 0 to 1023, with the higher
    /// byte first.
    Volume = 3,
}

/// Something that the user does with the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Input {
    /// A key, a button, or a knob is used.
    Event(Event),
    /// MASTER has this position, from 0 to 1.
    Volume(f32),
}

impl Input {
    /// Reads a packet that starts with a [`PacketKind`], and returns nothing for one
    /// that names no control.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_app::{Input, PacketKind};
    ///
    /// let packet = [PacketKind::Volume as u8, 0x03, 0xff, 0];
    /// assert_eq!(Input::from_packet(packet), Some(Input::Volume(1.0)));
    /// assert_eq!(Input::from_packet([PacketKind::Press as u8, 41, 0, 0]), None);
    /// ```
    #[must_use]
    pub fn from_packet([kind, first, second, _]: [u8; 4]) -> Option<Self> {
        const PRESS: u8 = PacketKind::Press as u8;
        const RELEASE: u8 = PacketKind::Release as u8;
        const TURN: u8 = PacketKind::Turn as u8;
        const VOLUME: u8 = PacketKind::Volume as u8;
        Some(match kind {
            PRESS => Self::Event(Event::Press(Control::from_number(first)?)),
            RELEASE => Self::Event(Event::Release(Control::from_number(first)?)),
            TURN => Self::Event(Event::Turn(Knob::from_number(first)?, second.cast_signed())),
            VOLUME => {
                let position = u16::from_be_bytes([first, second]).min(HIGHEST_VOLUME);
                Self::Volume(f32::from(position) / f32::from(HIGHEST_VOLUME))
            }
            _ => return None,
        })
    }
}
