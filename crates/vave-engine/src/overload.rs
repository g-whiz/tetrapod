//! Decides under overload which voices end and which new notes never start.
//!
//! Each core renders some of the tracks. Before a block, [`plan`] adds up what the voices
//! and the new notes of these tracks cost, and lets go of the oldest ones if the sum
//! exceeds the [`Budget`] of the core. Each core can plan its own tracks. [`costs`] holds the table of these costs. If a block
//! took too long all the same, a [`PressureState`] lowers the budget for a while.
//!
//! The functions read no clock and change nothing but their own state. Nothing calls them
//! yet.

pub mod costs;
mod cycles;
mod load;
mod plan;
mod pressure;
mod tally;

pub use cycles::Cycles;
pub use load::{NewNote, Sharing, TrackLoad, VoiceLoad, VoiceState};
pub use plan::{CorePlan, TrackPlan, plan};
pub use pressure::{Budget, Pressure, PressureState};
