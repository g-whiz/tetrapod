//! What the controls do before a scene plays, as fast as the image takes it.

use fm1_soc::periph::Action;

use crate::prototype::{
    ALGORITHM, EDIT, FIRST_KEY, FX, HOME, LFO, OCTAVE_UP, PIXELS, PrototypeError, SELECT, Script,
};

/// The scanner reads all columns in 2.2 ms. A press counts after two of these sweeps and a release
/// after eight, and the first one can begin right before the change.
const PRESS_MILLIS: u64 = 7;
const RELEASE_MILLIS: u64 = 20;
/// The time in which the emulator turns a knob by one detent, and the time for a sweep after the
/// last one.
const DETENT_MILLIS: u64 = 8;
const SWEEP_MILLIS: u64 = 3;
/// The time in which something has to change on the display, and the time after the first change in
/// which the rest of the picture follows.
const LONGEST_CHANGE_MILLIS: u64 = 200;
const VALUE_MILLIS: u64 = 10;
const SCREEN_MILLIS: u64 = 30;

/// The turns of ALGORITHM from an empty slot that lead to a filter, a distortion, and an
/// equalizer. These are the most expensive kinds, and each one goes into a slot of its own.
const EFFECTS: [i32; 3] = [1, 2, 3];
/// The slot that then holds the equalizer.
pub(crate) const EQUALIZER_SLOT: usize = 2;
/// The turns of SELECT from the first slot to the last one. The screen opens with the slot that
/// was selected last.
pub(crate) const LAST_SLOT: i32 = 2;
const LAST_MODULATOR: i32 = 3;
/// The turns of ALGORITHM from the first modulator to the first macro.
const FIRST_MACRO: i32 = 4;
/// The turns of SELECT from the first track to the synthesizer whose macro turns.
pub(crate) const MACRO_TRACK: i32 = 2;
/// The turns from a filter with 12 dB per octave to one with 24 dB.
const STEEP: i32 = 1;
/// The turns of SELECT from the first type of a distortion to the sine fold, which needs the most
/// cycles.
const SINE_FOLD: i32 = 4;
/// The page of an equalizer with the frequencies of its bands, and the one with their types.
const FREQUENCY_PAGE: usize = 1;
const TYPE_PAGE: usize = 3;
/// The knob of a bell of an equalizer, and its turns to 12 dB per octave. No equalizer sounds with
/// more than one steep band.
const STEEP_PEAK: (u8, i32) = (VALUE_KNOBS[1], 1);
/// The turns from a whole mix to one of a half, which needs the unchanged signal too.
const HALF_MIX: i32 = -25;
/// The page of a synthesizer with its filter, and the turns of its first knob that lead to the
/// first of its types and from there to the low-pass with 24 dB per octave.
const FILTER_PAGE: usize = 3;
const FIRST_TYPE: i32 = -6;
const LOW_24: i32 = 2;
/// The knobs that change a value on the overview and on the page of a sound.
pub(crate) const VALUE_KNOBS: [u8; 4] = [2, 3, 4, 5];
const TRACKS: i32 = 4;
/// The white keys that select the 16 chops, in semitones from the first one.
const CHOP_KEYS: [u8; 16] = [0, 2, 4, 6, 7, 9, 11, 12, 14, 16, 18, 19, 21, 23, 24, 26];
/// The turns from any speed of a chop to the first one, and from there to a stretch with a
/// length of its own.
const FIRST_SPEED: i32 = -3;
const STRETCHED: i32 = 3;
/// The turns to the highest pitch. A stretched chop reads at most 2 samples for each frame, which
/// a break at 22 kHz reaches 2 octaves up.
const HIGHEST_PITCH: i32 = 32;
/// The turns to the shortest cycle, with which a crossfade starts in every block. About 44 lead
/// there from the cycle of a new chop.
const SHORTEST_CYCLE: i32 = -48;
/// The turns to three times the length, in semitones, and from the first choke group to none.
const TRIPLE_LENGTH: i32 = 19;
const NO_CHOKE: i32 = -1;
/// The turns that let a modulator move the cycle over a quarter of the range of its parameter.
const HALF_CYCLES: i32 = 25;

/// What the controls of the front panel do before a scene plays.
#[expect(clippy::exhaustive_enums, reason = "a check measures only these cases")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneSetup {
    /// Nothing, so the scene plays as it starts.
    Plain,
    /// They put three effects on each track.
    Effects,
    /// They assign one modulator of each kind on every track.
    Modulators,
    /// They do both, and let the modulators also move an equalizer on each track.
    Everything,
    /// They do both, stretch each chop, let two chops sound beside the tail of a third one, move
    /// the cycles, make each filter and a band of an equalizer steep, move the frequencies of
    /// all its bands, choose the distortion that needs the most time, with a bias and a tone, and
    /// mix each effect with the unchanged signal. A macro of a synthesizer moves 8 values.
    Costliest,
}

