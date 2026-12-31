//! The scenes of the demo song in the time that the chip needs by a model.

use core::fmt;
use std::thread;

use fm1_soc::periph::Action;

use crate::{
    chip_model::{ChipModel, ChipTime},
    display_watch::DisplayWatch,
    machine::power_on_firmware,
    prototype::{
        ALGORITHM, EDIT, ENV, FIRST_KEY, FX, HOME, Heard, LFO, OCTAVE_UP, PrototypeError, REC,
        SELECT, Script,
    },
    song_times::Executed,
    unit::Load,
};

/// The keys that start the scenes on the overview, in the numbers of the emulator.
const SCENE_KEYS: [u8; 4] = [
    FIRST_KEY + 15,
    FIRST_KEY + 17,
    FIRST_KEY + 20,
    FIRST_KEY + 22,
];
/// The time in which the image starts, which the model leaves out.
const START_MILLIS: u64 = 1_500;
const PRESS_MILLIS: u64 = 50;
/// A new page is complete after this time.
const PAGE_MILLIS: u64 = 300;
/// The longest time from a button to a complete page. It may only fall.
const LONGEST_PAGE_MILLIS: u64 = 270;
/// The time after which an incomplete page is given up.
const PAGE_LOOK_MILLIS: u64 = 2 * LONGEST_PAGE_MILLIS;
/// The time in which the sounds of a scene come in.
const LAUNCH_MILLIS: u64 = 1_700;
/// The image counts its pictures in each second, so each of these looks takes a bit longer.
const LOOK_MILLIS: u64 = 1_050;
/// The 128 frames that a piece of work of the second processor stands for, at 44,100 frames in a
/// second and 240 emulated cycles in a microsecond.
const PIECE_CYCLES: u64 = 128 * 240_000_000 / 44_100;
/// The time for the answer to a status request.
const ANSWER_MILLIS: u64 = 30;
/// The knobs that change a value on the overview and on the page of a sound.
const VALUE_KNOBS: [u8; 4] = [2, 3, 4, 5];
/// The time between two turns of a knob, which is faster than a hand turns one.
const TURN_MILLIS: u64 = 20;
/// A macro has 100 values, so each of these turns changes it.
const MACRO_TURNS: usize = 100;
/// The parts of a recording. The first one only fills the simulated cache.
const RECORDED_MILLIS: [u64; 2] = [100, 700];
/// Fewer pictures in a second look like a display that stands still.
const LEAST_PICTURES: u8 = 15;
/// The water moves every 40 ms. A move that is left out makes a gap of 80 ms, and one that waits
/// for a block or for many clips stays below this.
const LONGEST_GAP_MILLIS: u64 = 60;
/// The loudest sample of a scene is at least this, of 32,768.
const LEAST_LEVEL: u16 = 500;

/// The turns of ALGORITHM from an empty slot that lead to a filter, a distortion, and an
/// equalizer. These are the most expensive kinds, and each one goes into a slot of its own.
const EFFECTS: [i32; 3] = [1, 2, 3];
/// The turns of SELECT from the first slot to the last one. The screen opens with the slot that
/// was selected last.
const LAST_SLOT: i32 = 2;
const LAST_MODULATOR: i32 = 3;
/// The turns of ALGORITHM from the first modulator to the first macro.
const FIRST_MACRO: i32 = 4;
/// The turns of SELECT from the first track to the synthesizer whose macro turns.
const MACRO_TRACK: i32 = 2;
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
/// The turns to the shortest cycle, with which a crossfade starts in every block.
const SHORTEST_CYCLE: i32 = -60;
/// The turns to three times the length, in semitones, and from the first choke group to none.
const TRIPLE_LENGTH: i32 = 19;
const NO_CHOKE: i32 = -1;
/// The turns that let a modulator move the cycle over a quarter of the range of its parameter.
const HALF_CYCLES: i32 = 25;

