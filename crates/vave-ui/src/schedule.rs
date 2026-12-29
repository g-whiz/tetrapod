use crate::{Picture, Region, Shown, Time, canvas::Canvas};

/// The time from the start of a picture to that of the next one.
const ROUND_MILLIS: u32 = 40;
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
/// A round starts every 40 ms with the decoration. A picture follows, and the next round waits
/// until it is complete. Decoration that moves once in each round therefore shows every move, and
/// never two at once. It comes first because it takes about the same time in each round. After a
/// picture, it would come later in a round in which much changes, and the move would look uneven.
#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    /// What the last step was for, or what follows if it completed that.
    turn: Turn,
    /// The start of the round, or nothing before the first one.
    start: Option<Time>,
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
        }
    }

    /// Returns what the next step at the time `now` is for.
    #[must_use]
    pub const fn turn(self, now: Time) -> Turn {
        match (self.turn, self.start) {
            (Turn::Nothing, Some(start)) if now.millis_since(start) < ROUND_MILLIS => Turn::Nothing,
            (Turn::Nothing, _) => Turn::Decoration,
            (turn, _) => turn,
        }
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
        if turn != self.turn {
            let on_time = self
                .start
                .filter(|start| now.millis_since(*start) < LATE_MILLIS)
                .map(|start| start.after(ROUND_MILLIS));
            self.start = Some(on_time.unwrap_or(now));
            self.turn = turn;
        }
        match turn {
            Turn::Decoration => {
                if picture.decorate_next(shown, draw, show) {
                    self.turn = Turn::Picture;
                }
                false
            }
            Turn::Picture => {
                let is_complete = picture.draw_next(shown, draw, show);
                if is_complete {
                    self.turn = Turn::Nothing;
                }
                is_complete
            }
            Turn::Nothing => false,
        }
    }
}