impl SceneSetup {
    pub(crate) const fn has_effects(self) -> bool {
        matches!(self, Self::Effects | Self::Everything | Self::Costliest)
    }
}

/// The controls of an image that plays nothing yet. After each use, it runs until it has taken the
/// input.
struct Controls<'a> {
    script: &'a mut Script,
    /// The display when something last had to change on it.
    screen: Vec<u16>,
}

impl Controls<'_> {
    fn apply(&mut self, action: &Action) {
        self.script.board.bus().soc.periph.apply(action);
    }

    /// Runs until the main loop of the image has gone round once and has therefore taken what the
    /// scanner had found. It answers a request in each round, before it takes the inputs, so the
    /// second answer tells that the inputs from before the first one are taken.
    fn settle(&mut self) -> Result<(), PrototypeError> {
        for _ in 0..2 {
            self.script.next_status()?;
        }
        Ok(())
    }

    fn key(&mut self, id: u8, down: bool) -> Result<(), PrototypeError> {
        self.apply(&Action::Key { id, down });
        let millis = if down { PRESS_MILLIS } else { RELEASE_MILLIS };
        self.script.wait(millis)?;
        self.settle()
    }

    fn tap(&mut self, id: u8) -> Result<(), PrototypeError> {
        self.key(id, true)?;
        self.key(id, false)
    }

    fn turn(&mut self, enc: u8, clicks: i32) -> Result<(), PrototypeError> {
        self.turn_together(&[(enc, clicks)])
    }

    /// Turns several knobs at the same time. Each one starts after the first detent of the one
    /// before, so that the image always meets them in this order.
    fn turn_together(&mut self, turns: &[(u8, i32)]) -> Result<(), PrototypeError> {
        const APART_MILLIS: u64 = DETENT_MILLIS + SWEEP_MILLIS;
        let mut left: u64 = 0;
        for (number, &(enc, clicks)) in turns.iter().enumerate() {
            if number > 0 {
                self.script.wait(APART_MILLIS)?;
                left = left.saturating_sub(APART_MILLIS);
            }
            self.apply(&Action::Enc { enc, clicks });
            left = left.max(u64::from(clicks.unsigned_abs()) * DETENT_MILLIS);
        }
        self.script.wait(left + SWEEP_MILLIS)?;
        self.settle()
    }

    /// Checks that `step` changes at least a tenth of the display.
    fn expect_new_screen(&mut self, step: &'static str) -> Result<(), PrototypeError> {
        self.expect_changed(PIXELS / 10, SCREEN_MILLIS, step)
    }

    /// Checks that `step` changes something on the display.
    fn expect_new_value(&mut self, step: &'static str) -> Result<(), PrototypeError> {
        self.expect_changed(0, VALUE_MILLIS, step)
    }

    fn expect_changed(
        &mut self,
        least: usize,
        rest: u64,
        step: &'static str,
    ) -> Result<(), PrototypeError> {
        const LOOK_MILLIS: u64 = 10;
        for _ in 0..LONGEST_CHANGE_MILLIS / LOOK_MILLIS {
            self.script.wait(LOOK_MILLIS)?;
            let shown = &self.script.board.soc().lcd.fb;
            let changed = shown
                .iter()
                .zip(&self.screen)
                .filter(|(new, old)| new != old);
            if self.screen.len() != shown.len() || changed.count() > least {
                self.script.wait(rest)?;
                self.screen.clone_from(&self.script.board.soc().lcd.fb);
                return Ok(());
            }
        }
        Err(PrototypeError::SameScreen(step))
    }
}

/// Does what `setup` says with the controls.
pub(crate) fn prepare(script: &mut Script, setup: SceneSetup) -> Result<(), PrototypeError> {
    let controls = &mut Controls {
        script,
        screen: Vec::new(),
    };
    match setup {
        SceneSetup::Plain => Ok(()),
        SceneSetup::Effects => add_effects(controls),
        SceneSetup::Modulators => assign_modulators(controls),
        SceneSetup::Everything => {
            add_effects(controls)?;
            assign_modulators(controls)?;
            move_effects(controls, 0)
        }
        SceneSetup::Costliest => {
            add_effects(controls)?;
            assign_modulators(controls)?;
            stretch_chops(controls)?;
            choose_costliest(controls)?;
            move_effects(controls, FREQUENCY_PAGE)?;
            assign_macro(controls)
        }
    }
}

