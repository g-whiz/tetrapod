use core::{error::Error, fmt};

use fm1_soc::periph::Action;

use crate::{
    board::{Board, Stop},
    machine::{describe_log, power_on},
    unit::{STATUS, StatusAnswer, read_only_status},
};

/// The channel of the ADC that measures the battery, and a count of an empty one.
const BATTERY_CHANNEL: usize = 3;
const EMPTY_BATTERY: u16 = 500;

const LOG: &[u8] = b"vave-prototype: started\n";
const INSTRUCTIONS_PER_STEP: u32 = 20_000;
pub(crate) const PIXELS: usize = 240 * 240;
/// Fewer than the frames that the output plays in a millisecond.
const FRAMES_PER_MILLI: u32 = 44;
/// The frames of a block of audio.
const GAP_FRAMES: usize = 128;

/// The numbers of the controls in the emulator.
pub(crate) const EDIT: u8 = 6;
pub(crate) const HOME: u8 = 8;
pub(crate) const PLAY: u8 = 12;
pub(crate) const FIRST_KEY: u8 = 14;
pub(crate) const CLIP_KEYS: [u8; 3] = [FIRST_KEY, FIRST_KEY + 2, FIRST_KEY + 14];
pub(crate) const OVERVIEW_KEY: u8 = FIRST_KEY + 1;
pub(crate) const MIXER_KEY: u8 = FIRST_KEY + 3;
pub(crate) const SCENE_KEY: u8 = FIRST_KEY + 15;
pub(crate) const OCTAVE_UP: u8 = 1;
pub(crate) const FX: u8 = 2;
pub(crate) const SEL: u8 = 3;
pub(crate) const ENV: u8 = 4;
pub(crate) const LFO: u8 = 5;
pub(crate) const GLO: u8 = 7;
const SEQ: u8 = 11;
pub(crate) const REC: u8 = 13;
/// The buttons that work on the overview of a song that is stopped and saved, without PLAY. The
/// green light of PLAY is on then, and the emulator shows only its other light.
const LIT_BUTTONS: [u8; 8] = [FX, ENV, LFO, EDIT, GLO, HOME, SEQ, REC];
/// Longer than the 400 ms for which a pulse is dark.
const LIGHTS_MILLIS: u64 = 1_000;
pub(crate) const SELECT: u8 = 0;
pub(crate) const ALGORITHM: u8 = 1;
const PRESETS: u8 = 6;

/// The matrix lights each of its 11 columns in turn, so a lit LED is on for about 9 % of the
/// time, and this part of it tells a lit one from a dark one.
pub(crate) const LIT: f32 = 0.03;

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
    /// The audio output gave fewer frames than its rate asks for.
    MissingAudio(&'static str, usize),
    /// The audio output was silent for as long as a block in the middle of the song.
    Gap(&'static str),
    /// The two channels differ by up to this, although both should play their sum.
    Different(&'static str, u16),
    /// The two channels never differ, although each should play its own sound.
    Same(&'static str),
}

impl fmt::Display for PrototypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fault(reason) => write!(f, "the run ended early: {reason}"),
            Self::Log(log) => write!(f, "expected only the line of the start, {log}"),
            Self::SameScreen(step) => write!(f, "the screen stays the same after: {step}"),
            Self::Lights(lit) => write!(f, "the lit buttons on the overview are {lit:?}"),
            Self::Level(step, level) => write!(f, "the loudest sample is {level} in: {step}"),
            Self::MissingAudio(step, frames) => {
                write!(f, "the audio output gave only {frames} frames in: {step}")
            }
            Self::Gap(step) => write!(f, "a block without sound in: {step}"),
            Self::Different(step, difference) => {
                write!(f, "the channels differ by up to {difference} in: {step}")
            }
            Self::Same(step) => write!(f, "both channels play the same in: {step}"),
        }
    }
}

impl Error for PrototypeError {}

/// What the audio output played in some time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Heard {
    frames: usize,
    /// The loudest sample of the left and of the right channel, of 32,768.
    channels: [u16; 2],
    /// The most frames in a row in which both channels were zero.
    gap: usize,
    /// The largest difference between the two channels of a frame.
    difference: u16,
}

impl Heard {
    /// Judges the samples of both channels, which take turns.
    pub(crate) fn of(samples: &[i16]) -> Self {
        let (frames, _) = samples.as_chunks::<2>();
        let mut heard = Self {
            frames: frames.len(),
            ..Self::default()
        };
        let mut zeros = 0;
        for frame in frames {
            for (loudest, sample) in heard.channels.iter_mut().zip(frame) {
                *loudest = sample.unsigned_abs().max(*loudest);
            }
            heard.difference = frame[0].abs_diff(frame[1]).max(heard.difference);
            zeros = if *frame == [0; 2] { zeros + 1 } else { 0 };
            heard.gap = heard.gap.max(zeros);
        }
        heard
    }

