use crate::{Picture, Region, Shown, Time, canvas::Canvas};

/// The time from the start of a picture to that of the next one.
const ROUND_MILLIS: u32 = 40;
/// The least time that a picture gets before the decoration interrupts it.
const PICTURE_MILLIS: u32 = 20;
/// A picture that starts later than this does not make the next one earlier.
const LATE_MILLIS: u32 = 48;

/// What the next step of the display is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Turn {
    /// What moves by itself is due or not complete.
    Decoration,
    /// A picture is drawn, after the decoration.
    Picture,
    /// The rest of the round, in which nothing is left to draw.
    Nothing,
}

/// Decides when a [`Picture`] draws what changed, and when its decoration.
///
/// A round starts every 40 ms with the decoration. A picture follows. If it is not complete when
/// the next round is due, it stops for the decoration of that round and then goes on, but it gets
/// at least 20 ms in each round. The next picture then begins at once, without waiting for another
/// round, because a display that is a little too slow would otherwise show only every second
/// picture. Decoration that moves once in each round therefore shows every
/// move, and never two at once. It comes first because it takes about the same time in each round. After a
/// picture, it would come later in a round in which much changes, and the move would look uneven.
#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    /// What the last step was for, or what follows if it completed that.
    turn: Turn,
    /// The start of the round, or nothing before the first one.
    start: Option<Time>,
    /// The time of the last step of the decoration.
    decorated: Time,
    /// Whether the present picture began in an earlier round.
    is_behind: bool,
    /// Whether the next step begins a picture in the middle of a round.
    begins_at_once: bool,
}

impl Default for Schedule {
    fn default() -> Self {
        Self::new()
    }
}

impl Schedule {
    /// Creates a schedule that begins with a round.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            turn: Turn::Nothing,
            start: None,
            decorated: Time::from_millis(0),
            is_behind: false,
            begins_at_once: false,
        }
    }

    /// Returns what the next step at the time `now` is for.
    #[must_use]
    pub const fn turn(self, now: Time) -> Turn {
        match (self.turn, self.start) {
            (Turn::Nothing, Some(start)) if now.millis_since(start) < ROUND_MILLIS => Turn::Nothing,
            (Turn::Nothing, _) => Turn::Decoration,
            _ if self.is_late(now) => Turn::Decoration,
            (turn, _) => turn,
        }
    }

    /// Returns whether the next step at the time `now` interrupts a picture that takes longer
    /// than its round. Decoration moves to the time of [`round`](Self::round) before that step.
    #[must_use]
    pub const fn is_late(self, now: Time) -> bool {
        match (self.turn, self.start) {
            (Turn::Picture, Some(start)) => {
                now.millis_since(start) >= ROUND_MILLIS
                    && now.millis_since(self.decorated) >= PICTURE_MILLIS
            }
            _ => false,
        }
    }

    /// Returns whether the next step at the time `now` begins what leads to a new picture: a
    /// round, or the picture itself after one that took longer than its round. The caller then
    /// gives the picture its values with
    /// [`Session::sample_values`](crate::Session::sample_values).
    #[must_use]
    pub const fn begins_picture(self, now: Time) -> bool {
        let begins_round =
            matches!(self.turn, Turn::Nothing) && matches!(self.turn(now), Turn::Decoration);
        begins_round || self.begins_at_once
    }

    /// Returns the time of the round, which is 40 ms after the last one unless the display was
    /// too slow. After a complete picture, decoration moves to this time, and the next round
    /// shows it.
    #[must_use]
    pub fn round(self) -> Time {
        self.start.unwrap_or(Time::from_millis(0))
    }

    /// Takes the next step at the time `now`, with `shown`, `draw`, and `show` as for
    /// [`Picture::draw_next`]. Returns whether it has completed a picture.
    pub fn step(
        &mut self,
        now: Time,
        picture: &mut Picture,
        shown: Shown,
        draw: impl Fn(&mut Canvas<'_>),
        show: impl FnOnce(Region<'_>),
    ) -> bool {
        let turn = self.turn(now);
        self.begins_at_once = false;
        if turn != self.turn {
            if self.turn == Turn::Picture {
                picture.pause();
                self.is_behind = true;
            }
            let on_time = self
                .start
                .filter(|start| now.millis_since(*start) < LATE_MILLIS)
                .map(|start| start.after(ROUND_MILLIS));
            self.start = Some(on_time.unwrap_or(now));
            self.turn = turn;
        }
        match turn {
            Turn::Decoration => {
                self.decorated = now;
                if picture.decorate_next(shown, draw, show) {
                    self.turn = Turn::Picture;
                }
                false
            }
            Turn::Picture => {
                let is_complete = picture.draw_next(shown, draw, show);
                if is_complete {
                    self.begins_at_once = core::mem::take(&mut self.is_behind);
                    if !self.begins_at_once {
                        self.turn = Turn::Nothing;
                    }
                }
                is_complete
            }
            Turn::Nothing => false,
        }
    }
}
