use core::{error::Error, fmt};

use fm1_soc::periph::Action;

use crate::{
    board::{Board, Stop},
    machine::{describe_log, power_on},
};

/// The channel of the ADC that measures the battery, and a count of an empty one.
const BATTERY_CHANNEL: usize = 3;
const EMPTY_BATTERY: u16 = 500;

const LOG: &[u8] = b"vave-prototype: started\n";
const INSTRUCTIONS_PER_STEP: u32 = 20_000;
const PIXELS: usize = 240 * 240;

/// The numbers of the controls in the emulator.
const OCTAVE_UP: u8 = 1;
const SEL: u8 = 3;
const ENV: u8 = 4;
const EDIT: u8 = 6;
const GLO: u8 = 7;
const HOME: u8 = 8;
const SEQ: u8 = 11;
const PLAY: u8 = 12;
/// The buttons that work on the overview of a song that is stopped and saved.
const LIT_BUTTONS: [u8; 5] = [ENV, EDIT, HOME, SEQ, PLAY];
const FIRST_KEY: u8 = 14;
const CLIP_KEYS: [u8; 3] = [FIRST_KEY, FIRST_KEY + 2, FIRST_KEY + 14];
const OVERVIEW_KEY: u8 = FIRST_KEY + 1;
const MIXER_KEY: u8 = FIRST_KEY + 3;
const SCENE_KEY: u8 = FIRST_KEY + 15;
const SELECT: u8 = 0;

/// The matrix lights each of its 11 columns in turn, so a lit LED is on for about 9 % of the
/// time, and this part of it tells a lit one from a dark one.
const LIT: f32 = 0.03;

/// The loudest sample that counts as silence, of 32,768.
const SILENCE: u16 = 8;
/// The loudest sample of the song is at least this, of 32,768.
const LOUD: u16 = 3_000;

/// Why the image for the emulator fails its check.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrototypeError {
    /// The processor met something that it cannot perform, the image reset the chip,
    /// or it used almost all of a stack.
    Fault(String),
    /// The log holds something else than the line of the start.
    Log(String),
    /// The display did not change after a control was used.
    SameScreen(&'static str),
    /// Other buttons are lit on the overview than those that work there.
    Lights(Vec<u8>),
    /// The loudest sample of a part of the script was not what it should be.
    Level(&'static str, u16),
}

impl fmt::Display for PrototypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fault(reason) => write!(f, "the processor faulted: {reason}"),
            Self::Log(log) => write!(f, "expected only the line of the start, {log}"),
            Self::SameScreen(step) => write!(f, "the screen stays the same after: {step}"),
            Self::Lights(lit) => write!(f, "the lit buttons on the overview are {lit:?}"),
            Self::Level(step, level) => write!(f, "the loudest sample is {level} in: {step}"),
        }
    }
}

impl Error for PrototypeError {}

struct Script {
    board: Board,
    screen: Vec<u16>,
}

impl Script {
    /// Runs for this many milliseconds and returns the loudest sample.
    fn wait(&mut self, millis: u64) -> Result<u16, PrototypeError> {
        let first = self.board.soc().periph.audio.len();
        let end = self.board.soc().periph.ms() + millis;
        while self.board.soc().periph.ms() < end {
            match self.board.run(INSTRUCTIONS_PER_STEP) {
                Ok(Stop::Budget) => {}
                Ok(Stop::CoreReset { .. } | Stop::ResetDue) => {
                    return Err(PrototypeError::Fault("the image reset the chip".to_owned()));
                }
                Err(reason) => return Err(PrototypeError::Fault(reason)),
            }
        }
        let soc = self.board.soc();
        if soc.console != LOG {
            return Err(PrototypeError::Log(describe_log(&soc.console)));
        }
        let samples = soc.periph.audio.get(first..).unwrap_or_default();
        let sizes = samples.iter().map(|sample| sample.unsigned_abs());
        Ok(sizes.max().unwrap_or_default())
    }

    fn key(&mut self, id: u8, down: bool) -> Result<(), PrototypeError> {
        let key = Action::Key { id, down };
        self.board.bus().soc.periph.apply(&key);
        self.wait(40).map(|_| ())
    }

    fn tap(&mut self, id: u8) -> Result<(), PrototypeError> {
        self.key(id, true)?;
        self.key(id, false)
    }

