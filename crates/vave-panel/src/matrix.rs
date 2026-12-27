//! The keys, buttons, knobs, and lights behind the two shift registers of the panel.
//!
//! SPDX-License-Identifier: MPL-2.0
//!
//! Copyright (C) 2026 Leo Kuroshita (@kurogedelic), Huegelton Instruments
//!
//! Copyright (C) 2026 Charles Vestal
//!
//! This Source Code Form is subject to the terms of the Mozilla Public License,
//! v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain
//! one at <https://mozilla.org/MPL/2.0/>.
//!
//! The wiring, the filter against bouncing contacts, and the decoder of the knobs are those
//! of `fm1/src/panel/controls.rs` and `fm1/src/panel/state.rs` in fm1-rust at commit
//! `d498a7d`. That a column can follow from the one before it with one clock comes from
//! `boards/fm1/fm1_input.h` in felucca-bsp at commit `5e54988`.

/// The number of columns, of which one at a time is selected.
pub const COLUMNS: usize = 11;
/// The number of keys and buttons.
pub const SWITCHES: usize = 41;
/// The number of the first button, which follows those of the 27 keys.
const FIRST_BUTTON: u32 = 27;
/// The number of knobs that turn without an end.
pub const KNOBS: usize = 7;

/// The bits in both shift registers.
const REGISTER_BITS: u32 = 16;

/// The column and the row of each key and button, first the 27 keys from left to right, then
/// the buttons OCT-, OCT+, FX, SEL, ENV, LFO, EDIT, GLO, HOME, SAVE, ARP, SEQ, PLAY, and REC.
const POSITIONS: [(u8, u8); SWITCHES] = [
    (3, 4),
    (2, 4),
    (5, 4),
    (4, 4),
    (7, 4),
    (6, 4),
    (8, 4),
    (9, 4),
    (10, 4),
    (0, 3),
    (1, 3),
    (2, 3),
    (3, 3),
    (4, 3),
    (5, 3),
    (6, 3),
    (7, 3),
    (8, 3),
    (9, 3),
    (10, 3),
    (0, 2),
    (1, 2),
    (2, 2),
    (3, 2),
    (4, 2),
    (6, 2),
    (5, 2),
    (0, 4),
    (1, 4),
    (6, 1),
    (4, 1),
    (2, 1),
    (0, 1),
    (9, 2),
    (8, 2),
    (7, 1),
    (5, 1),
    (3, 1),
    (1, 1),
    (10, 2),
    (7, 2),
];
/// The place of PLAY in [`POSITIONS`]. Its position is that of its red light.
const PLAY: usize = 39;
const PLAY_GREEN: (u8, u8) = (8, 1);

/// The row and the columns of both contacts of each knob, in the order SELECT, PRESETS,
/// ALGORITHM, and 1 to 4.
const CONTACTS: [(u8, [usize; 2]); KNOBS] = [
    (0, [0, 1]),
    (5, [0, 1]),
    (0, [2, 3]),
    (1, [8, 9]),
    (0, [8, 9]),
    (0, [6, 7]),
    (0, [4, 5]),
];

/// The rows 1 to 4 of a column, which hold keys and buttons.
const SWITCH_ROWS: u8 = 0b1_1110;
const ROWS_PER_COLUMN: usize = 4;
const NO_SWITCH: u8 = u8::MAX;

/// The number of the switch at each place of a [`Places`].
const NUMBERS: [u8; COLUMNS * ROWS_PER_COLUMN] = {
    let mut numbers = [NO_SWITCH; COLUMNS * ROWS_PER_COLUMN];
    let mut number: u8 = 0;
    while (number as usize) < SWITCHES {
        let (column, row) = POSITIONS[number as usize];
        numbers[column as usize * ROWS_PER_COLUMN + row as usize - 1] = number;
        number += 1;
    }
    numbers
};

/// The switches as one bit for each place in the matrix, four for each column. It keeps the
/// work at the end of a sweep to a few steps for all of them together.
type Places = u64;

const POPULATED: Places = {
    let mut places = 0;
    let mut place = 0;
    while place < NUMBERS.len() {
        if NUMBERS[place] != NO_SWITCH {
            places |= 1 << place;
        }
        place += 1;
    }
    places
};

