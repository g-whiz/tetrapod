use core::{error::Error, fmt, iter::zip, ops::RangeInclusive};

use crate::{
    block::names_feature,
    bus::Jack,
    load_watch::SeenLoad,
    machine::{NOMINAL_MHZ, power_on_firmware},
    prototype::{
        CLIP_KEYS, EDIT, ENV, FX, GLO, HOME, LFO, MIXER_KEY, OVERVIEW_KEY, PrototypeError,
        SCENE_KEY, Script, expect,
    },
    unit::{BATTERY_CHANNEL, StatusAnswer},
};

const MASTER_CHANNEL: usize = 4;
/// The loudest sample of the song is at least this, of 32,768.
pub(crate) const LOUD: u16 = 700;
/// A quarter of full scale, which no sample may exceed.
const HIGHEST: u16 = 8_192;
/// Half of the highest sample. The loudest part of the script exceeds it, so an image that
/// halves its samples in place of quartering them exceeds the highest one.
const LOUDEST_PART: u16 = HIGHEST / 2 + 1;
/// The numbers of knobs 1 to 4 in the emulator, which set the levels of the tracks.
const LEVEL_KNOBS: [u8; 4] = [2, 3, 4, 5];
const MASTER_AT_END: u16 = 1_023;
/// The columns of the display.
const DISPLAY_WIDTH: usize = 240;
/// The left column and a middle row of the level of each track on the overview.
const LEVELS: [(usize, usize); 4] = [(39, 19), (157, 19), (39, 127), (157, 127)];
/// A column of a level that is filled at each value above 0, and one that is filled only at
/// the end of the range, both counted from its left column.
const FILLED: usize = 3;
const FILLED_AT_END: usize = 67;
/// The loudest sample that counts as silence, of 32,768.
const SILENCE: u16 = 2;

/// A button whose light no build switches on.
const ARP: u8 = 10;

/// The buttons whose light a test build lets pulse, and blink slowly.
const PULSING: u8 = FX;
const BLINKING: u8 = 3;
/// The buttons whose light a test build dims, and which part of the sweeps shows each one.
const STEADY_LIGHTS: [(u8, f32); 3] = [(ENV, 1.0 / 7.0), (LFO, 1.0 / 4.0), (GLO, 2.0 / 7.0)];
/// The length of a look at the lights in milliseconds, which is about 20 sweeps.
const LOOK: u64 = 44;
/// The looks in two pulses of 2,048 ms.
const LOOKS: usize = 93;
/// How often a light crosses the middle in two pulses, one more or less if the looks begin
/// close to it.
const CROSSINGS: RangeInclusive<usize> = 3..=5;
/// The looks in two slow blinks of 2,000 ms.
const BLINK_LOOKS: usize = 91;
/// The dark looks among them, which are dark for 800 ms together.
const DARK_LOOKS: RangeInclusive<usize> = 14..=18;
/// The most looks during which the blinking light changes.
const CHANGING_LOOKS: usize = 5;
/// The difference in brightness that a look may show, because it cuts off some sweeps.
const LOOK_ERROR: f32 = 0.08;

/// How often the switch of the headphone jack opens again after a plug, and for how long it stays
/// in each state.
const BOUNCES: usize = 3;
const BOUNCE_MILLIS: u64 = 25;
/// Longer than the image waits for the switch to settle.
const SETTLED_MILLIS: u64 = 300;
/// Shorter than that.
const UNSETTLED_MILLIS: u64 = 240;
/// The time for the fade and for the blocks that are already in the output.
const UNPLUGGED_MILLIS: u64 = 50;

/// A count far below 557, at which fm1-rust warns of a low battery.
const EMPTY_BATTERY: u16 = 500;

/// What an image may play.
#[expect(
    clippy::exhaustive_enums,
    reason = "a firmware image is audible or silent"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The song, at a quarter of full scale at most.
    Audible,
    /// Nothing, from the first sample to the last.
    Silent,
}

/// Why a firmware image is not the instrument that it should be.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstrumentError {
    /// A step of the script failed.
    Script(PrototypeError),
    /// The display did not get the commands that it needs.
    Display(String),
    /// An image that must be silent played this sample, of 32,768.
    NotSilent(u16),
    /// After the turn of a knob to its end, counted from 0, these levels were at their ends.
    Levels(usize, [bool; 4]),
    /// A light was not what it should be.
    Light(&'static str),
    /// The answer to the status request was not what it should be.
    Status(String),
}

