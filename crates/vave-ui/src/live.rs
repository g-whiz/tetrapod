//! Where the modulators have moved the values on the screen.
//!
//! The engine reports the values that it has applied to the sound, so the screen computes no
//! modulation of its own.

use vave_dsp::SAMPLE_RATE;
use vave_engine::SHOWN_PARAMETERS;
use vave_mod::{Curve, Place};
use vave_seq::{BLOCK_FRAMES, TRACKS, TrackIndex};

use crate::modulators::Destination;

/// A parameter that a screen shows and that a modulator moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Want {
    pub(crate) destination: Destination,
    /// The curve in which the engine reports the value.
    pub(crate) curve: Curve,
    /// Whether the picture changes with the value. Otherwise only its mark moves.
    pub(crate) is_drawn: bool,
}

/// These parameters of each track.
pub(crate) type Wanted = [[Option<Want>; SHOWN_PARAMETERS]; TRACKS];

/// Where the modulators have moved a value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Moved {
    /// At this place, from 0 to 1.
    At(f32),
    /// To and fro, too fast for the pictures of the display.
    Blurred,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a rate in whole hertz is above 0 and fits"
)]
const SECOND: u32 = SAMPLE_RATE as u32;
/// The longest cycle that is too fast to be followed. With 25 pictures in a second, a faster
/// cycle has so few of them that it looks like another, slower one.
const FAST_CYCLE: u32 = SECOND / 6;
/// The longest cycle of a value that stays blurred, so that a cycle between both does not
/// change its look all the time.
const SLOW_CYCLE: u32 = SECOND / 4;
/// The least way back that counts as a turn, as a part of the range.
const TURN: f32 = 0.01;

/// The way of a value over the last blocks.
#[derive(Clone, Copy, Debug)]
struct Movement {
    place: f32,
    /// The furthest place in the present direction.
    furthest: f32,
    is_rising: bool,
    /// The frames of the last three turns, with the newest first.
    turns: [Option<u32>; 3],
    is_blurred: bool,
}

impl Movement {
    const fn new(place: f32) -> Self {
        Self {
            place,
            furthest: place,
            is_rising: true,
            turns: [None; 3],
            is_blurred: false,
        }
    }

    fn follow(&mut self, place: f32, now: u32) {
        self.place = place;
        let ahead = if self.is_rising {
            place - self.furthest
        } else {
            self.furthest - place
        };
        if ahead >= 0.0 {
            self.furthest = place;
        } else if ahead < -TURN {
            self.is_rising = !self.is_rising;
            self.furthest = place;
            let [newest, second, _] = self.turns;
            self.turns = [Some(now), newest, second];
        }
        let longest = if self.is_blurred {
            SLOW_CYCLE
        } else {
            FAST_CYCLE
        };
        let is_within = |later: u32, earlier: u32| later.wrapping_sub(earlier) < longest;
        self.is_blurred = match self.turns {
            [Some(newest), Some(_), Some(oldest)] => {
                is_within(newest, oldest) && is_within(now, newest)
            }
            _ => false,
        };
    }
}

#[derive(Clone, Copy, Debug)]
struct Value {
    want: Want,
    /// Nothing before the engine has reported the value.
    movement: Option<Movement>,
    sampled: Option<Moved>,
}

/// The values that the present screen has asked for, with their reports.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Live {
    values: [[Option<Value>; SHOWN_PARAMETERS]; TRACKS],
    now: u32,
}

impl Live {
    pub(crate) const fn new() -> Self {
        Self {
            values: [[None; SHOWN_PARAMETERS]; TRACKS],
            now: 0,
        }
    }

    /// Forgets every value and report, without a new value on the stack.
    pub(crate) fn start_anew(&mut self) {
        let Self { values, now } = self;
        values.as_flattened_mut().fill(None);
        *now = 0;
    }

    /// Asks for these parameters from the next block on. One that stays in its place keeps its
    /// movement.
    pub(crate) fn want(&mut self, wanted: &Wanted) {
        let places = self.values.as_flattened_mut().iter_mut();
        for (present, wanted) in places.zip(wanted.as_flattened()) {
            let is_same = |present: Value| *wanted == Some(present.want);
            if !present.is_some_and(is_same) {
                *present = wanted.map(|want| Value {
                    want,
                    movement: None,
                    sampled: None,
                });
            }
        }
    }

    fn track(&self, track: TrackIndex) -> impl Iterator<Item = &Value> {
        let values = self.values.get(usize::from(track.number()));
        values.into_iter().flatten().flatten()
    }

