use crate::{
    gain::{FADE_SHAPE, POINT_FRAMES},
    ramp::{Line, Ramps},
};

#[expect(clippy::cast_possible_truncation, reason = "a fade has 8 points")]
const POINTS: u8 = FADE_SHAPE.len() as u8;

/// A setting of a few choices, and the fade from the one before it.
///
/// Another choice during a fade waits until it is over, and then only the newest one counts.
#[derive(Clone, Debug)]
pub(crate) struct ChoiceFade<T> {
    pub(crate) old: T,
    pub(crate) new: T,
    /// The choice that follows when the fade is over.
    pub(crate) wanted: T,
    /// The number of points of [`FADE_SHAPE`] that have begun.
    points: u8,
    old_share: Ramps<1, POINT_FRAMES>,
}

impl<T: Copy + PartialEq> ChoiceFade<T> {
    pub(crate) const fn new(choice: T) -> Self {
        Self {
            old: choice,
            new: choice,
            wanted: choice,
            points: POINTS,
            old_share: Ramps::new([0.0]),
        }
    }

    /// Returns how many of the next `limit` frames belong to one straight part of a fade,
    /// or 0 without a fade. It starts the next part or the next fade if one is due.
    pub(crate) fn moving_frames(&mut self, limit: usize) -> usize {
        let moving = self.old_share.moving_frames(limit);
        if moving > 0 || limit == 0 {
            return moving;
        }
        if self.points >= POINTS {
            if self.wanted == self.new {
                return 0;
            }
            *self = Self {
                old: self.new,
                new: self.wanted,
                wanted: self.wanted,
                points: 0,
                old_share: Ramps::new([1.0]),
            };
        }
        if let Some(share) = FADE_SHAPE.get(usize::from(self.points)) {
            self.old_share.set_target([*share]);
            self.points += 1;
        }
        self.old_share.moving_frames(limit)
    }

    /// Returns whether a fade goes on or is due.
    pub(crate) fn is_fading(&self) -> bool {
        self.wanted != self.new || self.points < POINTS || self.old_share.moving_frames(1) > 0
    }

    /// Returns the share of the old choice in each of the frames that
    /// [`moving_frames`](Self::moving_frames) allows.
    #[inline]
    pub(crate) fn old_share(&self) -> Line<1> {
        self.old_share.line()
    }

    /// Moves `frames` ahead.
    #[inline]
    pub(crate) fn skip(&mut self, frames: usize) {
        self.old_share.skip(frames);
    }
}