    /// Returns the loudest sample of both channels.
    pub(crate) fn loudest(self) -> u16 {
        self.channels[0].max(self.channels[1])
    }

    /// Checks that both channels play the same.
    pub(crate) fn expect_mono(self, step: &'static str) -> Result<(), PrototypeError> {
        if self.difference == 0 {
            Ok(())
        } else {
            Err(PrototypeError::Different(step, self.difference))
        }
    }

    /// Checks that the channels differ.
    pub(crate) fn expect_stereo(self, step: &'static str) -> Result<(), PrototypeError> {
        if self.difference == 0 {
            Err(PrototypeError::Same(step))
        } else {
            Ok(())
        }
    }

    /// Checks that each channel plays with at least `least`, and without a gap.
    pub(crate) fn expect_song(self, least: u16, step: &'static str) -> Result<(), PrototypeError> {
        for loudest in self.channels {
            expect(loudest >= least, step, loudest)?;
        }
        if self.gap < GAP_FRAMES {
            Ok(())
        } else {
            Err(PrototypeError::Gap(step))
        }
    }
}

/// A board on which a script uses the controls.
pub(crate) struct Script {
    pub(crate) board: Board,
    screen: Vec<u16>,
    /// The log of an image that does everything right.
    log: &'static [u8],
}

impl Script {
    pub(crate) const fn new(board: Board, log: &'static [u8]) -> Self {
        Self {
            board,
            screen: Vec::new(),
            log,
        }
    }

    /// Asks for the status. The answer needs some time.
    pub(crate) fn request_status(&mut self) {
        let usb = &mut self.board.bus().soc.usb;
        usb.midi_take();
        usb.midi_send(&STATUS);
    }

    /// Returns the answer to the last request, which has to be the only message since then.
    pub(crate) fn take_status(&mut self) -> Result<StatusAnswer, String> {
        read_only_status(&self.board.bus().soc.usb.midi_take())
    }

    /// Asks for the status and runs until the answer has come, which is soon.
    pub(crate) fn next_status(&mut self) -> Result<StatusAnswer, PrototypeError> {
        const LONGEST_MILLIS: u32 = 200;
        self.request_status();
        for _ in 0..LONGEST_MILLIS {
            self.wait(1)?;
            let messages = self.board.bus().soc.usb.midi_take();
            if !messages.is_empty() {
                return read_only_status(&messages).map_err(PrototypeError::Fault);
            }
        }
        let silence = "the image does not answer a request".to_owned();
        Err(PrototypeError::Fault(silence))
    }

    /// Runs for this many milliseconds and returns the loudest sample.
    pub(crate) fn wait(&mut self, millis: u64) -> Result<u16, PrototypeError> {
        let first = self.board.soc().periph.audio.len();
        let end = self.board.soc().periph.ms() + millis;
        while self.board.soc().periph.ms() < end {
            match self.board.run(INSTRUCTIONS_PER_STEP) {
                Ok(Stop::Budget | Stop::Waited) => {}
                Ok(Stop::CoreReset { .. } | Stop::ResetDue) => {
                    return Err(PrototypeError::Fault("the image reset the chip".to_owned()));
                }
                Err(reason) => return Err(PrototypeError::Fault(reason)),
            }
        }
        let soc = self.board.soc();
        if !is_log(&soc.console, self.log) {
            return Err(PrototypeError::Log(describe_log(&soc.console)));
        }
        let samples = soc.periph.audio.get(first..).unwrap_or_default();
        let sizes = samples.iter().map(|sample| sample.unsigned_abs());
        Ok(sizes.max().unwrap_or_default())
    }

    /// Runs for this many milliseconds and returns what was heard.
    pub(crate) fn listen(
        &mut self,
        millis: u64,
        step: &'static str,
    ) -> Result<Heard, PrototypeError> {
        let first = self.board.soc().periph.audio.len();
        self.wait(millis)?;
        let samples = &self.board.soc().periph.audio;
        let heard = Heard::of(samples.get(first..).unwrap_or_default());
        let least = millis * u64::from(FRAMES_PER_MILLI) * 9 / 10;
        if usize::try_from(least).is_ok_and(|least| heard.frames >= least) {
            Ok(heard)
        } else {
            Err(PrototypeError::MissingAudio(step, heard.frames))
        }
    }

    pub(crate) fn key(&mut self, id: u8, down: bool) -> Result<(), PrototypeError> {
        let key = Action::Key { id, down };
        self.board.bus().soc.periph.apply(&key);
        self.wait(40).map(|_| ())
    }

    pub(crate) fn tap(&mut self, id: u8) -> Result<(), PrototypeError> {
        self.key(id, true)?;
        self.key(id, false)
    }

