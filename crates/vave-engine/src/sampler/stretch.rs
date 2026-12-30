use vave_dsp::{FadeOut, TICK_FRAMES, decoder::Speed};

use crate::{Recording, recording::to_f32, voices::Reader};

/// The largest speed at which a stretched chop reads its recording. The reader can read in two
/// places at once, so it may take only half as many samples in each.
const FASTEST: f32 = 2.0;

const TICK: f32 = TICK_FRAMES as f32;

#[expect(
    clippy::cast_precision_loss,
    reason = "a float holds the length exactly"
)]
const TAIL_FRAMES: f32 = FadeOut::FRAMES as f32;

/// The shortest cycle in ticks.
const SHORTEST: u16 = 4;

/// The longest cycle in ticks, whose frames fit into 16 bits.
const LONGEST: u16 = u16::MAX / TICK_FRAMES;

/// The least frames between the starts of two cycles, so that an audio block holds only one.
const APART: u16 = SHORTEST * TICK_FRAMES;

/// Plays a chop in short pieces, called cycles. Each one starts at the place that the tempo has
/// reached, and reads the recording at the speed that the pitch asks for.
#[derive(Clone, Debug)]
pub(super) struct Stretch {
    /// The place that the tempo has reached, as a whole number of samples and a rest below 1.
    place: u32,
    rest: f32,
    /// The frames up to the next cycle, and those since the start of the present one.
    frames: u16,
    passed: u16,
}

/// The part of a recording that a chop plays.
#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub(super) start: u32,
    pub(super) end: u32,
}

/// The cycles that a stretched chop asks for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cycles {
    /// The samples of the recording that they pass in each frame.
    pub(super) speed: f32,
    /// Their length in frames, before it is rounded to ticks.
    pub(super) length: f32,
}

impl Stretch {
    /// Starts the first cycle at the place where the reader stands.
    pub(super) const fn new(place: u32) -> Self {
        Self {
            place,
            rest: 0.0,
            frames: 0,
            passed: 0,
        }
    }

    /// Returns the samples from the place that the tempo has reached to the end.
    pub(super) fn samples_left(&self, end: u32) -> f32 {
        to_f32(end.saturating_sub(self.place)) - self.rest
    }

    pub(super) const fn has_reached(&self, end: u32) -> bool {
        self.place >= end
    }

    /// Prepares the reader for a tick, and starts a new cycle in it if one is due.
    ///
    /// The tempo reaches the end of the chop after `frames_left` frames. A cycle starts so
    /// early that its reader does not reach the end before that, even if the next chop replaces
    /// this one in the last frame of the cycle.
    ///
    /// A pitch that rises just after the start of a cycle can ask for more samples than the reader
    /// has. The reader then stays slower until the next cycle may start.
    #[inline(never)]
    pub(super) fn follow(
        &mut self,
        reader: &mut Reader,
        recording: &Recording<'_>,
        Span { start, end }: Span,
        cycles: Cycles,
        frames_left: f32,
    ) {
        let samples = to_f32(end.saturating_sub(start));
        let fastest = (samples * (1.0 / (f32::from(SHORTEST) * TICK + TAIL_FRAMES))).min(FASTEST);
        let mut speed = cycles.speed.min(fastest).max(Speed::MIN.value());
        let unread = recording.samples_left(reader.decoder());
        let last = (TAIL_FRAMES + TICK).min(frames_left);
        let may_start = self.frames == 0 || self.passed >= APART && unread < last * speed;
        if may_start && !reader.is_moving() {
            let longest = (samples / speed - TAIL_FRAMES) * (1.0 / TICK);
            let ticks = to_u16((cycles.length * (1.0 / TICK) + 0.5).min(longest));
            let ticks = ticks.clamp(SHORTEST, LONGEST);
            let frames = ticks * TICK_FRAMES;
            let needed = (f32::from(frames) + TAIL_FRAMES).min(frames_left) * speed;
            let left = self.samples_left(end).max(needed);
            let place = end.saturating_sub(to_u32(left)).max(start);
            if (to_f32(end.saturating_sub(place)) - unread - 1.0).abs() >= 1.0 {
                reader.move_to(place, frames / 2);
            }
            self.frames = frames;
            self.passed = 0;
        } else if self.passed < APART && unread + 1.0 < (last - 1.0) * speed {
            speed = unread / (last - 1.0);
        }
        if let Ok(speed) = Speed::new(speed.max(Speed::MIN.value())) {
            reader.decoder_mut().set(speed);
        }
    }

    /// Moves on by some frames at the speed of the tempo.
    #[inline(never)]
    pub(super) fn advance(&mut self, speed: Speed, frames: usize) {
        let frames = u16::try_from(frames).unwrap_or(u16::MAX);
        let rest = self.rest + speed.value() * f32::from(frames);
        let whole = to_u32(rest);
        self.rest = rest - to_f32(whole);
        self.place = self.place.saturating_add(whole);
        self.frames = self.frames.saturating_sub(frames);
        self.passed = self.passed.saturating_add(frames);
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast of a number out of range stops at the end of the range"
)]
const fn to_u32(samples: f32) -> u32 {
    samples as u32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast of a number out of range stops at the end of the range"
)]
const fn to_u16(frames: f32) -> u16 {
    frames as u16
}