    /// Checks which of the 14 buttons are lit on the overview.
    fn expect_lights(&mut self) -> Result<(), PrototypeError> {
        self.board.bus().soc.periph.led_take();
        self.wait(100)?;
        let shares = self.board.bus().soc.periph.led_take();
        let buttons = (0..FIRST_KEY).zip(shares);
        let lit: Vec<u8> = buttons
            .filter(|(_, share)| *share > LIT)
            .map(|(button, _)| button)
            .collect();
        if lit == LIT_BUTTONS {
            Ok(())
        } else {
            Err(PrototypeError::Lights(lit))
        }
    }

    fn turn(&mut self, enc: u8, clicks: i32) -> Result<(), PrototypeError> {
        self.board
            .bus()
            .soc
            .periph
            .apply(&Action::Enc { enc, clicks });
        self.wait(200).map(|_| ())
    }

    /// Checks that `step` has changed at least a tenth of the display.
    fn expect_new_screen(&mut self, step: &'static str) -> Result<(), PrototypeError> {
        self.wait(200)?;
        let shown = self.board.soc().lcd.fb.iter().copied();
        let new: Vec<u16> = shown.collect();
        let changed = new.iter().zip(&self.screen).filter(|(new, old)| new != old);
        let is_new = self.screen.len() != new.len() || changed.count() > PIXELS / 10;
        self.screen = new;
        if is_new {
            Ok(())
        } else {
            Err(PrototypeError::SameScreen(step))
        }
    }
}

fn expect(is_right: bool, step: &'static str, level: u16) -> Result<(), PrototypeError> {
    if is_right {
        Ok(())
    } else {
        Err(PrototypeError::Level(step, level))
    }
}

/// Boots the image for the emulator, uses its controls, and checks what it shows and
/// plays.
///
/// The image writes a line to its log whenever a block of audio comes too late, and any
/// such line fails the check. The emulator models the time that instructions take only
/// roughly, so this says little about the chip.
///
/// # Errors
///
/// Returns [`PrototypeError`] for the first thing that is wrong.
pub fn check_prototype(image: &[u8]) -> Result<(), PrototypeError> {
    let mut script = Script {
        board: power_on(image),
        screen: Vec::new(),
    };
    let level = script.wait(1_000)?;
    expect(level <= SILENCE, "the start", level)?;
    script.expect_new_screen("the start")?;
    script.tap(PLAY)?;
    script.expect_new_screen("a key on the first screen")?;
    script.expect_lights()?;

    script.key(GLO, true)?;
    script.wait(400)?;
    script.expect_new_screen("a held GLO")?;
    let battery = &mut script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL];
    let full = core::mem::replace(battery, EMPTY_BATTERY);
    script.wait(4_000)?;
    script.expect_new_screen("an empty battery")?;
    script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = full;
    script.key(GLO, false)?;
    script.expect_new_screen("the release of GLO")?;

    script.tap(CLIP_KEYS[0])?;
    let level = script.wait(1_500)?;
    expect(level >= LOUD, "a clip of drums", level)?;
    script.tap(SCENE_KEY)?;
    script.wait(6_000)?;
    for screen_key in [MIXER_KEY, OVERVIEW_KEY] {
        script.tap(screen_key)?;
        script.expect_new_screen("a screen key")?;
        script.wait(2_000)?;
    }
    for clip_key in CLIP_KEYS {
        script.key(clip_key, true)?;
        script.tap(EDIT)?;
        script.key(clip_key, false)?;
        script.expect_new_screen("a held clip and EDIT")?;
        script.key(clip_key, true)?;
        script.turn(SELECT, 2)?;
        script.key(clip_key, false)?;
        script.tap(OCTAVE_UP)?;
        let level = script.wait(3_000)?;
        expect(level >= LOUD, "the whole song", level)?;
        script.tap(HOME)?;
        script.expect_new_screen("HOME")?;
    }
    script.tap(HOME)?;
    script.expect_new_screen("HOME on the overview")?;
    script.turn(SELECT, 1)?;
    script.tap(SEL)?;
    script.expect_new_screen("another project with unsaved changes")?;
    let level = script.wait(1_000)?;
    expect(level >= LOUD, "the question about unsaved changes", level)?;
    script.tap(SEL)?;
    script.expect_new_screen("the answer to save")?;
    script.wait(9_000)?;
    let level = script.wait(500)?;
    expect(level <= SILENCE, "the empty project", level)?;
    script.tap(HOME)?;
    for _ in 0..2 {
        script.tap(FIRST_KEY)?;
    }
    script.expect_new_screen("the first project again")?;
    script.tap(CLIP_KEYS[0])?;
    let level = script.wait(1_500)?;
    expect(level >= LOUD, "a clip of the first project", level)?;

    script.tap(PLAY)?;
    script.wait(9_000)?;
    let level = script.wait(500)?;
    expect(level <= SILENCE, "the time after the stop", level)
}