/// How much of the demo song a check plays.
#[derive(Clone, Copy, Debug)]
pub struct SceneExtent {
    /// The scenes, by their numbers.
    scenes: &'static [usize],
    /// The looks at each scene without a turning knob.
    looks: usize,
    /// The turns of the value knobs on each screen.
    turns: usize,
}

const NUMBERS: &[usize] = &[1, 2, 3, 4];
/// Every scene, for as long as the figures need.
pub const ALL_SCENES: SceneExtent = SceneExtent {
    scenes: NUMBERS,
    looks: 3,
    turns: 50,
};
/// The scenes whose slowest block takes the most time of all with the costliest setup.
pub const SLOWEST_SCENES: SceneExtent = SceneExtent {
    scenes: &[2, 3],
    looks: 2,
    turns: 24,
};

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
    const fn has_effects(self) -> bool {
        matches!(self, Self::Effects | Self::Everything | Self::Costliest)
    }
}

/// Puts three effects on each track, with the controls that a user has, and selects the first
/// track again.
fn add_effects(script: &mut Script) -> Result<(), PrototypeError> {
    for track in 0..TRACKS {
        if track > 0 {
            script.turn(SELECT, 1)?;
        }
        script.tap(FX)?;
        script.expect_new_screen("FX on a track")?;
        script.turn(SELECT, -LAST_SLOT)?;
        for (slot, kind) in EFFECTS.into_iter().enumerate() {
            if slot > 0 {
                script.turn(SELECT, 1)?;
            }
            script.turn(ALGORITHM, kind)?;
        }
        script.expect_new_screen("three effects")?;
        script.tap(HOME)?;
        script.tap(HOME)?;
        script.expect_new_screen("HOME from the slots")?;
    }
    script.turn(SELECT, 1 - TRACKS)
}

/// Holds LFO and lets each modulator of the track on the screen move the value of another knob. LFO
/// stays held.
fn assign_each_knob(script: &mut Script) -> Result<(), PrototypeError> {
    script.key(LFO, true)?;
    script.turn(ALGORITHM, -LAST_MODULATOR)?;
    for (number, knob) in VALUE_KNOBS.into_iter().enumerate() {
        if number > 0 {
            script.turn(ALGORITHM, 1)?;
        }
        script.turn(knob, 25)?;
    }
    Ok(())
}

/// Lets each modulator of every track move the value of another knob, chooses a kind for each,
/// and selects the first track again. The first knob of the sampler has no value that moves.
fn assign_modulators(script: &mut Script) -> Result<(), PrototypeError> {
    for (track, page) in (0..TRACKS).zip([Some(EDIT), Some(OCTAVE_UP), None, None]) {
        if track > 0 {
            script.turn(SELECT, 1)?;
        }
        script.tap(EDIT)?;
        if let Some(button) = page {
            script.tap(button)?;
        }
        script.expect_new_screen("EDIT on a track")?;
        assign_each_knob(script)?;
        script.expect_new_screen("LFO and the knobs")?;
        script.tap(EDIT)?;
        script.key(LFO, false)?;
        script.expect_new_screen("LFO and EDIT")?;
        script.turn(SELECT, -LAST_MODULATOR)?;
        for kind in 1..=LAST_MODULATOR {
            script.turn(SELECT, 1)?;
            script.turn(ALGORITHM, kind)?;
        }
        script.tap(HOME)?;
        script.tap(HOME)?;
        script.expect_new_screen("HOME from the modulators")?;
    }
    script.turn(SELECT, 1 - TRACKS)
}

/// Turns the pages of an effect up.
fn open_page(script: &mut Script, page: usize) -> Result<(), PrototypeError> {
    for _ in 0..page {
        script.tap(OCTAVE_UP)?;
        script.expect_new_value("a page of an effect")?;
    }
    Ok(())
}