/// The bits that go into the shift registers to select a column.
#[expect(
    clippy::exhaustive_structs,
    reason = "a driver needs both fields and nothing else"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shift {
    /// What the registers hold afterwards. A column is selected by a 0.
    pub word: u16,
    /// How many of the lowest bits of the word have to go in, the highest one first.
    pub bits: u32,
}

impl Shift {
    /// Returns how the column `column` follows from the one before it, or from any contents
    /// for the columns 0 and 2.
    ///
    /// The other columns need one bit, because their word is the one before, moved by one
    /// place. A bit that gets lost is therefore made good within a sweep.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_panel::Shift;
    ///
    /// assert_eq!(Shift::into_column(7), Shift { word: 0xff7f, bits: 1 });
    /// ```
    #[must_use]
    pub const fn into_column(column: u8) -> Self {
        let octave = match column {
            0 => 1 << 11,
            1 => 1 << 12,
            _ => 0,
        };
        Self {
            word: !(1 << column | octave),
            bits: match column {
                0 | 2 => REGISTER_BITS,
                _ => 1,
            },
        }
    }
}

/// The lights that a sweep over the columns shows.
///
/// # Examples
///
/// ```
/// use vave_panel::Lights;
///
/// let mut lights = Lights::default();
/// lights.set(0, true);
/// assert_eq!(lights.rows(3), 0b1_0000);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lights([u8; COLUMNS]);

impl Lights {
    /// Switches the light of a key or a button on or off. The numbers are those of the keys
    /// from the left, and then of the buttons. For PLAY this is the green light, and the red
    /// one is on in its place when the green one is off.
    pub fn set(&mut self, number: usize, is_on: bool) {
        let Some(&position) = POSITIONS.get(number) else {
            return;
        };
        if number == PLAY {
            self.set_position(position, !is_on);
            self.set_position(PLAY_GREEN, is_on);
        } else {
            self.set_position(position, is_on);
        }
    }

    fn set_position(&mut self, (column, row): (u8, u8), is_on: bool) {
        if let Some(rows) = self.0.get_mut(usize::from(column)) {
            *rows = *rows & !(1 << row) | u8::from(is_on) << row;
        }
    }

    /// Returns the rows of a column whose lights are on, in bits 1 to 4.
    #[must_use]
    pub fn rows(&self, column: usize) -> u8 {
        self.0.get(column).copied().unwrap_or(0)
    }
}

/// What changed on the panel in a sweep.
#[expect(
    clippy::exhaustive_structs,
    reason = "a driver has to pass on every change"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The keys and buttons that went down, with one bit for each number.
    pub pressed: u64,
    /// Those that went up.
    pub released: u64,
    /// The detents of each knob, which are positive when it turns to the right.
    pub turns: [i8; KNOBS],
}

impl Changes {
    /// Returns the number of each switch that changed, and whether it went down.
    ///
    /// The buttons come first, because one can change what a key does.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_panel::Changes;
    ///
    /// let changes = Changes {
    ///     pressed: 1 << 3 | 1 << 30,
    ///     ..Changes::default()
    /// };
    /// assert!(changes.switches().eq([(30, true), (3, true)]));
    /// ```
    pub fn switches(&self) -> impl Iterator<Item = (u8, bool)> + use<> {
        let pressed = self.pressed;
        let mut waiting = pressed | self.released;
        core::iter::from_fn(move || {
            let buttons = waiting >> FIRST_BUTTON << FIRST_BUTTON;
            let next = if buttons == 0 { waiting } else { buttons };
            let bit = next.isolate_lowest_one();
            waiting &= !bit;
            let [number, ..] = bit.trailing_zeros().to_le_bytes();
            (bit != 0).then_some((number, pressed & bit != 0))
        })
    }
}

/// The state of the keys, buttons, and knobs.
///
/// A press counts after two closed sweeps, and a release after eight open ones.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    held: Places,
    /// The last sweeps, in a ring.
    history: [Places; 8],
    next: usize,
    knobs: [Decoder; KNOBS],
}

