use crate::{Picture, Region, Shown, Time, canvas::Canvas};

/// The pause after a picture.
const PAUSE_MILLIS: u32 = 40;

/// What the next step of the display is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Turn {
    /// A picture is due or not complete.
    Picture,
    /// The pause after a picture, in which decoration still moves.
    Decoration,
    /// The rest of the pause, in which nothing is left to draw.
    Nothing,
}

/// Decides when a [`Picture`] draws what changed, and when its decoration.
///
/// A picture is due 40 ms after the end of the last one. In between, decoration that moves by
/// itself goes on until none is left.
#[derive(Clone, Copy, Debug)]
pub struct Schedule {
    /// What the last step was for, or what follows if it completed that.
    turn: Turn,
    /// The end of the last picture.
    end: Time,
}

impl Default for Schedule {
    fn default() -> Self {
        Self::new()
    }
}

impl Schedule {
    /// Creates a schedule that begins with a picture.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            turn: Turn::Picture,
            end: Time::from_millis(0),
        }
    }

    /// Returns what the next step at the time `now` is for.
    #[must_use]
    pub const fn turn(self, now: Time) -> Turn {
        if now.millis_since(self.end) >= PAUSE_MILLIS {
            Turn::Picture
        } else {
            self.turn
        }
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
        self.turn = self.turn(now);
        match self.turn {
            Turn::Picture => {
                let is_complete = picture.draw_next(shown, draw, show);
                if is_complete {
                    self.turn = Turn::Decoration;
                    self.end = now;
                }
                is_complete
            }
            Turn::Decoration => {
                if picture.decorate_next(shown, draw, show) {
                    self.turn = Turn::Nothing;
                }
                false
            }
            Turn::Nothing => false,
        }
    }
}