/// Lets each modulator of every track move a value on this page of the equalizer in the last slot,
/// and selects the first track again.
fn move_effects(script: &mut Script, page: usize) -> Result<(), PrototypeError> {
    for track in 0..TRACKS {
        if track > 0 {
            script.turn(SELECT, 1)?;
        }
        script.tap(FX)?;
        script.turn(SELECT, LAST_SLOT)?;
        script.tap(EDIT)?;
        script.expect_new_screen("EDIT on an effect")?;
        open_page(script, page)?;
        assign_each_knob(script)?;
        script.expect_new_screen("LFO and the knobs on an effect")?;
        script.key(LFO, false)?;
        for _ in 0..3 {
            script.tap(HOME)?;
        }
        script.expect_new_screen("HOME from an effect")?;
    }
    script.turn(SELECT, 1 - TRACKS)
}

/// Lets the first macro of a synthesizer move four values of its sound and four of the equalizer in
/// the last slot, and selects the first track again.
fn assign_macro(script: &mut Script) -> Result<(), PrototypeError> {
    let assign = |script: &mut Script| {
        for knob in VALUE_KNOBS {
            script.turn(knob, 25)?;
        }
        script.expect_new_screen("LFO and the knobs for a macro")?;
        script.key(LFO, false)
    };
    script.turn(SELECT, MACRO_TRACK)?;
    script.tap(EDIT)?;
    script.expect_new_screen("EDIT on a synthesizer")?;
    script.key(LFO, true)?;
    script.turn(ALGORITHM, -LAST_MODULATOR)?;
    script.turn(ALGORITHM, FIRST_MACRO)?;
    assign(script)?;
    script.tap(HOME)?;
    script.tap(FX)?;
    script.turn(SELECT, LAST_SLOT)?;
    script.tap(EDIT)?;
    script.expect_new_screen("EDIT on an equalizer")?;
    open_page(script, FREQUENCY_PAGE)?;
    script.key(LFO, true)?;
    assign(script)?;
    for _ in 0..3 {
        script.tap(HOME)?;
    }
    script.expect_new_screen("HOME from an equalizer")?;
    script.turn(SELECT, -MACRO_TRACK)
}

/// Stretches every chop of the sampler with the shortest cycle, at the pitch that needs the most
/// samples, lets the first modulator move their cycles, and selects the first track again. Each
/// chop lasts about three times as long as it is, and none ends another one, so each new one
/// replaces the older of two.
fn stretch_chops(script: &mut Script) -> Result<(), PrototypeError> {
    let [speed, pitch, cycle, length] = VALUE_KNOBS;
    let choke = cycle;
    script.turn(SELECT, 1)?;
    script.tap(EDIT)?;
    script.tap(OCTAVE_UP)?;
    script.tap(OCTAVE_UP)?;
    script.expect_new_screen("the stretch of a chop")?;
    for key in CHOP_KEYS {
        script.tap(FIRST_KEY + key)?;
        script.turn(speed, FIRST_SPEED)?;
        script.expect_new_value("the first speed of a chop")?;
        script.turn(speed, STRETCHED)?;
        script.expect_new_value("the speed of a chop")?;
        script.turn(pitch, HIGHEST_PITCH)?;
        script.expect_new_value("the pitch of a chop")?;
        script.turn(cycle, SHORTEST_CYCLE)?;
        script.expect_new_value("the cycle of a chop")?;
        script.turn(length, TRIPLE_LENGTH)?;
        script.expect_new_value("the length of a chop")?;
    }
    script.key(LFO, true)?;
    script.turn(ALGORITHM, -LAST_MODULATOR)?;
    script.turn(cycle, HALF_CYCLES)?;
    script.expect_new_screen("LFO and the cycle")?;
    script.key(LFO, false)?;
    script.tap(OCTAVE_UP)?;
    script.expect_new_screen("the choke group of a chop")?;
    for key in CHOP_KEYS {
        script.tap(FIRST_KEY + key)?;
        script.turn(choke, NO_CHOKE)?;
        script.expect_new_value("the choke group of a chop")?;
    }
    script.tap(HOME)?;
    script.tap(HOME)?;
    script.expect_new_screen("HOME from the stretch")?;
    script.turn(SELECT, -1)
}

