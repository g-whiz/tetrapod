//! The screens of the modulators, what the knobs do while LFO is held, and the macros of an armed
//! track.

use vave_engine::{SAMPLER_LEVEL, SHOWN_PARAMETERS};
use vave_mod::{Amount, MacroIndex, ModulatorKind, Place, SlotIndex, Source};
use vave_seq::{HistoryError, TRACKS, TrackIndex};

use super::{Interface, MACRO_MILLIS, Screen, moved};
use crate::{
    HitIndex, Knob, MixerRow, Session, Time, TrackKind,
    control::Light,
    live::{Want, Wanted},
    modulators::{
        self, Connection, Destination, Field, Fields, Part, SelectedConnection, Setting,
        is_movable, sources,
    },
    pages::{DRAWN_ON_CARDS, Picture},
};

/// The selected modulator or other source, and what its page shows.
#[derive(Clone, Copy, Debug)]
pub(super) struct ModulationView {
    slot: SlotIndex,
    /// The macro or the value of a note that is selected in place of the modulator.
    other: Option<Source>,
    page: u8,
    step: u8,
    connection: SelectedConnection,
    /// Whether LFO is held and a knob has turned since.
    is_assigning: bool,
    /// Whether the track had no free connection for the last turn.
    is_refused: bool,
    turned_macro: Option<TurnedMacro>,
    macro_changes: [u32; 2],
    macro_draws: u32,
}

/// A macro that a knob has turned a moment ago.
#[derive(Clone, Copy, Debug)]
struct TurnedMacro {
    track: TrackIndex,
    number: MacroIndex,
    since: Time,
}

impl ModulationView {
    pub(super) fn new() -> Self {
        Self {
            slot: Self::slot(0),
            other: None,
            page: 0,
            step: 0,
            connection: SelectedConnection::default(),
            is_assigning: false,
            is_refused: false,
            turned_macro: None,
            macro_changes: [0; 2],
            macro_draws: 0,
        }
    }

    fn select(&mut self, source: Source) {
        if let Source::Slot(slot) = source {
            if slot != self.slot {
                self.page = 0;
            }
            self.slot = slot;
            self.other = None;
        } else {
            self.other = Some(source);
        }
    }

    #[expect(clippy::expect_used, reason = "the number is limited")]
    fn slot(number: u8) -> SlotIndex {
        SlotIndex::new(number).expect("a track has the modulator")
    }

    pub(super) fn look_from_start(&mut self) {
        *self = Self::new();
    }

    pub(super) const fn forget_refusal(&mut self) {
        self.is_refused = false;
    }

    pub(super) const fn end_assignment(&mut self) {
        self.is_assigning = false;
    }
}

impl Interface {
    /// Returns the selected modulator.
    pub(crate) const fn modulator(&self) -> SlotIndex {
        self.modulation.slot
    }

    /// Returns what the knobs assign, which is the selected modulator or something else.
    pub(crate) fn source(&self) -> Source {
        self.modulation
            .other
            .unwrap_or(Source::Slot(self.modulator()))
    }

    /// Returns whether the selected source can move something on a track.
    pub(crate) fn can_assign(&self, track: TrackIndex) -> bool {
        sources(Session::kind(track)).any(|source| source == self.source())
    }

    /// Returns whether a source uses up the connections that the last turn asked for.
    pub(crate) fn is_full(&self, session: &Session, source: Source) -> bool {
        self.modulation.is_refused && session.modulation().track(self.track).count(source) > 0
    }

    /// Returns whether the track had no free connection for the last turn.
    pub(crate) const fn has_no_free_connection(&self) -> bool {
        self.modulation.is_refused
    }

    /// Keeps whether a turn of an assignment was refused, and the error that it gave.
    fn note_assignment(&mut self, result: Result<bool, HistoryError>) {
        self.modulation.is_refused = result == Ok(true);
        self.note(result.map(drop));
    }

    /// Returns the selected step of the steps modulator.
    pub(crate) const fn modulator_step(&self) -> u8 {
        self.modulation.step
    }

    /// Returns whether the screen shows what the selected source moves, in place of the
    /// values themselves.
    pub(crate) fn is_assigning(&self) -> bool {
        self.modulation.is_assigning && self.shows_parameters()
    }

