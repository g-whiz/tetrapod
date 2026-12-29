//! The commands that set up the display of the FM-1 after its reset, and what the matrix of
//! its keys, knobs, and lights means.
//!
//! SPDX-License-Identifier: MPL-2.0
//!
//! Copyright (C) 2026 Drew Robinson
//!
//! This Source Code Form is subject to the terms of the Mozilla Public License,
//! v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain
//! one at <https://mozilla.org/MPL/2.0/>.
//!
//! [`START_UP`] is the table `FM1_LCD_INIT` of `boards/fm1/fm1_lcd_init.h` in
//! felucca-bsp at commit `c29b169`, with the same bytes in the same order. That file
//! reports that newer units show wrong colours or nothing without these values.
//!
//! [`Shift`], [`Lights`], and [`Inputs`] describe the matrix, from fm1-rust and felucca-bsp.
//! The file `matrix.rs` names their sources and authors.
//!
//! The crate is portable. It uses only `core`, holds no unsafe code, and touches no
//! hardware. `vave-firmware` sends the steps after the driver of the display has set it up,
//! and moves the lines of the matrix.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod matrix;

pub use matrix::{COLUMNS, Changes, Inputs, KNOBS, Lights, SWITCHES, Shift};

/// The command in [`START_UP`] that stands for a wait, because the display takes it as
/// no operation.
const WAIT: u8 = 0x00;

/// The commands of the display controller that enable, address, and start the programming
/// of its permanent memory.
pub const PROGRAMMING_COMMANDS: [u8; 3] = [0xfa, 0xfc, 0xfe];

/// The start-up as a stream: a command, the number of its data bytes, and these bytes.
///
/// The command 0 stands for a wait, and its one data byte is the time in milliseconds.
/// The command that switches the picture on is not in the list, because it has to follow
/// the first picture.
pub const START_UP: &[u8] = &[
    0x01, 0, WAIT, 1, 150, 0x28, 0, WAIT, 1, 100, 0x11, 0, WAIT, 1, 120, 0xb2, 5, 0x0c, 0x0c, 0x0c,
    0x00, 0x33, 0xb7, 1, 0x56, 0xbb, 1, 0x18, 0xc0, 1, 0x2c, 0xc2, 1, 0x01, 0xc3, 1, 0x1f, 0xc4, 1,
    0x20, 0xc6, 1, 0x0f, 0xd0, 2, 0xa6, 0xa1, 0xe0, 14, 0xd0, 0x0d, 0x14, 0x0b, 0x0b, 0x07, 0x3a,
    0x44, 0x50, 0x08, 0x13, 0x13, 0x2d, 0x32, 0xe1, 14, 0xd0, 0x0d, 0x14, 0x0b, 0x0b, 0x07, 0x3a,
    0x44, 0x50, 0x08, 0x13, 0x13, 0x2d, 0x32, 0x36, 1, 0x00, 0x3a, 1, 0x55, 0xe7, 1, 0x00, 0x51, 1,
    0xff, 0x21, 0, 0x13, 0,
];

/// One step of a start-up.
#[expect(
    clippy::exhaustive_enums,
    reason = "a stream holds nothing else, and a driver has to carry out both"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'stream> {
    /// Sends a command, and then its data.
    Send {
        /// The command.
        command: u8,
        /// The data bytes, which may be none.
        data: &'stream [u8],
    },
    /// Waits for this many milliseconds.
    Wait(u8),
}

/// The steps of a stream in the form of [`START_UP`].
///
/// It ends at the first step that is cut off or that would program permanent memory.
///
/// # Examples
///
/// ```
/// use vave_panel::{START_UP, Step, Steps};
///
/// let first = Steps::new(START_UP).next();
/// assert_eq!(first, Some(Step::Send { command: 0x01, data: &[] }));
/// ```
#[derive(Clone, Debug)]
pub struct Steps<'stream> {
    rest: &'stream [u8],
}

impl<'stream> Steps<'stream> {
    /// Creates the steps of `stream`.
    #[must_use]
    pub const fn new(stream: &'stream [u8]) -> Self {
        Self { rest: stream }
    }
}

impl<'stream> Iterator for Steps<'stream> {
    type Item = Step<'stream>;

    fn next(&mut self) -> Option<Self::Item> {
        let (&[command, length], rest) = self.rest.split_first_chunk()?;
        let (data, rest) = rest.split_at_checked(length.into())?;
        if PROGRAMMING_COMMANDS.contains(&command) {
            return None;
        }
        self.rest = rest;
        match (command, data) {
            (WAIT, &[millis]) => Some(Step::Wait(millis)),
            (WAIT, _) => None,
            _ => Some(Step::Send { command, data }),
        }
    }
}