/// Makes the filters in the first slot and in the synthesizers and one band of the equalizer in the
/// last slot steep, and gives the distortion in the second slot its slowest type and all of its
/// options. Selects the first track again.
fn choose_costliest(script: &mut Script) -> Result<(), PrototypeError> {
    let [first, bias, tone, last] = VALUE_KNOBS;
    for track in 0..TRACKS {
        if track > 0 {
            script.turn(SELECT, 1)?;
        }
        script.tap(FX)?;
        script.turn(SELECT, -LAST_SLOT)?;
        script.tap(EDIT)?;
        script.expect_new_screen("EDIT on a filter")?;
        script.turn(last, STEEP)?;
        script.expect_new_value("the slope of a filter")?;
        script.tap(HOME)?;
        script.turn(SELECT, 1)?;
        script.tap(EDIT)?;
        script.expect_new_screen("EDIT on a distortion")?;
        script.turn(SELECT, SINE_FOLD)?;
        for (knob, clicks) in [(bias, 25), (tone, 25), (last, -25)] {
            script.turn(knob, clicks)?;
        }
        script.expect_new_value("the options of a distortion")?;
        script.tap(HOME)?;
        script.expect_new_screen("HOME from a distortion to the slots")?;
        for knob in [first, tone] {
            script.turn(knob, HALF_MIX)?;
        }
        script.expect_new_value("the mixes of a filter and an equalizer")?;
        script.turn(SELECT, 1)?;
        script.tap(EDIT)?;
        script.expect_new_screen("EDIT on the bands of an equalizer")?;
        open_page(script, TYPE_PAGE)?;
        let (knob, turns) = STEEP_PEAK;
        script.turn(knob, turns)?;
        script.expect_new_value("the types of an equalizer")?;
        script.tap(HOME)?;
        script.expect_new_screen("HOME from an equalizer to the slots")?;
        for _ in 0..2 {
            script.tap(HOME)?;
        }
        script.expect_new_screen("HOME from a distortion")?;
        if track >= 2 {
            script.tap(EDIT)?;
            for _ in 0..FILTER_PAGE {
                script.tap(OCTAVE_UP)?;
            }
            script.expect_new_screen("the filter of a synthesizer")?;
            script.turn(first, FIRST_TYPE)?;
            script.turn(first, LOW_24)?;
            script.expect_new_value("the type of a filter")?;
            script.tap(HOME)?;
            script.tap(HOME)?;
            script.expect_new_screen("HOME from the filter")?;
        }
    }
    script.turn(SELECT, 1 - TRACKS)
}

/// What a scene needs while it plays on the overview.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct SceneLoad {
    /// The number of the scene, from 1.
    pub scene: usize,
    /// The mean time of a block in the slowest second, in thousandths of its length.
    pub mean: u16,
    /// The time of the slowest block, in thousandths of its length.
    pub slowest: u16,
    /// The fewest pictures in a second.
    pub pictures: u8,
    /// The largest part of a second in which the first processor waited for the second one, in
    /// thousandths.
    pub waiting: u64,
    /// The largest part of a second in which the second processor worked, in thousandths.
    pub second: u64,
    /// The longest piece of work of the second processor, in thousandths of the time that it
    /// stands for.
    pub longest: u64,
    /// The time of the slowest block while knobs are turned on the overview and on the page of
    /// a sound of the drum kit, in thousandths of its length.
    pub turning: [u16; 2],
    /// The same on the page of each insert effect of the drum kit, if it has any.
    pub effects: Option<[u16; 3]>,
    /// The same while the macro of an armed track moves 8 values, if one does, with the fewest
    /// pictures in a second.
    pub macros: Option<(u16, u8)>,
    /// The longest time between two moves of the water, or between one and an edge of the
    /// measurement, in milliseconds.
    pub gap: u64,
    /// The first strip of the display and the number of strips above the water that were drawn
    /// during this time.
    pub gap_strips: (u32, u32),
    /// How many times between two moves were longer than 60 ms.
    pub gaps: usize,
    /// The time from the button to the complete page of the drum kit, in milliseconds.
    pub page: u64,
    /// The same for the page of each insert effect of the drum kit and for the way back to the
    /// overview, if the drum kit has effects.
    pub further_pages: Option<[u64; 4]>,
}

