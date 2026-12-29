//! The screens of the modulators, and what LFO does while it is held.

use vave_engine::SHOWN_PARAMETERS;
use vave_mod::{Amount, ModulatorKind, Place, SlotIndex};
use vave_seq::{HistoryError, TRACKS, TrackIndex};

use super::{Interface, Screen, moved};
use crate::{
    Button, HitIndex, Knob, MixerRow, Session, TrackKind,
    control::Light,
    live::Wanted,
    modulators::{
        self, Connection, Destination, Field, Fields, Limit, Part, SelectedConnection, is_movable,
    },
};

/// The selected modulator, and what its page shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct ModulationView {
    slot: SlotIndex,
    page: u8,
    step: u8,
    connection: SelectedConnection,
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
            connection: SelectedConnection::default(),
            lfo: Lfo::Up,
            limit: None,
        }
    }

    #[expect(clippy::expect_used, reason = "the number is limited")]
    fn slot(number: u8) -> SlotIndex {
        SlotIndex::new(number).expect("a track has the modulator")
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

    /// Returns whether knobs 1 to 4 change something that a modulator can move.
    pub(super) fn shows_parameters(&self) -> bool {
        matches!(
            self.screen,
            Screen::Overview
                | Screen::Mixer
                | Screen::Track
                | Screen::Sound
                | Screen::Inserts
                | Screen::Insert
        )
    }

    /// Returns the parameters that knobs 1 to 4 change on the present screen, each with its
    /// track. A modulator can be assigned to each of them that it can move.
    pub(crate) fn destinations(&self, session: &Session) -> [Option<(TrackIndex, Destination)>; 4] {
        let of_track = |destination| (self.track, destination);
        match self.screen {
            Screen::Overview => channels(MixerRow::Level),
            Screen::Mixer => channels(self.mixer_row()),
            Screen::Track | Screen::Sound => {
                let numbers = self.sound_knobs(session).unwrap_or_default();
                numbers.map(|number| Destination::of_value(self.track, number?).map(of_track))
            }
            Screen::Insert => {
                let place = Place::Insert(self.slot());
                let destination = |number| Destination { place, number };
                self.effect_knobs(session)
                    .map(|number| number.map(destination).map(of_track))
            }
            Screen::Inserts => {
                let mut slots = session.effects().slots(self.track);
                [(); 4].map(|()| {
                    let (slot, effect) = slots.next()?;
                    let place = Place::Insert(slot);
                    let destination = effect.mix().map(|number| Destination { place, number });
                    destination.map(of_track)
                })
            }
            Screen::Effects
            | Screen::Macros
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::Steps
            | Screen::Note
            | Screen::Chop
            | Screen::Engines
            | Screen::Modulators
            | Screen::Modulator
            | Screen::Connections
            | Screen::Sends
            | Screen::Projects
            | Screen::SaveQuestion => [None; 4],
        }
    }

    /// Asks for the values that the present screen draws and that a modulator moves.
    ///
    /// It is a function of its own, because its caller runs from RAM, and this part is rare.
    #[inline(never)]
    pub(super) fn want_values(&self, session: &mut Session) {
        let wanted = self.wanted_values(session);
        session.want_values(&wanted);
    }

    /// Returns the values that the present screen draws and that a modulator moves. Those
    /// of the knobs come first, because the list of the engine can be too short for all.
    fn wanted_values(&self, session: &Session) -> Wanted {
        let mut wanted: Wanted = [[None; SHOWN_PARAMETERS]; TRACKS];
        let mut want = |track: TrackIndex, destination: Destination| {
            let modulators = session.modulation().track(track);
            let of_track = wanted.get_mut(usize::from(track.number()));
            let (Some(of_track), Some((descriptor, _)), Some(_)) = (
                of_track,
                session.parameter(track, destination),
                modulators.reach(destination),
            ) else {
                return;
            };
            let value = Some((destination, descriptor.curve()));
            let mut places = of_track.iter_mut();
            if let Some(place) = places.find(|place| place.is_none() || **place == value) {
                *place = value;
            }
        };
        let shows_channels = self.screen == Screen::Mixer;
        if !shows_channels && (self.screen != Screen::Overview || self.is_assigning()) {
            for (track, destination) in self.destinations(session).into_iter().flatten() {
                want(track, destination);
            }
        }
        let place = match self.screen {
            Screen::Mixer => Place::Channel,
            Screen::Insert => Place::Insert(self.slot()),
            Screen::Sound => Place::Instrument,
            Screen::Track if Session::kind(self.track) == TrackKind::Synthesizer => {
                Place::Instrument
            }
            _ => return wanted,
        };
        let is_kit = Session::kind(self.track) == TrackKind::Drums;
        let is_shown = |track: TrackIndex, number: u8| {
            let is_of_hit = HitIndex::of_value(number).is_some_and(|(hit, _)| hit == self.hit());
            let is_drawn = !is_kit || place != Place::Instrument || is_of_hit;
            shows_channels || track == self.track && is_drawn
        };
        for track in TrackIndex::all() {
            for (_, assignment) in session.modulation().track(track).on(place) {
                let (place, number) = assignment.target();
                if is_shown(track, number) {
                    want(track, Destination { place, number });
                }
            }
        }
        wanted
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
    pub(crate) fn selects_steps(&self, session: &Session) -> bool {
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

    pub(super) const fn select_modulator_step(&mut self, number: u8) {
        self.modulation.step = number;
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

    /// Does what a knob does while LFO is held. A knob of another track also selects that track,
    /// whose modulator the screen then shows.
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
        let Some((track, destination)) = destinations.get(number).copied().flatten() else {
            return;
        };
        self.track = track;
        let parameter = session.parameter(self.track, destination);
        if parameter.is_some_and(|(descriptor, _)| is_movable(&descriptor)) {
            let slot = self.modulator();
            let result = session.turn_assignment(self.track, slot, (destination, None), detents);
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

    /// Opens the list of what the selected modulator moves.
    pub(super) fn open_connections(&mut self, session: &mut Session) {
        self.modulation.connection = SelectedConnection::default();
        self.show(Screen::Connections, session);
    }

    /// Returns the connections of the selected modulator in the order of their list.
    pub(crate) fn connections(&self, session: &Session) -> impl Iterator<Item = Connection> {
        let modulators = session.modulation().track(self.track);
        modulators.connections(self.modulator(), self.modulation.connection)
    }

    /// Returns the row of the selected connection in the list, and the number of rows.
    pub(crate) fn connection_row(&self, session: &Session) -> (usize, usize) {
        let selected = self.modulation.connection.index;
        self.connections(session)
            .fold((0, 0), |(row, count), connection| {
                let is_before = connection.index < selected;
                (row + usize::from(is_before), count + 1)
            })
    }

    /// Returns the selected connection, which is the last one if the selected place lies behind it.
    fn selected_connection(&self, session: &Session) -> Option<Connection> {
        let (row, count) = self.connection_row(session);
        self.connections(session)
            .nth(row.min(count.checked_sub(1)?))
    }

    /// Selects another connection. A removed one then leaves the list.
    pub(super) fn turn_connection_row(&mut self, detents: i8, session: &Session) {
        let (row, count) = self.connection_row(session);
        let Some(last) = count.checked_sub(1) else {
            return;
        };
        let row = row.min(last).saturating_add_signed(detents.into());
        let connection = self.connections(session).nth(row.min(last));
        if let Some(connection) = connection {
            let removed = (connection.amount == Amount::ZERO).then_some(connection.destination);
            self.modulation.connection = SelectedConnection {
                index: connection.index,
                removed,
            };
        }
    }

    /// Changes the amount of the selected connection. An amount of 0 removes it.
    pub(super) fn turn_connection(&mut self, detents: i8, session: &mut Session) {
        let Some(Connection {
            index, destination, ..
        }) = self.selected_connection(session)
        else {
            return;
        };
        self.modulation.connection = SelectedConnection {
            index,
            removed: Some(destination),
        };
        let slot = self.modulator();
        let result = session.turn_assignment(self.track, slot, (destination, Some(index)), detents);
        self.note_limit(result);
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

    /// Selects the modulator or the connection that an undo has changed, if a screen of modulators
    /// shows it.
    pub(super) fn show_changed_modulator(&mut self, part: Part, session: &Session) {
        match (part, self.screen) {
            (Part::Item(slot, _), Screen::Modulators | Screen::Modulator) => {
                self.modulation.slot = slot;
            }
            (Part::Assignment(index), Screen::Connections) => {
                let assignments = session.modulation().track(self.track).assignments();
                if let Some(assignment) = assignments.get(usize::from(index)).copied().flatten() {
                    self.modulation.slot = assignment.slot();
                }
                self.modulation.connection = SelectedConnection {
                    index,
                    removed: None,
                };
            }
            _ => {}
        }
    }
}

/// Returns a value of the channel of each track.
fn channels(row: MixerRow) -> [Option<(TrackIndex, Destination)>; 4] {
    let mut tracks = TrackIndex::all();
    [(); 4].map(|()| Some((tracks.next()?, Destination::of_channel(row))))
}
