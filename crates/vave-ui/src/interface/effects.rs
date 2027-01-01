//! What the controls do on the screens of the insert effects and of the sends.

use vave_mod::{INSERTS, InsertIndex, Norm};
use vave_seq::{HistoryError, TrackIndex};

use super::{Interface, OctaveMove, moved};
use crate::{
    Effect, EffectKind, Effects, Screen, Session, Time,
    effects::{ON, SEND_PAGES, distortion},
    pages::Knobs,
    sound,
    spectrum::Pace,
};

/// What the screens of the effects show.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct View {
    slot: u8,
    /// The page of the insert effect. One with fewer pages shows its last one instead.
    page: u8,
    send_page: u8,
    /// The band of an equalizer whose knob has turned last on the open page.
    band: Option<u8>,
    /// The last turn of a knob.
    turned: Option<Time>,
    /// The numbers of events and of changes of the session that changed only the values of an
    /// equalizer on its open page.
    equalizer_changes: [u32; 2],
}

/// How long the spectrum stands still after the last turn of a knob, and how long the engine copies
/// no sound for it. The copy lasts 46 ms, so it is whole again before the spectrum moves.
const TURN_MILLIS: u32 = 150;
const NO_COPY_MILLIS: u32 = 80;

impl View {
    pub(super) const fn note_turn(&mut self, now: Time) {
        self.turned = Some(now);
    }

    /// Returns what the spectrum does at a time, and forgets the last turn once it is over.
    pub(super) fn pace(&mut self, now: Time) -> Pace {
        let since = self.turned.map(|turned| now.millis_since(turned));
        match since {
            Some(..NO_COPY_MILLIS) => Pace::Rests,
            Some(..TURN_MILLIS) => Pace::Waits,
            _ => {
                self.turned = None;
                Pace::Moves
            }
        }
    }
}