impl fmt::Display for SceneLoad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "scene {}: a block takes {} thousandths of its length, the slowest {}, with at least {} pictures a second, CPU0 waits for {} thousandths of the time, and CPU1 works for {}, its longest piece for {} of its length. The slowest block takes {} while knobs turn on the overview, and {} on a page of the drum kit. The water stands still for at most {} ms, while {} other strips from strip {} on are drawn, {} times for more than 60 ms, and the page of the drum kit is complete after {} ms",
            self.scene,
            self.mean,
            self.slowest,
            self.pictures,
            self.waiting,
            self.second,
            self.longest,
            self.turning[0],
            self.turning[1],
            self.gap,
            self.gap_strips.1,
            self.gap_strips.0,
            self.gaps,
            self.page
        )?;
        if let Some([first, second, third]) = self.effects {
            write!(
                f,
                ". The slowest block takes {first}, {second}, and {third} while knobs turn on the pages of the three effects"
            )?;
        }
        if let Some([first, second, third, overview]) = self.further_pages {
            write!(
                f,
                ", the pages of the effects are complete after {first}, {second}, and {third} ms, and the overview after {overview} ms"
            )?;
        }
        if let Some((slowest, pictures)) = self.macros {
            write!(
                f,
                ", and {slowest} while a macro turns, with at least {pictures} pictures a second"
            )?;
        }
        Ok(())
    }
}

/// A script whose time passes as on the chip.
struct ChipScript {
    script: Script,
    time: ChipTime,
    display: DisplayWatch,
}

impl ChipScript {
    /// Starts the image and one scene of its song, and waits until all of its sounds play.
    fn playing(image: &[u8], model: ChipModel, key: u8, setup: SceneSetup) -> Result<Self, String> {
        let mut board = power_on_firmware(image);
        if let Some(store) = &mut board.bus().store {
            store.keep_song();
        }
        let mut script = Script::new(board, b"");
        script.board.bus().soc.usb_plug();
        let started = script.wait(START_MILLIS);
        let prepared = started.and_then(|_| match setup {
            SceneSetup::Plain => Ok(()),
            SceneSetup::Effects => add_effects(&mut script),
            SceneSetup::Modulators => assign_modulators(&mut script),
            SceneSetup::Everything => {
                add_effects(&mut script)?;
                assign_modulators(&mut script)?;
                move_effects(&mut script, 0)
            }
            SceneSetup::Costliest => {
                add_effects(&mut script)?;
                assign_modulators(&mut script)?;
                stretch_chops(&mut script)?;
                choose_costliest(&mut script)?;
                move_effects(&mut script, FREQUENCY_PAGE)?;
                assign_macro(&mut script)
            }
        });
        prepared.map_err(|error| error.to_string())?;
        script.board.bus().soc.lcd_timed = true;
        let mut playing = Self {
            display: DisplayWatch::new(script.board.soc()),
            time: ChipTime::new(model),
            script,
        };
        for (is_down, millis) in [(true, PRESS_MILLIS), (false, LAUNCH_MILLIS)] {
            let key = Action::Key {
                id: key,
                down: is_down,
            };
            playing.script.board.bus().soc.periph.apply(&key);
            playing.wait(millis, |_| ())?;
        }
        Ok(playing)
    }

    /// Lets the time pass, and calls `each` after each instruction.
    fn wait(&mut self, millis: u64, mut each: impl FnMut(&Script)) -> Result<(), String> {
        let end = self.script.board.soc().periph.ms() + millis;
        while !self.script.board.has_reached(end) {
            self.script.board.step_in_time(&mut self.time)?;
            self.display.note(self.script.board.soc());
            each(&self.script);
        }
        Ok(())
    }