impl fmt::Display for InstrumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Script(error) => error.fmt(f),
            Self::Display(reason) | Self::Status(reason) => f.write_str(reason),
            Self::NotSilent(level) => write!(
                f,
                "the audio output is not silent, the loudest sample is {level} of 32,768"
            ),
            Self::Levels(knob, at_end) => write!(
                f,
                "after the turn of knob {} to its end, these levels of tracks 1 to 4 are at their ends: {at_end:?}",
                knob + 1
            ),
            Self::Light(light) => write!(f, "the light is wrong: {light}"),
        }
    }
}

impl Error for InstrumentError {}

impl From<PrototypeError> for InstrumentError {
    fn from(error: PrototypeError) -> Self {
        Self::Script(error)
    }
}

/// What the image did in a script that it passed.
#[derive(Clone, Copy, Debug)]
pub struct InstrumentReport {
    loudest: u16,
    load: SeenLoad,
    stacks: [u32; 2],
}

impl fmt::Display for InstrumentReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let load = self.load;
        let [main, interrupts] = self.stacks;
        write!(
            f,
            "sets the display up and answers its keys, the loudest sample is {} of 32,768, and in the time of the emulator, which has no caches, no block is late and one takes {} thousandths of its length, the slowest {}, with {} pictures a second. It used {main} bytes of the main stack and {interrupts} of that of the interrupts",
            self.loudest, load.mean, load.slowest, load.pictures
        )
    }
}

/// Boots a firmware image, checks what the display gets, uses the controls, and checks
/// what the image shows and plays while the song runs.
///
/// An image that saves projects finds an unknown flash chip, because the song, which the script
/// plays, stays only without a store.
///
/// `log` is what the image writes to the log of the emulator. The emulator models the
/// time that instructions take only roughly, so the figures say little about the chip.
///
/// # Errors
///
/// Returns [`InstrumentError`] for the first thing that is wrong.
pub fn check_instrument(
    image: &[u8],
    output: Output,
    log: &'static [u8],
) -> Result<InstrumentReport, InstrumentError> {
    let mut board = power_on_firmware(image);
    if let Some(store) = &mut board.bus().store {
        store.keep_song();
    }
    let mut script = Script::new(board, log);
    let level = script.wait(1_500)?;
    expect(level == 0, "the start", level)?;
    script
        .board
        .bus()
        .panel
        .check_start(NOMINAL_MHZ)
        .map_err(InstrumentError::Display)?;
    script.expect_new_screen("the start")?;
    expect_lights(&mut script, 0, "a clip before the start")?;
    script.board.bus().take_load();
    let lights = look_at_lights(&mut script)?;

    script.tap(SCENE_KEY)?;
    expect_song(&mut script, output, "the song without a cable")?;
    match output {
        Output::Audible => expect_no_test_lights(&lights)?,
        Output::Silent => expect_test_lights(&lights)?,
    }
    script.board.bus().soc.usb_plug();
    expect_song(&mut script, output, "the song with a cable")?;
    for screen_key in [MIXER_KEY, OVERVIEW_KEY] {
        script.tap(screen_key)?;
        script.expect_new_screen("a screen key")?;
    }
    script.key(CLIP_KEYS[0], true)?;
    script.tap(EDIT)?;
    script.key(CLIP_KEYS[0], false)?;
    script.expect_new_screen("a held clip and EDIT")?;
    script.wait(2_000)?;
    script.tap(HOME)?;
    script.expect_new_screen("HOME")?;

    script.wait(1_000)?;
    let load = script.board.bus().take_load();
    let status = ask(&mut script)?;
    expect_in_time(&status, load)?;
    expect_measurement(&status, measures(image))?;
    let [.., found_at_start] = status.load.values;
    if found_at_start != 0 {
        return Err(InstrumentError::Status(format!(
            "expected no crash before the start, found {status:?}"
        )));
    }

    script.board.bus().soc.usb.cable = false;
    script.board.bus().host_reads.disconnect();
    expect_song(&mut script, output, "the song after the cable was pulled")?;
    script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = EMPTY_BATTERY;
    expect_song(&mut script, output, "the song with an empty battery")?;
    script.board.bus().soc.usb_plug();
    script.wait(1_000)?;
    let late_status = ask(&mut script)?;
    let late_load = script.board.bus().take_load();
    expect_in_time(&late_status, late_load)?;
    if late_status.battery.map(u16::from) != [EMPTY_BATTERY >> 7, EMPTY_BATTERY & 0x7f] {
        return Err(InstrumentError::Status(format!(
            "expected the battery count {EMPTY_BATTERY}, found {late_status:?}"
        )));
    }

    use_headphones(&mut script, output)?;

    script.board.bus().soc.periph.adc_value[MASTER_CHANNEL] = MASTER_AT_END;
    for (number, knob) in LEVEL_KNOBS.into_iter().enumerate() {
        script.turn(knob, 127)?;
        let at_end = levels_at_end(&mut script);
        if at_end != [0, 1, 2, 3].map(|track| track <= number) {
            return Err(InstrumentError::Levels(number, at_end));
        }
    }
    let level = script.wait(6_000)?;
    match output {
        Output::Audible => expect(
            (LOUDEST_PART..=HIGHEST).contains(&level),
            "the song with every level at its end",
            level,
        )?,
        Output::Silent => expect_silence(level)?,
    }

    script.board.bus().soc.periph.adc_value[MASTER_CHANNEL] = 0;
    script.wait(500)?;
    let step = "the song with MASTER at 0";
    let level = script.listen(500, step)?.loudest();
    expect(level <= SILENCE, step, level)?;

    let samples = &script.board.soc().periph.audio;
    let sizes = samples.iter().map(|sample| sample.unsigned_abs());
    let loudest = sizes.max().unwrap_or_default();
    match output {
        Output::Audible => expect(loudest <= HIGHEST, "the whole song", loudest)?,
        Output::Silent => expect_silence(loudest)?,
    }
    Ok(InstrumentReport {
        loudest,
        load,
        stacks: script.board.used_stacks(),
    })
}