impl Inputs {
    /// Takes the closed contacts of a whole sweep, with the rows of each column in bits 0 to
    /// 5, and returns what changed.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_panel::{COLUMNS, Inputs};
    ///
    /// let mut inputs = Inputs::default();
    /// let mut columns = [0; COLUMNS];
    /// columns[3] = 0b1_0000;
    /// assert_eq!(inputs.sweep(&columns).pressed, 0);
    /// assert_eq!(inputs.sweep(&columns).pressed, 1);
    /// ```
    pub fn sweep(&mut self, columns: &[u8; COLUMNS]) -> Changes {
        let closed = places(columns) & POPULATED;
        let last = self.history.len() - 1;
        let previous = self.history.get(self.next.wrapping_sub(1) & last);
        let closed_twice = closed & previous.copied().unwrap_or(0);
        if let Some(oldest) = self.history.get_mut(self.next) {
            *oldest = closed;
        }
        self.next = (self.next + 1) & last;
        let recently_closed = self.history.iter().fold(0, |all, sweep| all | sweep);
        let held = (self.held | closed_twice) & recently_closed;
        let changed = self.held ^ held;
        self.held = held;
        let mut turns = [0; KNOBS];
        for ((turn, knob), (row, contacts)) in turns.iter_mut().zip(&mut self.knobs).zip(CONTACTS) {
            let [first, second] =
                contacts.map(|column| columns.get(column).map_or(0, |rows| rows >> row & 1));
            *turn = knob.sample(first << 1 | second);
        }
        Changes {
            pressed: numbers(changed & held),
            released: numbers(changed & !held),
            turns,
        }
    }
}

fn places(columns: &[u8; COLUMNS]) -> Places {
    columns.iter().rev().fold(0, |places, rows| {
        places << ROWS_PER_COLUMN | Places::from((rows & SWITCH_ROWS) >> 1)
    })
}

/// Returns the numbers of the switches at some places, with one bit for each.
fn numbers(mut places: Places) -> u64 {
    let mut found = 0;
    while places != 0 {
        let place = usize::try_from(places.trailing_zeros()).ok();
        if let Some(number) = place.and_then(|place| NUMBERS.get(place)) {
            found |= 1_u64.checked_shl(u32::from(*number)).unwrap_or(0);
        }
        places &= places - 1;
    }
    found
}

/// Counts the detents of a knob, each of which is a whole cycle of its two contacts.
#[derive(Clone, Debug, Default)]
struct Decoder {
    previous: Option<u8>,
    /// The state of both contacts in a detent.
    rest: u8,
    /// The sweeps since the last change.
    still: u16,
    since_click: u16,
    direction: i8,
    quarters: i8,
}

impl Decoder {
    /// The sweeps after which a knob that rests elsewhere has its detent there, for a start
    /// in the middle of a click.
    const NEW_REST: u16 = 900;
    /// The sweeps after a click in which a jump over a state goes on in its direction.
    const SAME_TURN: u16 = 20;

    fn sample(&mut self, state: u8) -> i8 {
        self.since_click = self.since_click.saturating_add(1);
        let Some(last) = self.previous.replace(state) else {
            self.rest = state;
            return 0;
        };
        if last == state {
            self.still = self.still.saturating_add(1);
            if self.still == Self::NEW_REST && state != self.rest {
                self.rest = state;
                self.quarters = 0;
            }
            return 0;
        }
        self.still = 0;
        let quarters = match (last, state) {
            (0, 1) | (1, 3) | (3, 2) | (2, 0) => 1,
            (1, 0) | (3, 1) | (2, 3) | (0, 2) => -1,
            _ if self.quarters != 0 => self.quarters.signum() * 2,
            _ if self.since_click <= Self::SAME_TURN => self.direction * 2,
            _ => 0,
        };
        self.quarters = self.quarters.saturating_add(quarters);
        if state != self.rest {
            return 0;
        }
        let quarters = i16::from(core::mem::take(&mut self.quarters));
        let clicks = (quarters + 2 * quarters.signum()) / 4;
        let clicks = i8::try_from(clicks).unwrap_or(0);
        if clicks != 0 {
            self.direction = clicks.signum();
            self.since_click = 0;
        }
        clicks
    }
}
