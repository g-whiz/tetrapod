//! The functions that every shape on the display goes through.
//!
//! A [`Canvas`] holds a strip of the display and draws rectangles, frames, icons,
//! pictures, and text. It can also find out which tiles of the strip a shape touches, without drawing
//! it: [`Keys`] holds a checksum of the shapes for each tile, so a tile with the same
//! key as before looks the same.
//!
//! These functions take most of the time of a picture and little space, so the firmware
//! builds this crate for speed and the screens for size.
//!
//! The crate is portable. It uses only `core`, allocates nothing, and holds no unsafe
//! code. Nothing in it is meant for the audio path.
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

mod canvas;
mod curves;
mod keys;
mod packed;
pub mod shapes;

pub use canvas::{Area, Canvas, Colour, Font, Icon, Palette, Pixels, ROWS, Sprite, WIDTH};
pub use curves::{Curves, Layer, Marks, POINTS, Rows};
pub use keys::{Keys, TILE_WIDTH, TILES};
pub use packed::Unpacked;
