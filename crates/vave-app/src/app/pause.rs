use vave_ui::{Interface, Picture, Region, Schedule, Session, Time, Turn, canvas::Canvas};

use crate::{Input, PanelLights};

/// The instrument between two steps of a write to the flash.
///
/// It plays nothing, and the interface obeys nothing but the ends of what was held.
#[derive(Debug)]
pub struct Pause<'a> {
    pub(super) interface: &'a mut Interface,
    pub(super) session: &'a mut Session,
    pub(super) picture: &'a mut Picture,
    pub(super) schedule: &'a mut Schedule,
}

impl Pause<'_> {
    /// Takes a press, a release, or a turn, as [`App::take`](crate::App::take) does.
    ///
    /// Returns the input if it is not for the interface but for the sound.
    pub fn take(&mut self, input: Input, now: Time) -> Option<Input> {
        let Input::Event(event) = input else {
            return Some(input);
        };
        self.interface.handle(event, self.session, now);
        None
    }

    /// Lets the time pass, as [`App::advance`](crate::App::advance) does.
    pub fn advance(&mut self, now: Time) {
        self.interface.advance(self.session, now);
    }

    /// Returns the lights of the panel, as [`App::lights`](crate::App::lights) does.
    #[must_use]
    pub fn lights(&self, now: Time) -> PanelLights {
        lights(self.interface, self.session, now)
    }

    /// Draws the next part of the picture when it is due, and passes each region that changed
    /// to `show`. Returns whether it has done any work.
    pub fn draw_next(&mut self, now: Time, show: impl FnMut(Region<'_>)) -> bool {
        if self.schedule.turn(now) == Turn::Nothing {
            return false;
        }
        draw_step(
            self.interface,
            self.session,
            (self.picture, self.schedule),
            now,
            show,
        );
        true
    }
}

pub(super) fn lights(interface: &Interface, session: &Session, now: Time) -> PanelLights {
    PanelLights {
        on: interface.lights(session, now).by_number(),
        pulsing: [0; 2],
    }
}

/// Draws the next part of the picture, and returns whether the picture is whole now.
pub(super) fn draw_step(
    interface: &mut Interface,
    session: &Session,
    (picture, schedule): (&mut Picture, &mut Schedule),
    now: Time,
    show: impl FnMut(Region<'_>),
) -> bool {
    if schedule.is_late(now) {
        interface.move_water(session, schedule.round());
    }
    let shown = interface.shown(session, now);
    let draw = |canvas: &mut Canvas<'_>| {
        interface.draw(canvas, session, now);
    };
    let is_whole = schedule.step(now, picture, shown, draw, show);
    if is_whole {
        interface.move_water(session, schedule.round());
    }
    is_whole
}