    fn load(&mut self) -> Result<Load, String> {
        self.script.request_status();
        self.wait(ANSWER_MILLIS, |_| ())?;
        Ok(self.script.take_status()?.load)
    }

    /// Turns the knobs one after the other on the present screen, and returns the slowest block.
    fn turn_knobs(&mut self, scene: usize, extent: SceneExtent) -> Result<u16, String> {
        self.load()?;
        for (turn, enc) in VALUE_KNOBS
            .into_iter()
            .cycle()
            .take(extent.turns)
            .enumerate()
        {
            let clicks = if (turn / VALUE_KNOBS.len()).is_multiple_of(2) {
                -1
            } else {
                1
            };
            self.turn(enc, clicks, TURN_MILLIS)?;
        }
        Ok(self.load_while_turning(scene)?.slowest)
    }

    fn turn(&mut self, enc: u8, clicks: i32, millis: u64) -> Result<(), String> {
        let action = Action::Enc { enc, clicks };
        self.script.board.bus().soc.periph.apply(&action);
        self.wait(millis, |_| ())
    }

    fn load_while_turning(&mut self, scene: usize) -> Result<Load, String> {
        let load = self.load()?;
        if load.late > 0 {
            return Err(format!(
                "scene {scene} plays with late blocks while knobs turn, {load:?}"
            ));
        }
        Ok(load)
    }

    /// Arms the track with the macro on the overview, and turns the macro from one end to the
    /// other. Returns the slowest block and the fewest pictures in a second. It waits before the
    /// first turn, because a report tells of the last complete second, and this must not be one
    /// in which the page before was still drawn.
    fn turn_macro(&mut self, scene: usize) -> Result<(u16, u8), String> {
        self.turn(SELECT, MACRO_TRACK, PRESS_MILLIS)?;
        self.tap(REC)?;
        self.wait(LOOK_MILLIS, |_| ())?;
        self.load()?;
        let (mut slowest, mut pictures) = (0, u8::MAX);
        let turns_in_a_look = usize::try_from(LOOK_MILLIS / TURN_MILLIS).unwrap_or(MACRO_TURNS);
        for turn in 1..=MACRO_TURNS {
            self.turn(VALUE_KNOBS[0], 1, TURN_MILLIS)?;
            if turn.is_multiple_of(turns_in_a_look) || turn == MACRO_TURNS {
                let load = self.load_while_turning(scene)?;
                slowest = slowest.max(load.slowest);
                pictures = pictures.min(load.pictures);
            }
        }
        if pictures < LEAST_PICTURES {
            return Err(format!(
                "scene {scene} shows only {pictures} pictures a second while a macro turns"
            ));
        }
        Ok((slowest, pictures))
    }

    /// Presses a button and waits until its screen is complete.
    fn tap(&mut self, id: u8) -> Result<(), String> {
        for down in [true, false] {
            let key = Action::Key { id, down };
            self.script.board.bus().soc.periph.apply(&key);
            self.wait(PRESS_MILLIS, |_| ())?;
        }
        self.wait(PAGE_MILLIS, |_| ())
    }

    /// Presses a button that opens a page, and returns the time until this is complete.
    fn open(&mut self, id: u8, scene: usize, page: &str) -> Result<u64, String> {
        self.display.forget();
        let start = self.script.board.soc().periph.ms();
        self.tap(id)?;
        loop {
            let now = self.script.board.soc().periph.ms();
            match self.display.page_after(start, now) {
                Some(millis) if millis <= LONGEST_PAGE_MILLIS => return Ok(millis),
                Some(millis) => {
                    return Err(format!(
                        "scene {scene} takes {millis} ms to show {page}, and {LONGEST_PAGE_MILLIS} are allowed"
                    ));
                }
                None if now - start > PAGE_LOOK_MILLIS => {
                    return Err(format!(
                        "scene {scene} has not completed {page} after {} ms, and {LONGEST_PAGE_MILLIS} are allowed",
                        now - start
                    ));
                }
                None => self.wait(TURN_MILLIS, |_| ())?,
            }
        }
    }

