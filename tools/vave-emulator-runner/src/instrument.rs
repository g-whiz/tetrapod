use core::{error::Error, fmt};

use crate::{
    machine::{NOMINAL_MHZ, power_on},
    prototype::{
        CLIP_KEYS, EDIT, HOME, MIXER_KEY, OVERVIEW_KEY, PrototypeError, SCENE_KEY, Script,
    },
    unit::{BATTERY_CHANNEL, StatusAnswer, read_status},
};

const MASTER_CHANNEL: usize = 4;
const STATUS: [u8; 6] = [0xf0, 0x7d, 0x56, 0x42, 0x03, 0xf7];
/// The loudest sample of the song is at least this, of 32,768.
const LOUD: u16 = 700;
/// A quarter of full scale, which no sample may exceed.
const HIGHEST: u16 = 8_192;
/// Half of the highest sample. The loudest part of the script exceeds it, so an image that
/// halves its samples in place of quartering them exceeds the highest one.
const LOUDEST_PART: u16 = HIGHEST / 2 + 1;
/// The numbers of knobs 1 to 4 in the emulator, which set the levels of the tracks.
const LEVEL_KNOBS: [u8; 4] = [3, 4, 5, 6];
const MASTER_AT_END: u16 = 1_023;
/// The loudest sample that counts as silence, of 32,768.
const SILENCE: u16 = 2;

/// A count far below that of a battery that others call low, 557 to 565.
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
    status: StatusAnswer,
    stacks: [u32; 2],
}

impl fmt::Display for InstrumentReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let load = self.status.load;
        let [main, interrupts] = self.stacks;
        write!(
            f,
            "sets the display up, answers its keys, and plays in time, the loudest sample is {} of 32,768, and in the emulated time a block takes {} thousandths of its length, the slowest {}, with {} pictures a second. It used {main} bytes of the main stack and {interrupts} of that of the interrupts",
            self.loudest, load.mean, load.slowest, load.pictures
        )
    }
}

/// Boots a firmware image, checks what the display gets, uses the controls, and checks
/// what the image shows and plays while the song runs.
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
    let mut script = Script::new(power_on(image), log);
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

    script.tap(SCENE_KEY)?;
    expect_song(&mut script, output, "the song without a cable")?;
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

    let status = ask(&mut script)?;
    expect_in_time(&status)?;

    script.board.bus().soc.usb.cable = false;
    script.board.bus().host_reads.disconnect();
    expect_song(&mut script, output, "the song after the cable was pulled")?;
    script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = EMPTY_BATTERY;
    expect_song(&mut script, output, "the song with an empty battery")?;
    script.board.bus().soc.usb_plug();
    script.wait(1_000)?;
    let late_status = ask(&mut script)?;
    expect_in_time(&late_status)?;
    if late_status.battery != [3, 116] {
        return Err(InstrumentError::Status(format!(
            "expected the battery count {EMPTY_BATTERY}, found {late_status:?}"
        )));
    }

    script.board.bus().soc.periph.adc_value[MASTER_CHANNEL] = MASTER_AT_END;
    for knob in LEVEL_KNOBS {
        script.turn(knob, 127)?;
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
    let level = script.wait(500)?;
    expect(level <= SILENCE, "the song with MASTER at 0", level)?;

    let samples = &script.board.soc().periph.audio;
    let sizes = samples.iter().map(|sample| sample.unsigned_abs());
    let loudest = sizes.max().unwrap_or_default();
    match output {
        Output::Audible => expect(loudest <= HIGHEST, "the whole song", loudest)?,
        Output::Silent => expect_silence(loudest)?,
    }
    Ok(InstrumentReport {
        loudest,
        status,
        stacks: script.board.used_stacks(),
    })
}

const fn expect_silence(loudest: u16) -> Result<(), InstrumentError> {
    if loudest == 0 {
        Ok(())
    } else {
        Err(InstrumentError::NotSilent(loudest))
    }
}

/// Listens for a while.
fn expect_song(
    script: &mut Script,
    output: Output,
    step: &'static str,
) -> Result<(), InstrumentError> {
    let level = script.wait(3_000)?;
    match output {
        Output::Audible => Ok(expect((LOUD..=HIGHEST).contains(&level), step, level)?),
        Output::Silent => expect_silence(level),
    }
}

fn expect_in_time(status: &StatusAnswer) -> Result<(), InstrumentError> {
    if status.load.late > 0 || !status.load.has_display || status.load.pictures < 5 {
        return Err(InstrumentError::Status(format!(
            "expected a display with pictures and no late block, found {status:?}"
        )));
    }
    Ok(())
}

fn expect(is_right: bool, step: &'static str, level: u16) -> Result<(), PrototypeError> {
    if is_right {
        Ok(())
    } else {
        Err(PrototypeError::Level(step, level))
    }
}

/// Checks that the light of a clip is on, and that of EDIT is off.
fn expect_lights(
    script: &mut Script,
    clip: usize,
    name: &'static str,
) -> Result<(), InstrumentError> {
    script.board.bus().soc.periph.led_take();
    script.wait(100)?;
    let lit = script.board.bus().soc.periph.led_take();
    if lit[usize::from(CLIP_KEYS[clip])] > 0.0 && lit[usize::from(EDIT)] == 0.0 {
        Ok(())
    } else {
        Err(InstrumentError::Light(name))
    }
}

fn ask(script: &mut Script) -> Result<StatusAnswer, InstrumentError> {
    let usb = &mut script.board.bus().soc.usb;
    usb.midi_take();
    usb.midi_send(&STATUS);
    script.wait(50)?;
    let messages = script.board.bus().soc.usb.midi_take();
    let [message] = messages.as_slice() else {
        return Err(InstrumentError::Status(format!(
            "expected one status, found {messages:02x?}"
        )));
    };
    read_status(message).map_err(InstrumentError::Status)
}