impl Interface {
    /// Returns the selected slot.
    #[expect(
        clippy::expect_used,
        reason = "the selection stays below the number of slots"
    )]
    pub(crate) fn slot(&self) -> InsertIndex {
        InsertIndex::new(self.effects.slot).expect("a track has the slot")
    }

    /// Returns the effect in the selected slot of the selected track.
    pub(crate) fn effect(&self, session: &Session) -> Effect {
        session.effects().slot(self.track, self.slot())
    }

    /// Returns the pages of the screen of an insert effect or of the sends, and the number of
    /// the one in view.
    pub(crate) fn effect_pages(&self, session: &Session) -> (&'static [Knobs], u8) {
        let (pages, page) = if self.screen == Screen::Sends {
            (&SEND_PAGES[..], self.effects.send_page)
        } else {
            let kind = self.effect(session).kind();
            (kind.map_or(&[][..], EffectKind::pages), self.effects.page)
        };
        let last = u8::try_from(pages.len().saturating_sub(1)).unwrap_or(page);
        (pages, page.min(last))
    }

    /// Returns the numbers of the values that knobs 1 to 4 change on the page in view.
    pub(crate) fn effect_knobs(&self, session: &Session) -> Knobs {
        let (pages, page) = self.effect_pages(session);
        pages.get(usize::from(page)).copied().unwrap_or_default()
    }

    /// Returns the screen that FX opens, or `None` where it does nothing.
    pub(super) const fn effects_target(&self) -> Option<Screen> {
        match self.screen {
            Screen::Mixer => Some(Screen::Sends),
            Screen::Overview | Screen::Track | Screen::Steps | Screen::Chop | Screen::Sound => {
                Some(Screen::Inserts)
            }
            Screen::Effects
            | Screen::FirstFree
            | Screen::SecondFree
            | Screen::ThirdFree
            | Screen::Note
            | Screen::Engines
            | Screen::Modulators
            | Screen::Modulator
            | Screen::Connections
            | Screen::Inserts
            | Screen::Insert
            | Screen::Sends
            | Screen::Projects
            | Screen::ProjectActions
            | Screen::DeleteQuestion
            | Screen::SaveQuestion
            | Screen::Settings
            | Screen::Recording => None,
        }
    }

    pub(super) fn select_slot(&mut self, detents: i8) {
        self.effects.slot = moved(self.effects.slot, detents, INSERTS);
    }

    pub(super) fn open_effect(&mut self, session: &mut Session) {
        self.effects.page = 0;
        self.effects.band = None;
        self.show(Screen::Insert, session);
    }

    /// Returns the number of the band of an equalizer whose knob has turned last, from 0 to 3,
    /// since its page is open.
    pub(crate) const fn turned_band(&self) -> Option<u8> {
        self.effects.band
    }

    /// Returns the slot behind which the screen shows the spectrum of the sound, if it does.
    pub(crate) fn tapped_slot(&self, session: &Session) -> Option<(TrackIndex, InsertIndex)> {
        let is_shown = self.screen == Screen::Insert
            && !self.is_assigning()
            && self.effect(session).kind() == Some(EffectKind::Eq);
        is_shown.then(|| (self.track, self.slot()))
    }

    pub(super) fn turn_effect_page(&self, direction: i8, session: &Session) -> Option<OctaveMove> {
        let (pages, page) = self.effect_pages(session);
        let page = page.checked_add_signed(direction)?;
        (usize::from(page) < pages.len()).then_some(OctaveMove::EffectPage(page))
    }

    pub(super) fn show_effect_page(&mut self, page: u8) {
        if self.screen == Screen::Sends {
            self.effects.send_page = page;
        } else {
            self.effects.page = page;
        }
    }

    /// Puts another kind of effect into the selected slot. Only the chain can empty a slot,
    /// because the page of an empty one would have nothing to show.
    pub(super) fn change_effect(&mut self, detents: i8, session: &mut Session) {
        let old = self.effect(session).kind();
        let present = old.map_or(0, |kind| kind as u8 + 1);
        let first = u8::from(self.screen == Screen::Insert);
        let number = moved(present, detents, EffectKind::ALL.len() + 1).max(first);
        let kind = usize::from(number).checked_sub(1);
        let kind = kind.and_then(|kind| EffectKind::ALL.get(kind)).copied();
        if kind != old {
            self.effects.page = 0;
            self.effects.band = None;
            let result = session.set_effect(self.track, self.slot(), Effect::new(kind));
            self.note(result);
        }
    }

    /// Chooses the type of a distortion on its page.
    pub(super) fn turn_effect_type(&mut self, detents: i8, session: &mut Session) {
        if self.effect(session).kind() == Some(EffectKind::Distortion) {
            let result = self.turn_insert((self.slot(), distortion::TYPE), detents, session);
            self.note(result);
        }
    }

    /// Returns the numbers of events and of changes of the session that changed only the values of
    /// an equalizer on its open page.
    pub(crate) const fn equalizer_changes(&self) -> [u32; 2] {
        self.effects.equalizer_changes
    }

    /// Does what a knob from 0 to 3 does on a screen of the effects.
    pub(super) fn turn_effect(&mut self, knob: u8, detents: i8, session: &mut Session) {
        let old = session.changes();
        let result = if self.screen == Screen::Inserts {
            match InsertIndex::new(knob) {
                Ok(slot) => self.turn_mix(slot, detents, session),
                Err(_) => self.switch_effect(detents, session),
            }
        } else {
            let knobs = self.effect_knobs(session);
            match knobs.get(usize::from(knob)).copied().flatten() {
                None => Ok(()),
                Some(number) if self.screen == Screen::Sends => session.turn_send(number, detents),
                Some(number) => {
                    self.effects.band = Some(knob);
                    self.turn_insert((self.slot(), number), detents, session)
                }
            }
        };
        if self.tapped_slot(session).is_some() {
            let [events, changes] = &mut self.effects.equalizer_changes;
            *events = events.wrapping_add(1);
            *changes = changes.wrapping_add(session.changes().wrapping_sub(old));
        }
        self.note(result);
    }

    /// Turns the mix of the effect in a slot, if it is on.
    fn turn_mix(
        &self,
        slot: InsertIndex,
        detents: i8,
        session: &mut Session,
    ) -> Result<(), HistoryError> {
        match session.effects().slot(self.track, slot).mix() {
            Some(number) => self.turn_insert((slot, number), detents, session),
            None => Ok(()),
        }
    }

    /// Switches the effect in the selected slot on with a turn to the right, and off with one to
    /// the left.
    fn switch_effect(&self, detents: i8, session: &mut Session) -> Result<(), HistoryError> {
        let slot = self.slot();
        let effect = session.effects().slot(self.track, slot);
        if effect.kind().is_none() || detents == 0 {
            return Ok(());
        }
        let value = Norm::for_choice(u8::from(detents < 0), 2);
        session.set_effect(self.track, slot, effect.with(ON, value))
    }

    fn turn_insert(
        &self,
        (slot, number): (InsertIndex, u8),
        detents: i8,
        session: &mut Session,
    ) -> Result<(), HistoryError> {
        let effect = session.effects().slot(self.track, slot);
        let Some((parameter, old)) = effect.get(number) else {
            return Ok(());
        };
        let effect = effect.with(number, sound::turned(parameter, old, detents));
        session.set_effect(self.track, slot, effect)
    }

    /// Shows what an undo or a redo has changed since `before`, if this screen can.
    pub(super) fn show_changed_effects(&mut self, before: &Effects, session: &Session) {
        let page_of = |pages: &[Knobs], differs: &dyn Fn(u8) -> bool| {
            let mut pages = (0..).zip(pages);
            let page =
                pages.find(|(_, knobs)| knobs.iter().flatten().any(|number| differs(*number)));
            page.map(|(page, _)| page)
        };
        let after = session.effects();
        if self.screen == Screen::Sends {
            let differs = |number| before.send(number) != after.send(number);
            self.effects.send_page =
                page_of(&SEND_PAGES, &differs).unwrap_or(self.effects.send_page);
            return;
        }
        if !matches!(self.screen, Screen::Inserts | Screen::Insert) {
            return;
        }
        let mut slots = before.slots(self.track).zip(after.slots(self.track));
        let Some(((slot, old), (_, new))) = slots.find(|((_, old), (_, new))| old != new) else {
            return;
        };
        self.effects.slot = slot.number();
        let Some(kind) = new.kind() else {
            self.screen = Screen::Inserts;
            return;
        };
        self.effects.page = if old.kind() == new.kind() {
            let differs = |number| old.stored(number) != new.stored(number);
            page_of(kind.pages(), &differs).unwrap_or(self.effects.page)
        } else {
            0
        };
    }
}
