//! The screens of the modulators, and what LFO does while it is held.

use vave_mod::{ModulatorKind, STEPS, SlotIndex};
use vave_seq::HistoryError;

use super::{Interface, Screen, moved};
use crate::{
    Button, Knob, Session,
    control::Light,
    modulators::{self, Destination, Field, Fields, Limit, Part, is_movable},
};

/// The selected modulator, and what its page shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct ModulationView {
    slot: SlotIndex,
    page: u8,
    step: u8,
    lfo: Lfo,
    /// The limit that the last turn has met.
    limit: Option<Limit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lfo {
    Up,
    Down,
    /// It is down, and a knob has turned since.
    Assigning,
}

impl ModulationView {
    pub(super) fn new() -> Self {
        Self {
            slot: Self::slot(0),
            page: 0,
            step: 0,
            lfo: Lfo::Up,
            limit: None,
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "a track has a first modulator, and the number is limited"
    )]
    fn slot(number: u8) -> SlotIndex {
        let last = SlotIndex::all().last();
        let slot = SlotIndex::new(number).ok().or(last);
        slot.expect("a track has modulators")
    }

    /// Selects the first modulator. LFO stays held if it is.
    pub(super) fn look_from_start(&mut self) {
        *self = Self {
            lfo: self.lfo,
            ..Self::new()
        };
    }

    pub(super) const fn is_lfo_held(self) -> bool {
        !matches!(self.lfo, Lfo::Up)
    }

    pub(super) const fn forget_limit(&mut self) {
        self.limit = None;
    }

    pub(super) const fn release_lfo(&mut self) {
        self.lfo = Lfo::Up;
    }
}

impl Interface {
    /// Returns the selected modulator.
    pub(crate) const fn modulator(&self) -> SlotIndex {
        self.modulation.slot
    }

    /// Returns whether a modulator uses up the connections that the last turn asked for.
    pub(crate) fn is_full(&self, session: &Session, slot: SlotIndex) -> bool {
        let modulators = session.modulation().track(self.track);
        let limit = self.modulation.limit;
        limit.is_some_and(|limit| modulators.fills(slot, limit, self.modulator()))
    }

    fn note_limit(&mut self, result: Result<Option<Limit>, HistoryError>) {
        let limit = result.as_ref().ok().copied().flatten();
        self.modulation.limit = limit;
        self.note(result.map(drop));
    }

    /// Returns the selected step of the steps modulator.
    pub(crate) const fn modulator_step(&self) -> u8 {
        self.modulation.step
    }

    /// Returns whether the screen shows what the selected modulator moves, in place of the
    /// values themselves.
    pub(crate) fn is_assigning(&self) -> bool {
        self.modulation.lfo == Lfo::Assigning && self.shows_parameters()
    }

    fn shows_parameters(&self) -> bool {
        matches!(self.screen, Screen::Track | Screen::Sound)
    }

    /// Returns the parameters that knobs 1 to 4 change on the present screen. A modulator can
    /// be assigned to each of them that it can move.
    pub(crate) fn destinations(&self, session: &Session) -> [Option<Destination>; 4] {
        if !self.shows_parameters() {
            return [None; 4];
        }
        let numbers = self.sound_knobs(session).unwrap_or_default();
        numbers.map(|number| Destination::of_value(self.track, number?))
    }

    fn modulator_kind(&self, session: &Session) -> ModulatorKind {
        let modulators = session.modulation().track(self.track);
        modulators.get(self.modulator()).kind()
    }

    /// Returns the number of the page of the selected modulator that is in view.
    pub(crate) fn modulator_page(&self, session: &Session) -> u8 {
        let last = modulators::pages(self.modulator_kind(session)).len() - 1;
        u8::try_from(last).map_or(self.modulation.page, |last| self.modulation.page.min(last))
    }

    /// Returns what knobs 1 to 4 change on the page of the selected modulator.
    pub(crate) fn modulator_fields(&self, session: &Session) -> Fields {
        let pages = modulators::pages(self.modulator_kind(session));
        let page = pages.get(usize::from(self.modulator_page(session)));
        page.copied().unwrap_or_default()
    }

    /// Returns whether the white keys select a step.
    pub(super) fn selects_steps(&self, session: &Session) -> bool {
        self.screen == Screen::Modulator
            && self.modulator_fields(session).contains(&Some(Field::Step))
    }

