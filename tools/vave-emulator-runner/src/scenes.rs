//! The scenes of the demo song in the time that the chip needs by a model.

use core::fmt;
use std::thread;

use fm1_soc::periph::Action;

use crate::{
    chip_model::{ChipModel, ChipTime},
    display_watch::DisplayWatch,
    load_watch::SeenLoad,
    machine::power_on_firmware,
    prototype::{EDIT, ENV, FIRST_KEY, FX, HOME, Heard, REC, SELECT, Script},
    scene_setup::{EQUALIZER_SLOT, LAST_SLOT, MACRO_TRACK, SceneSetup, VALUE_KNOBS, prepare},
    song_times::Executed,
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
/// The time in which the sounds of a scene come in, apart from [`WARM_MILLIS`].
const LAUNCH_MILLIS: u64 = 1_600;
/// The tempo of the demo song, in hundredths of a quarter note per minute.
const TEMPO: u64 = 16_500;
/// The units of the clock of the image in a pulse, and those in a frame for each hundredth of a
/// quarter note per minute.
const UNITS_PER_PULSE: u64 = 4_687_500;
const UNITS_PER_TEMPO_STEP: u64 = 17;
const BLOCK_FRAMES: u64 = 256;
const UNITS_PER_BLOCK: u64 = BLOCK_FRAMES * UNITS_PER_TEMPO_STEP * TEMPO;
/// Three bars of the demo song.
///
/// The block in which the notes of a bar begin takes the most time, and more so the earlier in
/// this block they begin. A bar lasts 250 blocks and two thirds of one, so each third bar can
/// begin with a block, and this block is then the slowest of all.
const SLOWEST_BAR_UNITS: u64 = 3 * 4 * 960 * UNITS_PER_PULSE;
const SLOWEST_BAR_MICROS: u64 = 3 * 4 * 60 * 100 * 1_000_000 / TEMPO;
/// The clock goes on in part of a pulse when a song starts. The third bar begins with a block only
/// if this part is at most what three bars last longer than whole blocks. Otherwise, the bar
/// begins at the end of the block before, and two blocks share the time.
const LARGEST_REST_UNITS: u64 = SLOWEST_BAR_UNITS % UNITS_PER_BLOCK;
/// About the time from the press of a key to the start of its scene.
const START_OF_SCENE_MILLIS: u64 = 7;
/// The time after the start of a block at which a key goes down. The scanner and the main loop need
/// up to 6 ms for a key, so every press from about 3 ms after the start of a block to 1 ms after
/// the next one starts its scene in the same block. This lies in the middle.
const PRESS_IN_BLOCK_MILLIS: u64 = 5;
/// The time before the slowest bar at which the looks begin.
const BEFORE_BAR_MILLIS: u64 = 200;
/// The time before the slowest bar at which the knobs begin to turn, with the time until the load
/// is read.
const TURNS_BEFORE_BAR_MILLIS: u64 = 4 * TURN_MILLIS + ANSWER_MILLIS;
/// The time in which the simulated caches fill after a part that the model leaves out.
const WARM_MILLIS: u64 = 100;
/// The mean and the pictures are those of the last second, so each of these looks takes a bit
/// longer.
const LOOK_MILLIS: u64 = 1_050;
/// The time before the slowest bar at which the part with the macro begins, so that the bar comes
/// while the macro turns.
const MACRO_BEFORE_BAR_MILLIS: u64 = 700;
/// The 128 frames that a piece of work of the second processor stands for, at 44,100 frames in a
/// second and 240 emulated cycles in a microsecond.
const PIECE_CYCLES: u64 = 128 * 240_000_000 / 44_100;
/// The time after the last input until the load is read, in which its last block ends.
const ANSWER_MILLIS: u64 = 30;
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

/// How much of the demo song a check plays.
#[derive(Clone, Copy, Debug)]
pub struct SceneExtent {
    /// The scenes, by their numbers.
    scenes: &'static [usize],
    /// The looks at each scene without a turning knob.
    looks: usize,
    /// The turns of the value knobs on each screen.
    turns: usize,
    /// Whether the knobs turn on every screen, and a macro as well, or only on the first page of
    /// the drum kit.
    has_all_screens: bool,
}

const NUMBERS: &[usize] = &[1, 2, 3, 4];
/// Every scene, for as long as the figures need.
pub const ALL_SCENES: SceneExtent = SceneExtent {
    scenes: NUMBERS,
    looks: 3,
    turns: 50,
    has_all_screens: true,
};
/// The scene and the screen whose slowest block takes the most time of all with the costliest
/// setup, for as long as this block needs.
pub const SLOWEST_SCENE: SceneExtent = SceneExtent {
    scenes: &[2],
    looks: 1,
    turns: 8,
    has_all_screens: false,
};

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
    /// The time of the slowest block while knobs are turned on the page of a sound of the drum
    /// kit, in thousandths of its length.
    pub kit: u16,
    /// The same on the overview, if knobs turn there.
    pub overview: Option<u16>,
    /// The same on the page of each insert effect of the drum kit, if it has any.
    pub effects: Option<[u16; 3]>,
    /// The pictures in a second on the page of the equalizer of the drum kit, whose spectrum moves,
    /// if it has one.
    pub spectrum: Option<u8>,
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
    /// overview, if they are measured.
    pub further_pages: Option<[u64; 4]>,
}