/// Returns which tracks have their level at its end on the overview.
fn levels_at_end(script: &mut Script) -> [bool; 4] {
    let display = &script.board.soc().lcd.fb;
    LEVELS.map(|(x, y)| {
        let pixel = |column: usize| display.get(y * DISPLAY_WIDTH + x + column);
        pixel(FILLED).is_some() && pixel(FILLED) == pixel(FILLED_AT_END)
    })
}

const fn expect_silence(loudest: u16) -> Result<(), InstrumentError> {
    if loudest == 0 {
        Ok(())
    } else {
        Err(InstrumentError::NotSilent(loudest))
    }
}

/// Puts a plug into the headphone jack, whose switch bounces, and pulls it out again. Checks by
/// its sound that the output is stereo only while the plug is in and has settled. A silent build
/// only has to stay silent with a plug, because nobody can hear its output change.
fn use_headphones(script: &mut Script, output: Output) -> Result<(), InstrumentError> {
    if output == Output::Silent {
        script.board.bus().jack = Jack::Plugged;
        script.wait(SETTLED_MILLIS)?;
        return expect_song(script, output, "the silence in headphones");
    }
    let step = "the song while the switch of the jack bounces";
    for _ in 0..BOUNCES {
        for jack in [Jack::Plugged, Jack::Empty] {
            script.board.bus().jack = jack;
            script.listen(BOUNCE_MILLIS, step)?.expect_mono(step)?;
        }
    }
    script.board.bus().jack = Jack::Plugged;
    let step = "the song before the switch of the jack has settled";
    script.listen(UNSETTLED_MILLIS, step)?.expect_mono(step)?;
    script.wait(SETTLED_MILLIS - UNSETTLED_MILLIS)?;
    let step = "the song in headphones";
    let heard = script.listen(3_000, step)?;
    expect(heard.loudest() <= HIGHEST, step, heard.loudest())?;
    heard.expect_stereo(step)?;
    heard.expect_song(LOUD, step)?;
    script.board.bus().jack = Jack::Empty;
    script.wait(UNPLUGGED_MILLIS)?;
    expect_song(script, output, "the song after the headphones")
}

/// Listens for a while.
fn expect_song(
    script: &mut Script,
    output: Output,
    step: &'static str,
) -> Result<(), InstrumentError> {
    let heard = script.listen(3_000, step)?;
    let level = heard.loudest();
    match output {
        Output::Audible => {
            expect(level <= HIGHEST, step, level)?;
            heard.expect_mono(step)?;
            Ok(heard.expect_song(LOUD, step)?)
        }
        Output::Silent => expect_silence(level),
    }
}

fn expect_in_time(status: &StatusAnswer, load: SeenLoad) -> Result<(), InstrumentError> {
    if load.late > 0 || load.pictures < 5 || !status.load.has_display {
        return Err(InstrumentError::Status(format!(
            "expected a display with pictures and no late block, found {load:?} and {status:?}"
        )));
    }
    let [_, _, faults, _] = status.load.values;
    if faults != 0 {
        return Err(InstrumentError::Status(format!(
            "the instrument lacks a part of its song or has refused a setting, found {status:?}"
        )));
    }
    Ok(())
}

/// Returns whether an image says that it measures how busy it is.
fn measures(image: &[u8]) -> bool {
    ["load-report", "recovery-test"].map(|feature| names_feature(image, feature)) != [false; 2]
}