    /// Returns the light of a white key that selects a step.
    pub(super) fn light_of_step(&self, number: u8, session: &Session) -> Light {
        let settings = session.modulation().track(self.track).get(self.modulator());
        if number == self.modulation.step {
            Light::Pulse
        } else {
            Light::solid_if(number <= settings.choice("Length"))
        }
    }

    pub(super) fn select_modulator_step(&mut self, number: u8) {
        if usize::from(number) < STEPS {
            self.modulation.step = number;
        }
    }

    /// Returns the light of a button while LFO is held.
    pub(super) const fn light_with_lfo(button: Button) -> Light {
        Light::solid_if(matches!(button, Button::Edit | Button::Lfo))
    }

    pub(super) const fn hold_lfo(&mut self) {
        self.modulation.lfo = Lfo::Down;
    }

    /// Does what a button does while LFO is held.
    pub(super) fn press_with_lfo(&mut self, button: Button, session: &mut Session) {
        if button == Button::Edit {
            self.modulation.release_lfo();
            self.show(Screen::Modulators, session);
        }
    }

    /// Does what a knob does while LFO is held.
    pub(super) fn turn_with_lfo(&mut self, knob: Knob, detents: i8, session: &mut Session) {
        if !self.shows_parameters() {
            return;
        }
        let number = match knob {
            Knob::Algorithm => {
                self.modulation.lfo = Lfo::Assigning;
                return self.turn_modulator(detents);
            }
            Knob::One => 0,
            Knob::Two => 1,
            Knob::Three => 2,
            Knob::Four => 3,
            Knob::Select | Knob::Presets => return,
        };
        self.modulation.lfo = Lfo::Assigning;
        let destinations = self.destinations(session);
        let Some(destination) = destinations.get(number).copied().flatten() else {
            return;
        };
        let parameter = session.parameter(self.track, destination);
        if parameter.is_some_and(|(descriptor, _)| is_movable(&descriptor)) {
            let slot = self.modulator();
            let result = session.turn_assignment(self.track, slot, destination, detents);
            self.note_limit(result);
        }
    }

    /// Selects another modulator.
    pub(super) fn turn_modulator(&mut self, detents: i8) {
        let slot = moved(self.modulation.slot.number(), detents, vave_mod::SLOTS);
        self.modulation.slot = ModulationView::slot(slot);
        self.modulation.page = 0;
    }

    pub(super) fn turn_modulator_kind(&mut self, detents: i8, session: &mut Session) {
        let result = session.turn_modulator_kind(self.track, self.modulator(), detents);
        self.modulation.page = 0;
        self.note_limit(result);
    }

    /// Opens the pages of the selected modulator.
    pub(super) fn open_modulator(&mut self, session: &mut Session) {
        self.modulation.page = 0;
        self.show(Screen::Modulator, session);
    }

    /// Returns the page of the modulator that an octave button leads to, if there is one.
    pub(super) fn next_modulator_page(&self, direction: i8, session: &Session) -> Option<u8> {
        let count = modulators::pages(self.modulator_kind(session)).len();
        let page = self.modulator_page(session).checked_add_signed(direction)?;
        (usize::from(page) < count).then_some(page)
    }

    pub(super) const fn show_modulator_page(&mut self, page: u8) {
        self.modulation.page = page;
    }

    /// Changes the value that a knob has on the page of a modulator.
    pub(super) fn turn_field(&mut self, knob: usize, detents: i8, session: &mut Session) {
        let (track, slot) = (self.track, self.modulator());
        let result = match self.modulator_fields(session).get(knob).copied().flatten() {
            None => return,
            Some(Field::Parameter(name)) => session.turn_modulator(track, slot, name, detents),
            Some(Field::Step) => {
                session.turn_modulator_step(track, slot, self.modulation.step, detents)
            }
        };
        self.note(result);
    }

    /// Selects the modulator that an undo has changed, if a screen of modulators shows.
    pub(super) const fn show_changed_modulator(&mut self, part: Part) {
        if let Part::Item(slot, _) = part
            && matches!(self.screen, Screen::Modulators | Screen::Modulator)
        {
            self.modulation.slot = slot;
        }
    }
}