    /// Turns the knobs on the overview, on the first page of the drum kit, and on the page of
    /// each of its effects, and a macro of an armed track. Notes the slowest blocks, and how long the first page takes to open.
    fn turn_all_knobs(
        &mut self,
        result: &mut SceneLoad,
        setup: SceneSetup,
        extent: SceneExtent,
    ) -> Result<(), String> {
        let overview = self.turn_knobs(result.scene, extent)?;
        result.page = self.open(ENV, result.scene, "a page of the drum kit")?;
        result.turning = [overview, self.turn_knobs(result.scene, extent)?];
        if !setup.has_effects() {
            return Ok(());
        }
        self.tap(HOME)?;
        self.tap(FX)?;
        let (mut slowest, mut pages) = ([0; 3], [0; 4]);
        for (slot, (slowest, page)) in slowest.iter_mut().zip(&mut pages).enumerate() {
            let clicks = if slot == 0 { -LAST_SLOT } else { 1 };
            self.turn(SELECT, clicks, PRESS_MILLIS)?;
            let name = format!("the page of effect {}", slot + 1);
            *page = self.open(EDIT, result.scene, &name)?;
            *slowest = self.turn_knobs(result.scene, extent)?;
            self.tap(HOME)?;
        }
        self.tap(HOME)?;
        pages[3] = self.open(HOME, result.scene, "the overview")?;
        (result.effects, result.further_pages) = (Some(slowest), Some(pages));
        if setup == SceneSetup::Costliest {
            result.macros = Some(self.turn_macro(result.scene)?);
        }
        Ok(())
    }

    fn measure(
        &mut self,
        scene: usize,
        setup: SceneSetup,
        extent: SceneExtent,
    ) -> Result<SceneLoad, String> {
        self.load()?;
        let first = self.script.board.soc().periph.audio.len();
        let mut result = SceneLoad {
            scene,
            mean: 0,
            slowest: 0,
            pictures: u8::MAX,
            waiting: 0,
            second: 0,
            longest: 0,
            turning: [0; 2],
            effects: None,
            macros: None,
            gap: 0,
            gap_strips: (0, 0),
            gaps: 0,
            page: 0,
            further_pages: None,
        };
        self.display.forget();
        let start = self.script.board.soc().periph.ms();
        self.time.take_work();
        for _ in 0..extent.looks {
            self.wait(LOOK_MILLIS, |_| ())?;
            let load = self.load()?;
            if load.late > 0 {
                return Err(format!("scene {scene} plays with late blocks, {load:?}"));
            }
            result.mean = result.mean.max(load.mean);
            result.slowest = result.slowest.max(load.slowest);
            result.pictures = result.pictures.min(load.pictures);
            let work = self.time.take_work();
            let share = |time: u64| time * 1000 / work.passed.max(1);
            result.waiting = result.waiting.max(share(work.waited));
            result.second = result.second.max(share(work.second));
            result.longest = result.longest.max(work.longest * 1000 / PIECE_CYCLES);
        }
        let end = self.script.board.soc().periph.ms();
        let gaps = self.display.gaps(start, end);
        if let Some(longest) = gaps.iter().max_by_key(|gap| gap.millis) {
            (result.gap, result.gap_strips) = (longest.millis, longest.others);
        }
        let long = gaps.iter().filter(|gap| gap.millis > LONGEST_GAP_MILLIS);
        result.gaps = long.count();
        self.turn_all_knobs(&mut result, setup, extent)?;
        let samples = &self.script.board.soc().periph.audio;
        let loudest = Heard::of(samples.get(first..).unwrap_or_default()).loudest();
        if loudest < LEAST_LEVEL {
            Err(format!(
                "scene {scene} does not sound, its loudest sample is {loudest}"
            ))
        } else if result.pictures < LEAST_PICTURES {
            Err(format!(
                "expected at least {LEAST_PICTURES} pictures a second, {result}"
            ))
        } else if result.gap > LONGEST_GAP_MILLIS {
            Err(format!(
                "expected water that moves at least every {LONGEST_GAP_MILLIS} ms, {result}"
            ))
        } else {
            Ok(result)
        }
    }