/// Puts three effects on each track, with the controls that a user has, and selects the first
/// track again.
fn add_effects(controls: &mut Controls<'_>) -> Result<(), PrototypeError> {
    for track in 0..TRACKS {
        if track > 0 {
            controls.turn(SELECT, 1)?;
        }
        controls.tap(FX)?;
        controls.expect_new_screen("FX on a track")?;
        controls.turn(SELECT, -LAST_SLOT)?;
        for (slot, kind) in EFFECTS.into_iter().enumerate() {
            if slot > 0 {
                controls.turn(SELECT, 1)?;
            }
            controls.turn(ALGORITHM, kind)?;
        }
        controls.expect_new_screen("three effects")?;
        controls.tap(HOME)?;
        controls.tap(HOME)?;
        controls.expect_new_screen("HOME from the slots")?;
    }
    controls.turn(SELECT, 1 - TRACKS)
}

/// Holds LFO and lets each modulator of the track on the screen move the value of another knob. LFO
/// stays held.
fn assign_each_knob(controls: &mut Controls<'_>) -> Result<(), PrototypeError> {
    controls.key(LFO, true)?;
    controls.turn(ALGORITHM, -LAST_MODULATOR)?;
    for (number, knob) in VALUE_KNOBS.into_iter().enumerate() {
        if number > 0 {
            controls.turn(ALGORITHM, 1)?;
        }
        controls.turn(knob, 25)?;
    }
    Ok(())
}

/// Lets each modulator of every track move the value of another knob, chooses a kind for each,
/// and selects the first track again. The first knob of the sampler has no value that moves.
fn assign_modulators(controls: &mut Controls<'_>) -> Result<(), PrototypeError> {
    for (track, page) in (0..TRACKS).zip([Some(EDIT), Some(OCTAVE_UP), None, None]) {
        if track > 0 {
            controls.turn(SELECT, 1)?;
        }
        controls.tap(EDIT)?;
        if let Some(button) = page {
            controls.tap(button)?;
        }
        controls.expect_new_screen("EDIT on a track")?;
        assign_each_knob(controls)?;
        controls.expect_new_screen("LFO and the knobs")?;
        controls.tap(EDIT)?;
        controls.key(LFO, false)?;
        controls.expect_new_screen("LFO and EDIT")?;
        controls.turn(SELECT, -LAST_MODULATOR)?;
        for kind in 1..=LAST_MODULATOR {
            controls.turn(SELECT, 1)?;
            controls.turn(ALGORITHM, kind)?;
        }
        controls.tap(HOME)?;
        controls.tap(HOME)?;
        controls.expect_new_screen("HOME from the modulators")?;
    }
    controls.turn(SELECT, 1 - TRACKS)
}

/// Turns the pages of an effect up.
fn open_page(controls: &mut Controls<'_>, page: usize) -> Result<(), PrototypeError> {
    for _ in 0..page {
        controls.tap(OCTAVE_UP)?;
        controls.expect_new_value("a page of an effect")?;
    }
    Ok(())
}

/// Lets each modulator of every track move a value on this page of the equalizer in the last slot,
/// and selects the first track again.
fn move_effects(controls: &mut Controls<'_>, page: usize) -> Result<(), PrototypeError> {
    for track in 0..TRACKS {
        if track > 0 {
            controls.turn(SELECT, 1)?;
        }
        controls.tap(FX)?;
        controls.turn(SELECT, LAST_SLOT)?;
        controls.tap(EDIT)?;
        controls.expect_new_screen("EDIT on an effect")?;
        open_page(controls, page)?;
        assign_each_knob(controls)?;
        controls.expect_new_screen("LFO and the knobs on an effect")?;
        controls.key(LFO, false)?;
        for _ in 0..3 {
            controls.tap(HOME)?;
        }
        controls.expect_new_screen("HOME from an effect")?;
    }
    controls.turn(SELECT, 1 - TRACKS)
}

/// Lets the first macro of a synthesizer move four values of its sound and four of the equalizer in
/// the last slot, and selects the first track again.
fn assign_macro(controls: &mut Controls<'_>) -> Result<(), PrototypeError> {
    let assign = |controls: &mut Controls<'_>| {
        controls.turn_together(&VALUE_KNOBS.map(|knob| (knob, 25)))?;
        controls.expect_new_screen("LFO and the knobs for a macro")?;
        controls.key(LFO, false)
    };
    controls.turn(SELECT, MACRO_TRACK)?;
    controls.tap(EDIT)?;
    controls.expect_new_screen("EDIT on a synthesizer")?;
    controls.key(LFO, true)?;
    controls.turn(ALGORITHM, -LAST_MODULATOR)?;
    controls.turn(ALGORITHM, FIRST_MACRO)?;
    assign(controls)?;
    controls.tap(HOME)?;
    controls.tap(FX)?;
    controls.turn(SELECT, LAST_SLOT)?;
    controls.tap(EDIT)?;
    controls.expect_new_screen("EDIT on an equalizer")?;
    open_page(controls, FREQUENCY_PAGE)?;
    controls.key(LFO, true)?;
    assign(controls)?;
    for _ in 0..3 {
        controls.tap(HOME)?;
    }
    controls.expect_new_screen("HOME from an equalizer")?;
    controls.turn(SELECT, -MACRO_TRACK)
}

