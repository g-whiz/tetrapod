use crate::{Norm, cycles::Cycles};

/// How a lane moves from one keyframe to the next.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the interpolation, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    /// Keeps the value of the first keyframe.
    Hold,
    /// Moves in a straight line.
    Linear,
    /// Moves slowly near both keyframes and faster between them.
    Smooth,
}

/// A value of a lane and the time at which it is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keyframe {
    position: u32,
    value: Norm,
}

impl Keyframe {
    /// Creates a keyframe at `position`, counted from the start of the clip in
    /// the unit of [`ClipTime`].
    #[must_use]
    pub const fn new(position: u32, value: Norm) -> Self {
        Self { position, value }
    }
}

/// The time in a clip, in a unit that the caller chooses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipTime {
    length: u32,
    position: u32,
    per_tick: f32,
}

impl ClipTime {
    /// Creates the time `position` in a clip of `length`, which goes on by
    /// `per_tick` in each control tick.
    ///
    /// For a lane, `position` is that of the end of the tick that receives the
    /// segment.
    #[must_use]
    pub const fn new(length: u32, position: u32, per_tick: f32) -> Self {
        Self {
            length,
            position,
            per_tick,
        }
    }
}

const UNITS_PER_SEGMENT: f32 = 4_294_967_296.0;

/// The movement of a lane between two keyframes.
///
/// # Examples
///
/// ```
/// use vave_mod::{Interpolation, Norm, Segment};
///
/// let mut segment = Segment::new(Norm::ZERO, Norm::ONE, Interpolation::Linear, 0, 1 << 30);
/// segment.advance();
/// assert_eq!(segment.value(), 0.25);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    from: Norm,
    to: Norm,
    interpolation: Interpolation,
    phase: u32,
    increment: u32,
}

impl Segment {
    /// Creates a segment that has passed `phase` of its length and passes
    /// `increment` more in each control tick, both in units of 2 to the power of
    /// -32.
    ///
    /// For a lane, `phase` belongs to the end of the tick that receives the
    /// segment. The keyframes may lie at any time, also inside a tick.
    #[must_use]
    pub const fn new(
        from: Norm,
        to: Norm,
        interpolation: Interpolation,
        phase: u32,
        increment: u32,
    ) -> Self {
        Self {
            from,
            to,
            interpolation,
            phase,
            increment,
        }
    }

    /// Finds the segment of a clip that contains `time`, or returns `None` when
    /// no keyframe lies in the clip.
    ///
    /// The function serves a clip whose steps have equal lengths and whose lane
    /// wraps around. For any other times or end of a clip, the caller uses
    /// [`new`](Self::new). The clip wraps around, so the last keyframe leads to the first one, also
    /// before the first keyframe in the first pass. The order of `keyframes` does
    /// not matter, and one that lies past the end of the clip does not count. The
    /// cost grows with the number of keyframes.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "an f32 is far finer than a stored value, and a cast to u32 saturates"
    )]
    #[must_use]
    pub fn in_clip(
        keyframes: &[Keyframe],
        interpolation: Interpolation,
        time: ClipTime,
    ) -> Option<Self> {
        let inside = || {
            keyframes
                .iter()
                .filter(|keyframe| keyframe.position < time.length)
        };
        let position = time.position.checked_rem(time.length)?;
        let from = inside()
            .filter(|keyframe| keyframe.position <= position)
            .max_by_key(|keyframe| keyframe.position)
            .or_else(|| inside().max_by_key(|keyframe| keyframe.position))?;
        let to = inside()
            .filter(|keyframe| keyframe.position > position)
            .min_by_key(|keyframe| keyframe.position)
            .or_else(|| inside().min_by_key(|keyframe| keyframe.position))?;
        let distance = |start: u32, end: u32| {
            if end >= start {
                end - start
            } else {
                time.length - start + end
            }
        };
        let elapsed = distance(from.position, position);
        let length = match distance(from.position, to.position) {
            0 => time.length,
            length => length,
        };
        let scale = UNITS_PER_SEGMENT / length as f32;
        Some(Self::new(
            from.value,
            to.value,
            interpolation,
            (elapsed as f32 * scale) as u32,
            (time.per_tick * scale + 0.5) as u32,
        ))
    }

    /// Moves one control tick ahead, at most to the second keyframe.
    ///
    /// The function is safe to call in the audio path.
    pub const fn advance(&mut self) {
        self.phase = self.phase.saturating_add(self.increment);
    }

    /// Returns the value at the current time, which never leaves the range
    /// between the two keyframes.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn value(&self) -> f32 {
        let (from, to) = (self.from.to_f32(), self.to.to_f32());
        let t = Cycles::fraction_of(self.phase);
        match self.interpolation {
            Interpolation::Hold => from,
            Interpolation::Linear => from + (to - from) * t,
            Interpolation::Smooth => from + (to - from) * (t * t * (3.0 - 2.0 * t)),
        }
    }

    pub(crate) const fn held(self) -> Self {
        Self {
            interpolation: Interpolation::Hold,
            ..self
        }
    }
}
