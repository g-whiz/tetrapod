//! The scenes of the demo song in the time that the chip needs by a model.

use core::fmt;
use std::thread;

use crate::{
    chip_model::{ChipModel, ChipTime},
    machine::power_on_firmware,
    prototype::{EDIT, FIRST_KEY, HOME, Heard, PrototypeError, Script},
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
/// The time in which the sounds of a scene come in.
const LAUNCH_MILLIS: u64 = 1_700;
/// The image counts its pictures in each second, so each of these looks takes a bit longer.
const LOOKS: usize = 3;
const LOOK_MILLIS: u64 = 1_050;
/// The 128 frames that a piece of work of the second processor stands for, at 44,100 frames in a
/// second and 240 emulated cycles in a microsecond.
const PIECE_CYCLES: u64 = 128 * 240_000_000 / 44_100;
/// The time for the answer to a status request.
const ANSWER_MILLIS: u64 = 30;
/// The parts of a recording. The first one only fills the simulated cache.
const RECORDED_MILLIS: [u64; 2] = [100, 700];
/// Fewer pictures in a second look like a display that stands still.
const LEAST_PICTURES: u8 = 15;
/// The loudest sample of a scene is at least this, of 32,768.
const LEAST_LEVEL: u16 = 500;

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
}

impl fmt::Display for SceneLoad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "scene {}: a block takes {} thousandths of its length, the slowest {}, with at least {} pictures a second, CPU0 waits for {} thousandths of the time, and CPU1 works for {}, its longest piece for {} of its length",
            self.scene,
            self.mean,
            self.slowest,
            self.pictures,
            self.waiting,
            self.second,
            self.longest
        )
    }
}

/// A script whose time passes as on the chip.
struct ChipScript {
    script: Script,
    time: ChipTime,
}

impl ChipScript {
    /// Starts the image and one scene of its song, and waits until all of its sounds play. Runs
    /// `prepare` before the scene, in a time of its own.
    fn playing(
        image: &[u8],
        model: ChipModel,
        key: u8,
        prepare: impl FnOnce(&mut Script) -> Result<(), PrototypeError>,
    ) -> Result<Self, String> {
        let mut script = Script::new(power_on_firmware(image), b"");
        script.board.bus().soc.usb_plug();
        let started = script.wait(START_MILLIS);
        let prepared = started.and_then(|_| prepare(&mut script));
        prepared.map_err(|error| error.to_string())?;
        let time = ChipTime::new(model);
        let mut playing = Self { script, time };
        for (is_down, millis) in [(true, PRESS_MILLIS), (false, LAUNCH_MILLIS)] {
            let key = fm1_soc::periph::Action::Key {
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
        while self.script.board.soc().periph.ms() < end {
            self.script.board.step_in_time(&mut self.time)?;
            each(&self.script);
        }
        Ok(())
    }

    fn load(&mut self) -> Result<Load, String> {
        self.script.request_status();
        self.wait(ANSWER_MILLIS, |_| ())?;
        Ok(self.script.take_status()?.load)
    }

    fn measure(&mut self, scene: usize) -> Result<SceneLoad, String> {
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
        };
        self.time.take_work();
        for _ in 0..LOOKS {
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
        } else {
            Ok(result)
        }
    }

    /// Returns the lines of code that run in this time, after the mark of a part. Those of both
    /// processors stand in the order in which they come to them, because they share the cache.
    fn record(&mut self, millis: u64) -> Result<Vec<u32>, String> {
        let mut words = vec![u32::MAX];
        let mut last = [None; 2];
        self.wait(millis, |script| {
            let first = script.board.last_step().map(|(address, is_interrupted)| {
                (address / 64) | (u32::from(is_interrupted) << 31)
            });
            let second = script.board.second_place().map(|address| address / 64);
            for (last, word) in last.iter_mut().zip([first, second]) {
                if word.is_some() && *last != word {
                    *last = word;
                    words.extend(word);
                }
            }
        })?;
        Ok(words)
    }
}

/// Runs `of` on each scene, each on a board of its own and all at the same time.
fn for_each_scene<T: Send>(
    of: impl Fn(usize, u8) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    let of = &of;
    thread::scope(|scope| {
        let threads: Vec<_> = (1..)
            .zip(SCENE_KEYS)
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

/// Plays each scene of the demo song in the time that the chip needs by a model, and checks that
/// it sounds, that no block comes too late, and that the screen shows enough pictures.
///
/// # Errors
///
/// Returns a description of the first scene that fails.
pub fn check_scenes(image: &[u8], model: ChipModel) -> Result<Vec<SceneLoad>, String> {
    for_each_scene(|scene, key| ChipScript::playing(image, model, key, |_| Ok(()))?.measure(scene))
}

/// Does what [`check_scenes`] does after assigning modulators on the drums and both
/// synthesizers, with one of each kind on each track. The sampler has no value for them.
///
/// # Errors
///
/// Returns a description of the first scene that fails.
pub fn check_modulated_scenes(image: &[u8], model: ChipModel) -> Result<Vec<SceneLoad>, String> {
    for_each_scene(|scene, key| {
        ChipScript::playing(image, model, key, assign_modulators)?.measure(scene)
    })
}

/// Lets each modulator of three tracks move the value of another knob, and chooses a kind for
/// each.
fn assign_modulators(script: &mut Script) -> Result<(), PrototypeError> {
    const LFO: u8 = 5;
    const SELECT: u8 = 0;
    const ALGORITHM: u8 = 2;
    const FIRST_VALUE: u8 = 3;
    for (distance, opens_page) in [(0, true), (2, false), (1, false)] {
        script.turn(SELECT, distance)?;
        script.tap(EDIT)?;
        if opens_page {
            script.tap(EDIT)?;
        }
        script.key(LFO, true)?;
        for knob in 0..4 {
            script.turn(ALGORITHM, i32::from(knob > 0))?;
            script.turn(FIRST_VALUE + knob, 25)?;
        }
        script.expect_new_screen("LFO and the knobs")?;
        script.tap(EDIT)?;
        script.key(LFO, false)?;
        script.expect_new_screen("LFO and EDIT")?;
        script.turn(SELECT, -3)?;
        for kind in 1..4 {
            script.turn(SELECT, 1)?;
            script.turn(ALGORITHM, kind)?;
        }
        script.tap(HOME)?;
        script.tap(HOME)?;
        script.expect_new_screen("HOME from the modulators")?;
    }
    Ok(())
}

/// Returns the lines of code that an image runs while each scene of its song plays, in the time
/// that the chip needs by a model.
///
/// The words are those of [`record_songs`](crate::record_songs), except that a word of all ones
/// stands before each scene and at the end. All scenes come twice, and the first time is short.
///
/// # Errors
///
/// Returns a description of an instruction whose cost no source gives, or of a fault.
pub fn record_scenes(image: &[u8], model: ChipModel) -> Result<Vec<u32>, String> {
    let scenes = for_each_scene(|_, key| {
        let mut script = ChipScript::playing(image, model, key, |_| Ok(()))?;
        let [first, second] = RECORDED_MILLIS;
        Ok([script.record(first)?, script.record(second)?])
    })?;
    let rounds = [0, 1].map(|round| scenes.iter().flat_map(move |scene| &scene[round]));
    let words = rounds.into_iter().flatten().copied();
    Ok(words.chain([u32::MAX]).collect())
}