/// Stretches every chop of the sampler with the shortest cycle, at the pitch that needs the most
/// samples, lets the first modulator move their cycles, and selects the first track again. Each
/// chop lasts about three times as long as it is, and none ends another one, so each new one
/// replaces the older of two.
fn stretch_chops(controls: &mut Controls<'_>) -> Result<(), PrototypeError> {
    let [speed, pitch, cycle, length] = VALUE_KNOBS;
    let choke = cycle;
    controls.turn(SELECT, 1)?;
    controls.tap(EDIT)?;
    controls.tap(OCTAVE_UP)?;
    controls.tap(OCTAVE_UP)?;
    controls.expect_new_screen("the stretch of a chop")?;
    for key in CHOP_KEYS {
        controls.tap(FIRST_KEY + key)?;
        controls.turn(speed, FIRST_SPEED)?;
        controls.expect_new_value("the first speed of a chop")?;
        controls.turn(speed, STRETCHED)?;
        controls.expect_new_value("the speed of a chop")?;
        controls.turn_together(&[
            (pitch, HIGHEST_PITCH),
            (cycle, SHORTEST_CYCLE),
            (length, TRIPLE_LENGTH),
        ])?;
        controls.expect_new_value("the pitch, the cycle, and the length of a chop")?;
    }
    controls.key(LFO, true)?;
    controls.turn(ALGORITHM, -LAST_MODULATOR)?;
    controls.turn(cycle, HALF_CYCLES)?;
    controls.expect_new_screen("LFO and the cycle")?;
    controls.key(LFO, false)?;
    controls.tap(OCTAVE_UP)?;
    controls.expect_new_screen("the choke group of a chop")?;
    for key in CHOP_KEYS {
        controls.tap(FIRST_KEY + key)?;
        controls.turn(choke, NO_CHOKE)?;
        controls.expect_new_value("the choke group of a chop")?;
    }
    controls.tap(HOME)?;
    controls.tap(HOME)?;
    controls.expect_new_screen("HOME from the stretch")?;
    controls.turn(SELECT, -1)
}

/// Makes the filters in the first slot and in the synthesizers and one band of the equalizer in the
/// last slot steep, and gives the distortion in the second slot its slowest type and all of its
/// options. Selects the first track again.
fn choose_costliest(controls: &mut Controls<'_>) -> Result<(), PrototypeError> {
    let [first, bias, tone, last] = VALUE_KNOBS;
    for track in 0..TRACKS {
        if track > 0 {
            controls.turn(SELECT, 1)?;
        }
        controls.tap(FX)?;
        controls.turn(SELECT, -LAST_SLOT)?;
        controls.tap(EDIT)?;
        controls.expect_new_screen("EDIT on a filter")?;
        controls.turn(last, STEEP)?;
        controls.expect_new_value("the slope of a filter")?;
        controls.tap(HOME)?;
        controls.turn(SELECT, 1)?;
        controls.tap(EDIT)?;
        controls.expect_new_screen("EDIT on a distortion")?;
        controls.turn(SELECT, SINE_FOLD)?;
        controls.turn_together(&[(bias, 25), (tone, 25), (last, -25)])?;
        controls.expect_new_value("the options of a distortion")?;
        controls.tap(HOME)?;
        controls.expect_new_screen("HOME from a distortion to the slots")?;
        controls.turn_together(&[first, tone].map(|knob| (knob, HALF_MIX)))?;
        controls.expect_new_value("the mixes of a filter and an equalizer")?;
        controls.turn(SELECT, 1)?;
        controls.tap(EDIT)?;
        controls.expect_new_screen("EDIT on the bands of an equalizer")?;
        open_page(controls, TYPE_PAGE)?;
        let (knob, turns) = STEEP_PEAK;
        controls.turn(knob, turns)?;
        controls.expect_new_value("the types of an equalizer")?;
        controls.tap(HOME)?;
        controls.expect_new_screen("HOME from an equalizer to the slots")?;
        for _ in 0..2 {
            controls.tap(HOME)?;
        }
        controls.expect_new_screen("HOME from a distortion")?;
        if track >= 2 {
            controls.tap(EDIT)?;
            for _ in 0..FILTER_PAGE {
                controls.tap(OCTAVE_UP)?;
            }
            controls.expect_new_screen("the filter of a synthesizer")?;
            controls.turn(first, FIRST_TYPE)?;
            controls.turn(first, LOW_24)?;
            controls.expect_new_value("the type of a filter")?;
            controls.tap(HOME)?;
            controls.tap(HOME)?;
            controls.expect_new_screen("HOME from the filter")?;
        }
    }
    controls.turn(SELECT, 1 - TRACKS)
}