    /// Checks which of the 14 buttons are lit on the overview.
    fn expect_lights(&mut self) -> Result<(), PrototypeError> {
        self.board.bus().soc.periph.led_take();
        self.wait(LIGHTS_MILLIS)?;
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

    pub(crate) fn turn(&mut self, enc: u8, clicks: i32) -> Result<(), PrototypeError> {
        self.board
            .bus()
            .soc
            .periph
            .apply(&Action::Enc { enc, clicks });
        self.wait(200).map(|_| ())
    }

    /// Checks that `step` has changed at least a tenth of the display.
    pub(crate) fn expect_new_screen(&mut self, step: &'static str) -> Result<(), PrototypeError> {
        self.expect_changed(PIXELS / 10, step)
    }

    /// Checks that `step` has changed something on the display.
    pub(crate) fn expect_new_value(&mut self, step: &'static str) -> Result<(), PrototypeError> {
        self.expect_changed(0, step)
    }

    fn expect_changed(&mut self, least: usize, step: &'static str) -> Result<(), PrototypeError> {
        self.wait(200)?;
        let shown = self.board.soc().lcd.fb.iter().copied();
        let new: Vec<u16> = shown.collect();
        let changed = new.iter().zip(&self.screen).filter(|(new, old)| new != old);
        let is_new = self.screen.len() != new.len() || changed.count() > least;
        self.screen = new;
        if is_new {
            Ok(())
        } else {
            Err(PrototypeError::SameScreen(step))
        }
    }
}

/// Returns whether the log holds only `expected`, apart from the zeros that fill its last
/// word.
fn is_log(log: &[u8], expected: &[u8]) -> bool {
    log.strip_prefix(expected)
        .is_some_and(|rest| rest.iter().all(|byte| *byte == 0))
}

pub(crate) fn expect(is_right: bool, step: &'static str, level: u16) -> Result<(), PrototypeError> {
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
    let mut script = Script::new(power_on(image), LOG);
    let level = script.wait(5_000)?;
    expect(level <= SILENCE, "the start", level)?;
    script.expect_new_screen("the start")?;
    script.tap(PLAY)?;
    script.expect_new_screen("a key on the first screen")?;
    script.expect_lights()?;

    script.key(GLO, true)?;
    script.tap(EDIT)?;
    script.key(GLO, false)?;
    script.expect_new_screen("GLO and EDIT")?;
    let battery = &mut script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL];
    let full = core::mem::replace(battery, EMPTY_BATTERY);
    script.wait(4_000)?;
    script.expect_new_value("an empty battery")?;
    script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = full;
    script.tap(HOME)?;
    script.expect_new_screen("HOME from the settings")?;

    script.tap(CLIP_KEYS[0])?;
    let heard = script.listen(1_500, "a clip of drums")?;
    expect(heard.loudest() >= LOUD, "a clip of drums", heard.loudest())?;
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
        script.turn(PRESETS, 1)?;
        let step = "the whole song";
        let heard = script.listen(3_000, step)?;
        heard.expect_song(LOUD, step)?;
        heard.expect_stereo(step)?;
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
    let step = "the time after the stop";
    let level = script.listen(500, step)?.loudest();
    expect(level <= SILENCE, step, level)
}

#[cfg(test)]
mod tests {
    use super::{GAP_FRAMES, Heard, PrototypeError};

    fn song() -> Vec<i16> {
        [900, -1_000].repeat(1_000)
    }

    #[test]
    fn a_song_in_both_channels_is_accepted() {
        let heard = Heard::of(&song());
        assert_eq!(heard.loudest(), 1_000);
        assert_eq!(heard.expect_song(900, "a song"), Ok(()));
    }

    #[test]
    fn a_dead_channel_is_noticed() {
        for channel in 0..2 {
            let mut samples = song();
            samples
                .iter_mut()
                .skip(channel)
                .step_by(2)
                .for_each(|sample| *sample = 0);
            let result = Heard::of(&samples).expect_song(900, "a song");
            assert_eq!(result, Err(PrototypeError::Level("a song", 0)));
        }
    }

    #[test]
    fn mono_and_stereo_are_told_apart() {
        let stereo = Heard::of(&song());
        assert_eq!(
            stereo.expect_mono("a song"),
            Err(PrototypeError::Different("a song", 1_900))
        );
        assert_eq!(stereo.expect_stereo("a song"), Ok(()));
        let mono = Heard::of(&[900, 900, -7, -7]);
        assert_eq!(mono.expect_mono("a song"), Ok(()));
        assert_eq!(
            mono.expect_stereo("a song"),
            Err(PrototypeError::Same("a song"))
        );
    }

    #[test]
    fn a_block_without_sound_is_noticed() {
        let mut samples = song();
        samples[200..200 + 2 * GAP_FRAMES].fill(0);
        let result = Heard::of(&samples).expect_song(900, "a song");
        assert_eq!(result, Err(PrototypeError::Gap("a song")));
    }
}