impl fmt::Display for SceneLoad {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "scene {}: a block takes {} thousandths of its length, the slowest {}, with at least {} pictures a second, CPU0 waits for {} thousandths of the time, and CPU1 works for {}, its longest piece for {} of its length. The slowest block takes {} while knobs turn on a page of the drum kit. The water stands still for at most {} ms, while {} other strips from strip {} on are drawn, {} times for more than 60 ms, and the page of the drum kit is complete after {} ms",
            self.scene,
            self.mean,
            self.slowest,
            self.pictures,
            self.waiting,
            self.second,
            self.longest,
            self.kit,
            self.gap,
            self.gap_strips.1,
            self.gap_strips.0,
            self.gaps,
            self.page
        )?;
        if let Some(slowest) = self.overview {
            write!(
                f,
                ". The slowest block takes {slowest} while knobs turn on the overview"
            )?;
        }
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
        if let Some(pictures) = self.spectrum {
            write!(
                f,
                ". The page of the equalizer shows {pictures} pictures a second"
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
    /// The time in milliseconds at which the scene started.
    started: u64,
}

impl ChipScript {
    /// Starts the image and one scene of its song, and waits until all of its sounds play. Each
    /// third bar of the scene begins with a block.
    fn playing(image: &[u8], model: ChipModel, key: u8, setup: SceneSetup) -> Result<Self, String> {
        let mut board = power_on_firmware(image);
        if let Some(store) = &mut board.bus().store {
            store.keep_song();
        }
        let mut script = Script::new(board, b"");
        script.board.bus().soc.usb_plug();
        let started = script.wait(START_MILLIS);
        let prepared = started.and_then(|_| prepare(&mut script, setup));
        prepared.map_err(|error| error.to_string())?;
        script.board.bus().soc.lcd_timed = true;
        let mut playing = Self {
            display: DisplayWatch::new(script.board.soc()),
            time: ChipTime::new(model),
            started: 0,
            script,
        };
        playing.go_to_exact_block()?;
        playing.started = playing.script.board.soc().periph.ms() + START_OF_SCENE_MILLIS;
        for (is_down, millis) in [(true, PRESS_MILLIS), (false, LAUNCH_MILLIS)] {
            let key = Action::Key {
                id: key,
                down: is_down,
            };
            playing.script.board.bus().soc.periph.apply(&key);
            playing.pass(millis)?;
        }
        Ok(playing)
    }

    /// Lets the time pass without the model, which is much faster, where nothing is measured.
    fn pass(&mut self, millis: u64) -> Result<(), String> {
        let passed = self.script.wait(millis);
        passed.map(|_| ()).map_err(|error| error.to_string())
    }

    /// Runs until the time to press the key of a scene, so that each third bar of it begins with a
    /// block. The scene starts in the next block that the image renders.
    fn go_to_exact_block(&mut self) -> Result<(), String> {
        const MOST_BLOCKS: u32 = 200;
        for _ in 0..MOST_BLOCKS {
            self.go_to_next_block()?;
            self.pass(PRESS_IN_BLOCK_MILLIS)?;
            let blocks = u64::from(self.script.board.bus().take_load().blocks);
            if blocks * UNITS_PER_BLOCK % UNITS_PER_PULSE <= LARGEST_REST_UNITS {
                return Ok(());
            }
        }
        Err("no bar of the song can begin with a block".to_owned())
    }

    fn go_to_next_block(&mut self) -> Result<(), String> {
        const LONGEST_MILLIS: u32 = 100;
        let played = self.played_blocks();
        for _ in 0..LONGEST_MILLIS {
            self.pass(1)?;
            if self.played_blocks() != played {
                return Ok(());
            }
        }
        Err("the image stopped its output".to_owned())
    }

    fn played_blocks(&self) -> u64 {
        self.script.board.soc().periph.audio.len() as u64 / (2 * BLOCK_FRAMES)
    }

    /// Lets the time pass until `millis` before the next slowest bar begins.
    fn go_before_slowest_bar(&mut self, millis: u64) -> Result<(), String> {
        let now = self.script.board.soc().periph.ms() - self.started;
        self.pass(until_slowest_bar(now + WARM_MILLIS + millis))?;
        self.warm_up()
    }

    fn warm_up(&mut self) -> Result<(), String> {
        self.wait(WARM_MILLIS, |_| ())
    }

    /// Presses some buttons one after the other without the model.
    fn go_to(&mut self, buttons: &[u8]) -> Result<(), String> {
        for &id in buttons {
            for (down, millis) in [(true, PRESS_MILLIS), (false, PRESS_MILLIS + PAGE_MILLIS)] {
                let key = Action::Key { id, down };
                self.script.board.bus().soc.periph.apply(&key);
                self.pass(millis)?;
            }
        }
        Ok(())
    }

    /// Turns SELECT without the model.
    fn select(&mut self, clicks: i32) -> Result<(), String> {
        let turn = Action::Enc {
            enc: SELECT,
            clicks,
        };
        self.script.board.bus().soc.periph.apply(&turn);
        self.pass(PRESS_MILLIS)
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

    fn load(&mut self) -> Result<SeenLoad, String> {
        self.wait(ANSWER_MILLIS, |_| ())?;
        Ok(self.script.board.bus().take_load())
    }

    /// Turns the knobs one after the other on the present screen, and returns the slowest block.
    fn turn_knobs(&mut self, scene: usize, extent: SceneExtent) -> Result<u16, String> {
        self.go_before_slowest_bar(TURNS_BEFORE_BAR_MILLIS)?;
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

    fn load_while_turning(&mut self, scene: usize) -> Result<SeenLoad, String> {
        let load = self.load()?;
        if load.late > 0 {
            return Err(format!(
                "scene {scene} plays with late blocks while knobs turn, {load:?}"
            ));
        }
        Ok(load)
    }

    /// Arms the track with the macro on the overview, and turns the macro from one end to the
    /// other. Returns the slowest block and the fewest pictures in a second.
    fn turn_macro(&mut self, scene: usize) -> Result<(u16, u8), String> {
        self.select(MACRO_TRACK)?;
        self.go_to(&[REC])?;
        self.go_before_slowest_bar(MACRO_BEFORE_BAR_MILLIS)?;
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

    /// Returns the pictures in a second on the present page, whose spectrum moves with the sound.
    fn watch_spectrum(&mut self, scene: usize) -> Result<u8, String> {
        self.wait(LOOK_MILLIS, |_| ())?;
        let load = self.load()?;
        if load.late > 0 || load.pictures < LEAST_PICTURES {
            return Err(format!(
                "scene {scene} shows the spectrum of an equalizer too slowly or with late blocks, {load:?}"
            ));
        }
        Ok(load.pictures)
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
    /// each of its effects, and a macro of an armed track. Notes the slowest blocks, and how long
    /// the pages take to open.
    fn turn_all_knobs(
        &mut self,
        result: &mut SceneLoad,
        setup: SceneSetup,
        extent: SceneExtent,
    ) -> Result<(), String> {
        if extent.has_all_screens {
            result.overview = Some(self.turn_knobs(result.scene, extent)?);
        }
        result.page = self.open(ENV, result.scene, "a page of the drum kit")?;
        result.kit = self.turn_knobs(result.scene, extent)?;
        if !setup.has_effects() || !extent.has_all_screens {
            return Ok(());
        }
        self.go_to(&[HOME, FX])?;
        let (mut slowest, mut pages) = ([0; 3], [0; 4]);
        for (slot, (slowest, page)) in slowest.iter_mut().zip(&mut pages).enumerate() {
            self.select(if slot == 0 { -LAST_SLOT } else { 1 })?;
            self.warm_up()?;
            let name = format!("the page of effect {}", slot + 1);
            *page = self.open(EDIT, result.scene, &name)?;
            if slot == EQUALIZER_SLOT {
                result.spectrum = Some(self.watch_spectrum(result.scene)?);
            }
            *slowest = self.turn_knobs(result.scene, extent)?;
            self.go_to(&[HOME])?;
        }
        self.go_to(&[HOME])?;
        self.warm_up()?;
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
        self.go_before_slowest_bar(BEFORE_BAR_MILLIS)?;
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
            kit: 0,
            overview: None,
            effects: None,
            spectrum: None,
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

/// Returns the milliseconds from `millis` after the start of a scene to the next slowest bar.
const fn until_slowest_bar(millis: u64) -> u64 {
    let bars = (millis * 1_000).div_ceil(SLOWEST_BAR_MICROS);
    bars * SLOWEST_BAR_MICROS / 1_000 - millis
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
            script.warm_up()?;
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

#[cfg(test)]
mod tests {
    use super::{
        LARGEST_REST_UNITS, SLOWEST_BAR_MICROS, SLOWEST_BAR_UNITS, UNITS_PER_BLOCK,
        until_slowest_bar,
    };

    #[test]
    fn a_larger_rest_moves_the_slowest_bar_into_the_block_before() {
        let block_of_bar = |rest| (SLOWEST_BAR_UNITS - rest) / UNITS_PER_BLOCK;
        assert_eq!(block_of_bar(0), 752);
        assert_eq!(block_of_bar(LARGEST_REST_UNITS), 752);
        assert_eq!(block_of_bar(LARGEST_REST_UNITS + 1), 751);
    }

    #[test]
    fn a_measurement_waits_for_the_next_slowest_bar() {
        let bar = SLOWEST_BAR_MICROS / 1_000;
        assert_eq!(until_slowest_bar(0), 0);
        assert_eq!(until_slowest_bar(1), bar - 1);
        assert_eq!(until_slowest_bar(bar), 0);
        assert_eq!(
            until_slowest_bar(bar + 1),
            2 * SLOWEST_BAR_MICROS / 1_000 - bar - 1
        );
    }
}