    /// Returns whether the knobs assign on this screen while LFO is held.
    pub(super) fn shows_parameters(&self) -> bool {
        !self.shows_chops()
            && matches!(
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
    /// track. A modulator can be assigned to each of them that it can move. The macros of an armed
    /// track are none of them, because nothing moves a macro.
    pub(crate) fn destinations(&self, session: &Session) -> [Option<(TrackIndex, Destination)>; 4] {
        let of_track = |destination| (self.track, destination);
        match self.screen {
            Screen::Overview if self.armed.is_some() => [None; 4],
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
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Steps
            | Screen::Note
            | Screen::Chop
            | Screen::Engines
            | Screen::Modulators
            | Screen::Modulator
            | Screen::Connections
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => [None; 4],
        }
    }

    /// Asks for the values that the present screen draws and that a modulator moves.
    ///
    /// It is a function of its own, because its caller runs from RAM, and this part is rare.
    #[inline(never)]
    pub(super) fn want_values(&self, session: &mut Session) {
        let wanted = self.wanted_values(session);
        session.want_values(&wanted);
        session.spectrum.tap(self.tapped_slot(session));
    }

    /// Returns the values that the present screen draws and that a modulator moves. Those
    /// of the knobs come first, because the list of the engine can be too short for all.
    fn wanted_values(&self, session: &Session) -> Wanted {
        let mut wanted: Wanted = [[None; SHOWN_PARAMETERS]; TRACKS];
        let mut want = |track: TrackIndex, destination: Destination| {
            let modulators = session.modulation().track(track);
            let of_track = wanted.get_mut(usize::from(track.number()));
            let (Some(of_track), Some(curve), Some(_)) = (
                of_track,
                session.reported_curve(track, destination),
                modulators.reach(destination),
            ) else {
                return;
            };
            let value = Some(Want {
                destination,
                curve,
                is_drawn: self.draws(session, destination),
            });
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
        for track in TrackIndex::all() {
            for (_, assignment) in session.modulation().track(track).on(place) {
                let (place, number) = assignment.target();
                let destination = Destination { place, number };
                if shows_channels || track == self.track && self.draws(session, destination) {
                    want(track, destination);
                }
            }
        }
        wanted
    }

    /// Returns whether the picture of the present screen changes with a value of the selected
    /// track.
    fn draws(&self, session: &Session, Destination { place, number }: Destination) -> bool {
        if place != Place::Instrument {
            let kind = self.effect(session).kind();
            return self.screen != Screen::Insert
                || kind.is_some_and(|kind| kind.drawn().contains(&number));
        }
        if self.screen != Screen::Sound {
            return DRAWN_ON_CARDS.contains(&number);
        }
        let page = usize::from(self.sound_page(session));
        match self.sound_pages(session).get(page).map(|page| page.picture) {
            Some(Picture::Synthesizer(picture)) => picture.drawn().contains(&number),
            Some(Picture::Hit(picture)) => {
                HitIndex::of_value(number).is_some_and(|(hit, number)| {
                    let kind = session.sounds().kit().kind(hit);
                    hit == self.hit() && picture.drawn(kind).contains(&number)
                })
            }
            Some(Picture::Chop) => number == SAMPLER_LEVEL,
            None => false,
        }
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
            Light::solid_if(number <= settings.choice(Setting::Length))
        }
    }

    pub(super) const fn select_modulator_step(&mut self, number: u8) {
        self.modulation.step = number;
    }

    /// Does what a knob does while LFO is held. A knob of another track also selects that track,
    /// whose modulator the screen then shows, unless the selected source cannot move its value.
    pub(super) fn turn_with_lfo(&mut self, knob: Knob, detents: i8, session: &mut Session) {
        if !self.shows_parameters() {
            return;
        }
        let number = match knob {
            Knob::Algorithm => {
                self.modulation.is_assigning = true;
                return self.turn_source(detents);
            }
            Knob::One => 0,
            Knob::Two => 1,
            Knob::Three => 2,
            Knob::Four => 3,
            Knob::Select | Knob::Presets => return,
        };
        let destinations = self.destinations(session);
        let Some((track, destination)) = destinations.get(number).copied().flatten() else {
            return;
        };
        let parameter = session.parameter(track, destination);
        let is_movable = parameter.is_some_and(|(descriptor, _)| is_movable(&descriptor));
        if !is_movable || !self.can_assign(track) {
            return;
        }
        self.modulation.is_assigning = true;
        self.track = track;
        let result = session.turn_assignment(track, self.source(), (destination, None), detents);
        self.note_assignment(result);
    }

    /// Selects another source to assign, of those that the track has.
    fn turn_source(&mut self, detents: i8) {
        let mut sources = sources(Session::kind(self.track));
        let count = sources.clone().count();
        let place = sources.clone().position(|source| source == self.source());
        let place = u8::try_from(place.unwrap_or(count)).unwrap_or(u8::MAX);
        if let Some(source) = sources.nth(moved(place, detents, count).into()) {
            self.modulation.select(source);
        }
    }

    /// Selects another modulator.
    pub(super) fn turn_modulator(&mut self, detents: i8) {
        let slot = moved(self.modulation.slot.number(), detents, vave_mod::SLOTS);
        let slot = ModulationView::slot(slot);
        self.modulation.select(Source::Slot(slot));
    }

    /// Opens the four modulators, or the list of what the selected source moves if it is another
    /// one that the track has.
    pub(super) fn open_modulators(&mut self, session: &mut Session) {
        if self.modulation.other.is_some() && self.can_assign(self.track) {
            self.open_connections(session);
        } else {
            self.modulation.other = None;
            self.show(Screen::Modulators, session);
        }
    }

    /// Selects the modulator that the screens show, and returns the screen above the list of
    /// connections.
    pub(super) const fn leave_connections(&mut self) -> Screen {
        if self.modulation.other.take().is_some() {
            Screen::Modulators
        } else {
            Screen::Modulator
        }
    }

    /// Turns a macro of the armed track.
    pub(super) fn turn_macro(
        &mut self,
        track: TrackIndex,
        number: u8,
        detents: i8,
        session: &mut Session,
        now: Time,
    ) {
        let Ok(number) = MacroIndex::new(number) else {
            return;
        };
        let old = session.changes();
        let result = session.turn_macro(track, number, detents);
        if result == Ok(false) {
            return;
        }
        self.note(result.map(drop));
        let [events, changes] = &mut self.modulation.macro_changes;
        *events = events.wrapping_add(1);
        *changes = changes.wrapping_add(session.changes().wrapping_sub(old));
        self.modulation.macro_draws = self.modulation.macro_draws.wrapping_add(1);
        self.modulation.turned_macro = Some(TurnedMacro {
            track,
            number,
            since: now,
        });
    }

    /// Forgets the last turn of a macro after a second.
    pub(super) fn forget_turned_macro(&mut self, now: Time) {
        let is_over = |turned: &mut TurnedMacro| now.millis_since(turned.since) >= MACRO_MILLIS;
        if self.modulation.turned_macro.take_if(is_over).is_some() {
            self.modulation.macro_draws = self.modulation.macro_draws.wrapping_add(1);
        }
    }

    /// Returns the numbers of events and of changes of the session that changed only the macros on
    /// the overview.
    pub(super) const fn macro_changes(&self) -> [u32; 2] {
        self.modulation.macro_changes
    }

    /// Returns a number that changes with each change of only the macros on the overview.
    pub(crate) const fn macro_draws(&self) -> u32 {
        self.modulation.macro_draws
    }

    /// Returns the macro of the armed track that a knob has turned a moment ago.
    pub(crate) fn turned_macro(&self) -> Option<MacroIndex> {
        let turned = self.modulation.turned_macro?;
        (self.played_track() == Some(turned.track)).then_some(turned.number)
    }

    pub(super) fn turn_modulator_kind(&mut self, detents: i8, session: &mut Session) {
        let place = moved(
            self.modulator_kind(session) as u8,
            detents,
            ModulatorKind::ALL.len(),
        );
        let Some(kind) = ModulatorKind::ALL.get(usize::from(place)) else {
            return;
        };
        let result = session.set_modulator_kind(self.track, self.modulator(), *kind);
        self.modulation.page = 0;
        self.note(result);
    }

    /// Opens the pages of the selected modulator.
    pub(super) fn open_modulator(&mut self, session: &mut Session) {
        self.modulation.page = 0;
        self.show(Screen::Modulator, session);
    }

    /// Opens the list of what the selected source moves.
    pub(super) fn open_connections(&mut self, session: &mut Session) {
        self.modulation.connection = SelectedConnection::default();
        self.show(Screen::Connections, session);
    }

    /// Returns the connections of the selected source in the order of their list.
    pub(crate) fn connections(&self, session: &Session) -> impl Iterator<Item = Connection> {
        let modulators = session.modulation().track(self.track);
        modulators.connections(self.source(), self.modulation.connection)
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
        let source = self.source();
        let target = (destination, Some(index));
        let result = session.turn_assignment(self.track, source, target, detents);
        self.note_assignment(result);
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
            Some(Field::Setting(setting)) => session.turn_modulator(track, slot, setting, detents),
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
                    self.modulation.select(assignment.source());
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

#[cfg(test)]
mod tests {
    extern crate alloc;
    extern crate std;

    use alloc::{
        boxed::Box,
        collections::{BTreeMap, BTreeSet},
        format,
        string::String,
        vec,
        vec::Vec,
    };
    use std::collections::HashSet;

    use vave_engine::SAMPLER_LEVEL;
    use vave_mod::{Norm, Place};

    use crate::{
        Button, Control, Event, Interface, Key, Knob, Picture, Screen, Session, Time, TrackKind,
        fill_with_demo,
        modulators::{Destination, is_movable},
        pages,
        sound::place,
    };

    /// The bytes of the rows above the values, and those of the whole display.
    const PANEL: usize = 142 * 240 * 2;
    const DISPLAY: usize = 240 * 240 * 2;

    struct Device {
        interface: Interface,
        session: Box<Session>,
        picture: Box<Picture>,
        display: Vec<u8>,
    }

    impl Device {
        fn new(events: &[Event]) -> Self {
            let mut session = Box::new(Session::new());
            fill_with_demo(&mut session).unwrap();
            let mut device = Self {
                interface: Interface::new(),
                session,
                picture: Box::new(Picture::new()),
                display: vec![0; DISPLAY],
            };
            for event in events {
                device.handle(*event);
            }
            device
        }

        fn handle(&mut self, event: Event) {
            let now = Time::from_millis(0);
            self.interface.handle(event, &mut self.session, now);
        }

        fn tap(&mut self, button: Button) {
            for event in tapped(button) {
                self.handle(event);
            }
        }

        /// Returns what the display shows of the picture. The cards of a synthesizer fill all of
        /// it.
        fn drawn(&mut self) -> Vec<u8> {
            let now = Time::from_millis(0);
            let mut is_complete = false;
            while !is_complete {
                is_complete = self.picture.draw_next(
                    self.interface.shown(&self.session, now),
                    |canvas| self.interface.draw(canvas, &self.session, now),
                    |region| {
                        let width = usize::from(region.width()) * 2;
                        let rows = (usize::from(region.y())..).zip(region.bytes().chunks(width));
                        for (row, bytes) in rows {
                            let start = (row * 240 + usize::from(region.x())) * 2;
                            self.display[start..start + width].copy_from_slice(bytes);
                        }
                    },
                );
            }
            let is_whole = self.interface.screen() == Screen::Track;
            self.display[..if is_whole { DISPLAY } else { PANEL }].to_vec()
        }

        fn turn(&mut self, Destination { place, number }: Destination, detents: i8) {
            let track = self.interface.track();
            match place {
                Place::Insert(slot) => {
                    let effect = self.session.effects().slot(track, slot);
                    let place = effect.stored(number).to_f32() + f32::from(detents) / 128.0;
                    let effect = effect.with(number, crate::sound::norm(place));
                    self.session.set_effect(track, slot, effect).unwrap();
                }
                _ => self.session.turn_sound(track, number, detents).unwrap(),
            }
        }
    }

    fn tapped(button: Button) -> [Event; 2] {
        let control = Control::Button(button);
        [Event::Press(control), Event::Release(control)]
    }

    /// Returns each page with moving values, with its name. The pages of similar hits have the same
    /// name.
    fn pages() -> Vec<(String, Device)> {
        let mut pages = Vec::new();
        let on_track = |track: i8, taps: &[Button]| {
            let mut events = vec![Event::Turn(Knob::Select, track)];
            events.extend(taps.iter().flat_map(|button| tapped(*button)));
            Device::new(&events)
        };
        for page in 0..=pages::SYNTHESIZER.len() {
            let mut device = on_track(2, &[Button::Edit]);
            if page > 0 {
                device.tap(Button::Edit);
            }
            for _ in 1..page {
                device.tap(Button::OctaveUp);
            }
            for (number, detents) in [(14, 1), (21, 3)] {
                device.turn(Destination::of_instrument(number), detents);
            }
            pages.push((format!("synthesizer, page {page}"), device));
        }
        let mut entries = HashSet::new();
        for hit in 0..8 {
            for engine in 0..4 {
                for page in 0..4 {
                    let mut device = on_track(0, &[Button::Edit]);
                    let key = Control::Key(Key::white(hit).unwrap());
                    device.handle(Event::Press(key));
                    device.handle(Event::Release(key));
                    device.handle(Event::Turn(Knob::Algorithm, -9));
                    device.handle(Event::Turn(Knob::Algorithm, engine));
                    device.tap(Button::Edit);
                    for _ in 0..page {
                        device.tap(Button::OctaveUp);
                    }
                    let page = device.interface.sound_page(&device.session);
                    let kit = device.session.sounds().kit();
                    let (hit, kind) = (device.interface.hit(), kit.kind(device.interface.hit()));
                    if entries.insert((kit.stored(place(hit, 0)), page)) {
                        pages.push((format!("{kind:?}, page {page}"), device));
                    }
                }
            }
        }
        for kind in 1..=6 {
            let mut device = on_track(2, &[Button::Fx]);
            device.handle(Event::Turn(Knob::Algorithm, kind));
            device.tap(Button::Edit);
            let place = Place::Insert(device.interface.slot());
            let turns: &[(u8, i8)] = match kind {
                3 => &[(2, 30), (4, 30), (7, 30), (10, 30)],
                4 => &[(1, -64)],
                _ => &[],
            };
            for (number, detents) in turns {
                let number = *number;
                device.turn(Destination { place, number }, *detents);
            }
            pages.push((format!("effect {kind}"), device));
        }
        pages
    }

    #[test]
    fn a_picture_changes_with_just_the_values_that_its_page_names() {
        let mut found: BTreeMap<_, [BTreeSet<_>; 2]> = BTreeMap::new();
        for (name, mut device) in pages() {
            let track = device.interface.track();
            let of_kit = Session::kind(track) == TrackKind::Drums;
            let place = if device.interface.screen() == Screen::Insert {
                Place::Insert(device.interface.slot())
            } else {
                Place::Instrument
            };
            let first = if of_kit {
                device.interface.hit().number() * 16
            } else {
                0
            };
            let numbers = (0..24).filter(|number| !of_kit || *number < 16);
            let values = numbers.map(|number| Destination {
                place,
                number: first + number,
            });
            let values: Vec<_> = values
                .filter(|value| {
                    let parameter = device.session.parameter(track, *value);
                    parameter.is_some_and(|(parameter, _)| is_movable(&parameter))
                })
                .collect();
            for value in &values {
                let parameter = device.session.parameter(track, *value).unwrap();
                if parameter.1 < Norm::saturating(4_000) {
                    device.turn(*value, 25);
                }
            }
            let [drawn, named] = found.entry(name.clone()).or_default();
            for value in values {
                let before = device.drawn();
                let (_, old) = device.session.parameter(track, value).unwrap();
                let detents = if old > Norm::HALF { -20 } else { 20 };
                device.turn(value, detents);
                let is_named = device.interface.draws(&device.session, value);
                if device.drawn() != before {
                    assert!(is_named, "{name}: {}", value.number);
                    drawn.insert(value.number - first);
                }
                if is_named {
                    named.insert(value.number - first);
                }
                device.turn(value, -detents);
            }
        }
        for (name, [drawn, named]) in found {
            assert_eq!(drawn, named, "{name}");
        }
    }

    #[test]
    fn the_picture_of_a_chop_changes_with_the_level_only() {
        let mut device = Device::new(&[Event::Turn(Knob::Select, 1)]);
        device.tap(Button::Edit);
        device.tap(Button::OctaveUp);
        assert_eq!(device.interface.screen(), Screen::Sound);
        for number in 0..8 {
            let value = Destination::of_instrument(number);
            let draws = device.interface.draws(&device.session, value);
            assert_eq!(draws, number == SAMPLER_LEVEL, "{number}");
        }
    }
}