    /// Returns the lines of code that run in this time, after the mark of a part. Those of both
    /// processors stand in the order in which they come to them, because they share the cache.
    /// Adds the address of each instruction to `executed`.
    fn record(&mut self, millis: u64, executed: &mut Executed) -> Result<Vec<u32>, String> {
        let mut words = vec![u32::MAX];
        let mut last = [None; 2];
        self.wait(millis, |script| {
            let first = script.board.last_step().map(|(address, is_interrupted)| {
                executed.insert(address);
                (address / 64) | (u32::from(is_interrupted) << 31)
            });
            let second = script.board.second_places().iter();
            for address in second.clone() {
                executed.insert(*address);
            }
            let steps = first.map(|word| (0, word));
            for (processor, word) in steps
                .into_iter()
                .chain(second.map(|address| (1, address / 64)))
            {
                if last[processor] != Some(word) {
                    last[processor] = Some(word);
                    words.push(word);
                }
            }
        })?;
        Ok(words)
    }
}

/// Runs `of` on each of these scenes, each on a board of its own and all at the same time.
fn for_each_scene<T: Send>(
    scenes: &[usize],
    of: impl Fn(usize, u8) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    let of = &of;
    thread::scope(|scope| {
        let threads: Vec<_> = (1..)
            .zip(SCENE_KEYS)
            .filter(|(scene, _)| scenes.contains(scene))
            .map(|(scene, key)| scope.spawn(move || of(scene, key)))
            .collect();
        threads
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| Err("the emulator panicked".to_owned()))
            })
            .collect()
    })
}

/// Plays some scenes of the demo song in the time that the chip needs by a model, and checks that
/// it sounds, that no block comes too late, and that the screen shows enough pictures. `setup`
/// says what the controls do before.
///
/// # Errors
///
/// Returns a description of the first scene that fails.
pub fn check_scenes(
    image: &[u8],
    model: ChipModel,
    setup: SceneSetup,
    extent: SceneExtent,
) -> Result<Vec<SceneLoad>, String> {
    for_each_scene(extent.scenes, |scene, key| {
        ChipScript::playing(image, model, key, setup)?.measure(scene, setup, extent)
    })
}

/// Returns the lines of code that an image runs while each scene of its song plays, in the time
/// that the chip needs by a model.
///
/// The words are those of [`record_songs`](crate::record_songs), except that a word of all ones
/// stands before each scene and after the last one. The scenes play with both setups that have modulators
/// and effects, one after the other. All of this comes twice, and the first time is short.
///
/// # Errors
///
/// Returns a description of an instruction whose cost no source gives, or of a fault.
pub fn record_scenes(image: &[u8], model: ChipModel) -> Result<Vec<u32>, String> {
    let mut scenes = Vec::new();
    for setup in [SceneSetup::Everything, SceneSetup::Costliest] {
        scenes.extend(for_each_scene(NUMBERS, |_, key| {
            let mut script = ChipScript::playing(image, model, key, setup)?;
            let [first, second] = RECORDED_MILLIS;
            let mut executed = Executed::new();
            let first = script.record(first, &mut executed)?;
            let second = script.record(second, &mut executed)?;
            Ok(([first, second], executed))
        })?);
    }
    let rounds = [0, 1].map(|round| scenes.iter().flat_map(move |(parts, _)| &parts[round]));
    let words = rounds.into_iter().flatten().copied().chain([u32::MAX]);
    let mut executed = Executed::new();
    for (_, of_scene) in &scenes {
        executed.add(of_scene);
    }
    Ok(words.chain(executed.words()).collect())
}