/// Checks that an image reports what only a measurement knows if it says so, and never
/// otherwise.
fn expect_measurement(status: &StatusAnswer, is_expected: bool) -> Result<(), InstrumentError> {
    let load = status.load;
    let [input, drawing, ..] = load.values;
    let times = [
        u32::from(load.mean),
        u32::from(load.slowest),
        u32::from(load.pictures),
        load.blocks,
        input,
        drawing,
    ];
    if is_expected && times.iter().all(|time| *time > 0) || !is_expected && times == [0; 6] {
        Ok(())
    } else {
        let build = if is_expected {
            "a build that measures its load"
        } else {
            "a build that measures nothing"
        };
        Err(InstrumentError::Status(format!(
            "expected the status of {build}, found {status:?}"
        )))
    }
}

/// Checks that the light of a clip is on, and that of ARP is off.
fn expect_lights(
    script: &mut Script,
    clip: usize,
    name: &'static str,
) -> Result<(), InstrumentError> {
    script.board.bus().soc.periph.led_take();
    script.wait(100)?;
    let lit = script.board.bus().soc.periph.led_take();
    if lit[usize::from(CLIP_KEYS[clip])] > 0.0 && lit[usize::from(ARP)] == 0.0 {
        Ok(())
    } else {
        Err(InstrumentError::Light(name))
    }
}

/// Returns the brightness of every light at one time after another, as a part of that of a
/// light that is on all the time.
fn look_at_lights(script: &mut Script) -> Result<Vec<[f32; 41]>, InstrumentError> {
    let mut looks = Vec::new();
    script.board.bus().soc.periph.led_take();
    for _ in 0..LOOKS {
        script.wait(LOOK)?;
        let lit = script.board.bus().soc.periph.led_take();
        let full = lit[usize::from(CLIP_KEYS[0])];
        looks.push(lit.map(|light| light / full));
    }
    Ok(looks)
}

/// Checks the lights that the interface shows on the overview: those of FX and ENV have their
/// full brightness, those of LFO and GLO go on and off, and the others are dark.
fn expect_no_test_lights(looks: &[[f32; 41]]) -> Result<(), InstrumentError> {
    let mut buttons = [PULSING, BLINKING]
        .into_iter()
        .chain(STEADY_LIGHTS.map(|(button, _)| button));
    let is_right = |button: u8| {
        let wanted = if [FX, ENV].contains(&button) {
            1.0
        } else {
            0.0
        };
        let mut parts = looks.iter().map(|look| look[usize::from(button)]);
        if [LFO, GLO].contains(&button) {
            blinks(looks, button)
        } else {
            parts.all(|part| (part - wanted).abs() <= LOOK_ERROR)
        }
    };
    if buttons.all(is_right) {
        Ok(())
    } else {
        Err(InstrumentError::Light("a light of the test build"))
    }
}

/// Returns whether a light is on for 1.6 s of every 2 s.
fn blinks(looks: &[[f32; 41]], button: u8) -> bool {
    let light = || {
        let looks = looks.iter().take(BLINK_LOOKS);
        looks.map(|look| look[usize::from(button)])
    };
    let dark = light().filter(|light| *light == 0.0).count();
    let lit = light().filter(|light| (light - 1.0).abs() <= LOOK_ERROR);
    DARK_LOOKS.contains(&dark) && dark + lit.count() + CHANGING_LOOKS >= BLINK_LOOKS
}

/// Checks that the test build shows two whole pulses, a slow blink, and the steady lights.
fn expect_test_lights(looks: &[[f32; 41]]) -> Result<(), InstrumentError> {
    let light = |button: u8| looks.iter().map(move |look| look[usize::from(button)]);
    let is_near = |found: f32, wanted: f32| (found - wanted).abs() <= LOOK_ERROR;

    let darkest = light(PULSING).fold(f32::INFINITY, f32::min);
    let brightest = light(PULSING).fold(0.0, f32::max);
    let halves: Vec<bool> = light(PULSING).map(|light| light > 0.6).collect();
    let changes = zip(&halves, halves.iter().skip(1)).filter(|(a, b)| a != b);
    if !is_near(darkest, 0.25) || !is_near(brightest, 1.0) || !CROSSINGS.contains(&changes.count())
    {
        return Err(InstrumentError::Light("the pulse"));
    }

    if !blinks(looks, BLINKING) {
        return Err(InstrumentError::Light("the blink"));
    }

    for (button, part) in STEADY_LIGHTS {
        if !light(button).all(|light| is_near(light, part)) {
            return Err(InstrumentError::Light("a steady dim light"));
        }
    }
    Ok(())
}

fn ask(script: &mut Script) -> Result<StatusAnswer, InstrumentError> {
    script.request_status();
    script.wait(50)?;
    script.take_status().map_err(InstrumentError::Status)
}