    pub(crate) fn parameters(&self, track: TrackIndex) -> impl Iterator<Item = (Place, u8)> {
        self.track(track)
            .map(|value| (value.want.destination.place, value.want.destination.number))
    }

    /// Moves the time of the reports on by a block.
    pub(crate) fn next_block(&mut self) {
        self.now = self.now.wrapping_add(BLOCK_FRAMES.into());
    }

    pub(crate) fn report(
        &mut self,
        track: TrackIndex,
        reported: impl IntoIterator<Item = Option<f32>>,
    ) {
        let now = self.now;
        let values = self.values.get_mut(usize::from(track.number()));
        let values = values.into_iter().flatten().flatten();
        let reported = reported.into_iter().chain(core::iter::repeat(None));
        for (value, reported) in values.zip(reported) {
            value.movement = reported.map(|reported| {
                let place = value.want.curve.place_of(reported);
                let mut movement = value.movement.unwrap_or(Movement::new(place));
                movement.follow(place, now);
                movement
            });
        }
    }

    /// Takes the present places for the next picture, so that all of its parts agree.
    #[inline(never)]
    pub(crate) fn sample(&mut self) {
        for value in self.values.as_flattened_mut().iter_mut().flatten() {
            value.sampled = value.movement.map(|movement| {
                if movement.is_blurred {
                    Moved::Blurred
                } else {
                    Moved::At(movement.place)
                }
            });
        }
    }

    /// Returns where a value was at the last sample, or `None` if the engine has not reported it.
    pub(crate) fn moved(&self, track: TrackIndex, destination: Destination) -> Option<Moved> {
        let mut values = self.track(track);
        values
            .find(|value| value.want.destination == destination)?
            .sampled
    }

    /// Returns the last samples of the values of a track.
    pub(crate) fn moves(&self, track: TrackIndex) -> impl Iterator<Item = (Destination, Moved)> {
        self.track(track)
            .filter_map(|value| Some((value.want.destination, value.sampled?)))
    }

    /// Returns the samples of a track that change the picture, in a form that compares fast. Places
    /// that look the same are equal.
    pub(crate) fn key(&self, track: TrackIndex) -> [i16; SHOWN_PARAMETERS] {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a place is at most 1, so the product fits"
        )]
        let key = |value: &Value| match value.sampled {
            None => -2,
            Some(Moved::Blurred) => -1,
            Some(Moved::At(place)) => (place * 1024.0) as i16,
        };
        let mut keys = [-2; SHOWN_PARAMETERS];
        for (place, value) in keys
            .iter_mut()
            .zip(self.track(track).filter(|value| value.want.is_drawn))
        {
            *place = key(value);
        }
        keys
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    extern crate std;

    use alloc::vec::Vec;

    use super::{BLOCK_FRAMES, Movement, SECOND};

    /// Returns whether a value is blurred at the end of each half of a second, after a whole
    /// second with each of these rates.
    fn blurred(rates: &[f32], wave: fn(f32) -> f32) -> Vec<bool> {
        let mut movement = Movement::new(0.5);
        let mut looks = Vec::new();
        let (mut now, mut turns) = (0_u32, 0.0_f32);
        for rate in rates {
            for _ in 0..SECOND / u32::from(BLOCK_FRAMES) {
                now += u32::from(BLOCK_FRAMES);
                turns += rate * f32::from(BLOCK_FRAMES) / super::SAMPLE_RATE;
                movement.follow(0.5 + 0.4 * wave(turns), now);
            }
            looks.push(movement.is_blurred);
        }
        looks
    }

    fn sine(turns: f32) -> f32 {
        (turns * core::f32::consts::TAU).sin()
    }

    fn square(turns: f32) -> f32 {
        if turns.fract() < 0.5 { 1.0 } else { -1.0 }
    }

    #[test]
    fn a_fast_cycle_is_blurred_until_it_is_clearly_slow() {
        for wave in [sine, square, f32::fract] {
            let looks = blurred(&[1.0, 5.0, 8.0, 5.0, 3.0, 5.0, 20.0, 0.0], wave);
            assert_eq!(looks, [false, false, true, true, false, false, true, false]);
        }
    }

    #[test]
    fn a_small_tremble_on_the_way_is_no_turn() {
        let mut movement = Movement::new(0.0);
        for block in 0_u16..300 {
            let tremble = if block % 2 == 0 { 0.004 } else { -0.004 };
            let now = u32::from(block) * u32::from(BLOCK_FRAMES);
            movement.follow(f32::from(block) / 300.0 + tremble, now);
            assert!(!movement.is_blurred);
        }
    }
}
