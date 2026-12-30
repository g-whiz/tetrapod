//! Saves projects with the firmware, as a user does at the panel.

use core::{iter, ops::Range};

use vave_hal::{
    Facts,
    simulated::{Extent, FlashPort, Variant},
    store_range::STORE,
};
use vave_project::{
    CATALOGUE, FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, ProjectFlash,
    ProjectSlot, SectorIndex, SlotContent, Store,
};

use vave_mod::Patch;

use crate::{
    block::{clock_ticks_at, with_clock_ticks},
    board::{Board, Stop},
    flash_sector::written_byte,
    instrument::LOUD,
    machine::NOMINAL_MHZ,
    prototype::{CLIP_KEYS, EDIT, FIRST_KEY, HOME, PLAY, SCENE_KEY, Script},
    store_board::{CYCLES_PER_MS, StoreBoard, Use, chip, size_of_image},
    unit::BATTERY_CHANNEL,
};

type Checked<T = ()> = Result<T, String>;

const SAVE: u8 = 9;
/// The white keys of two steps, which have no note in an empty project.
const STEPS: [u8; 2] = [FIRST_KEY, FIRST_KEY + 2];
/// The part of the time for which a lit light is on at least.
const LIT: f32 = 0.03;
const FULL_BATTERY: u16 = 620;
/// The highest count at which the firmware refuses a save.
const LOW_BATTERY: u16 = 564;
/// Longer than the start takes, with its pictures and its looks at the flash.
const START_MILLIS: u64 = 3_000;
/// Longer than a small project takes, with the pause before each operation.
const LONGEST_SAVE_MILLIS: u64 = 12_000;
const STEP_MILLIS: u64 = 20;
/// A chip that needs 14.5 ms for an erase and 2.2 ms for a page, as the one of the unit does.
const VARIANT: Variant = Variant::new(CYCLES_PER_MS * 29 / 2, CYCLES_PER_MS * 11 / 5);
/// The sector that a silent build has filled with a pattern.
const PATTERN: Range<usize> = 0xd_5000..0xd_6000;
const INSTRUCTIONS_PER_STEP: u32 = 20_000;

fn ensure(is_right: bool, reason: impl FnOnce() -> String) -> Checked {
    if is_right { Ok(()) } else { Err(reason()) }
}

/// The five places of a chip, which nothing can write.
struct Places<'a>(&'a [[u8; PLACE_BYTES]]);

impl ProjectFlash for Places<'_> {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let index = FlashPlace::all().position(|other| other == place);
        &self.0[index.unwrap_or_default()]
    }

    fn refresh(&mut self, _: FlashPlace) {}

    fn erase(&mut self, _: FlashPlace, _: SectorIndex) -> Result<(), FlashError> {
        Err(FlashError::Failed)
    }

    fn program(
        &mut self,
        _: FlashPlace,
        _: PageIndex,
        _: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        Err(FlashError::Failed)
    }
}

/// Returns the checksum of the project in the first slot of a chip, if there is one. Every check
/// of a load has to accept it.
fn first_project(memory: &[u8]) -> Checked<Option<u32>> {
    let [start, end] = [STORE.start, STORE.end].map(|end| usize::try_from(end).unwrap_or(0));
    let (places, _) = memory[start..end].as_chunks::<PLACE_BYTES>();
    let store = Store::scan(Places(places));
    let slot = ProjectSlot::new(0).map_err(|error| error.to_string())?;
    let state = store.slot(slot);
    if state.content() == SlotContent::Empty {
        return Ok(None);
    }
    let checked = store.check(slot, &CATALOGUE, &mut Patch::new());
    checked.map_err(|error| format!("the first project does not load: {error}"))?;
    Ok(state.checksum())
}

/// A unit with the firmware that saves projects.
struct Unit<'a> {
    image: &'a [u8],
    script: Script,
}

impl<'a> Unit<'a> {
    /// Switches a unit on whose store holds no project, but the pattern of a silent build.
    fn new(image: &'a [u8]) -> Checked<Self> {
        let mut memory = chip(image, size_of_image(image));
        for (offset, byte) in memory[PATTERN].iter_mut().enumerate() {
            *byte = written_byte(offset);
        }
        Self::start(image, FlashPort::new(VARIANT, Facts::fm1(0).status), memory)
    }

    /// Switches a unit on and lets it write once its first picture shows.
    fn start(image: &'a [u8], port: FlashPort, memory: Vec<u8>) -> Checked<Self> {
        let store = StoreBoard::new(Facts::fm1(0), Use::SavesProjects, port, memory);
        let mut board = Board::power_on_with_store(image, NOMINAL_MHZ, store);
        board.bus().expect_second_core();
        board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = FULL_BATTERY;
        let script = Script::new(board, b"");
        let mut unit = Self { image, script };
        unit.wait(START_MILLIS)?;
        ensure(unit.operations()? == 0, || {
            "the start erases or programs".to_owned()
        })?;
        unit.store()?.allow_writes();
        Ok(unit)
    }

    fn store(&mut self) -> Checked<&mut StoreBoard> {
        let store = self.script.board.bus().store.as_deref_mut();
        store.ok_or_else(|| "the board has no store".to_owned())
    }

    fn operations(&mut self) -> Checked<u32> {
        Ok(self.store()?.port.operations())
    }

    fn wait(&mut self, millis: u64) -> Checked<u16> {
        let level = self
            .script
            .wait(millis)
            .map_err(|error| error.to_string())?;
        ensure(!self.script.board.flash_has_changed(), || {
            "flash outside the store has changed".to_owned()
        })?;
        Ok(level)
    }

    fn tap(&mut self, control: u8) -> Checked {
        self.script.tap(control).map_err(|error| error.to_string())
    }

    fn set_battery(&mut self, count: u16) -> Checked {
        self.script.board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = count;
        self.wait(4_000).map(|_| ())
    }

    fn expect_save_light(&mut self, is_lit: bool, moment: &str) -> Checked {
        self.script.board.bus().soc.periph.led_take();
        self.wait(100)?;
        let shares = self.script.board.bus().soc.periph.led_take();
        let share = shares
            .into_iter()
            .nth(usize::from(SAVE))
            .unwrap_or_default();
        ensure((share > LIT) == is_lit, || {
            format!("SAVE is on for {share} of the time {moment}")
        })
    }

    /// Adds a note to the first clip, which the step editor shows, and goes back.
    fn change(&mut self, step: u8) -> Checked {
        let [clip, ..] = CLIP_KEYS;
        let edit = |script: &mut Script| {
            script.key(clip, true)?;
            script.tap(EDIT)?;
            script.key(clip, false)?;
            script.tap(step)?;
            script.wait(600)?;
            script.tap(HOME)
        };
        edit(&mut self.script).map_err(|error| error.to_string())?;
        self.wait(600)?;
        self.expect_save_light(true, "after a change")
    }

    /// Waits until the save has ended, which darkens SAVE, and returns the operations.
    fn await_save(&mut self) -> Checked<u32> {
        let first = self.operations()?;
        self.tap(SAVE)?;
        let mut last = (first, 0);
        for passed in (0..LONGEST_SAVE_MILLIS).step_by(100) {
            self.wait(100)?;
            let operations = self.operations()?;
            if operations != last.0 {
                last = (operations, passed);
            } else if passed - last.1 > 1_500 {
                break;
            }
        }
        self.expect_save_light(false, "after a save")?;
        Ok(self.operations()? - first)
    }

    fn project(&mut self) -> Checked<Option<u32>> {
        first_project(&self.store()?.memory)
    }

    /// Switches the power off and on again, with the chip as it is or as it was at the cut.
    fn restart(mut self, extent: Extent) -> Checked<Self> {
        let now = self.script.board.soc().periph.cycles;
        let store = self.store()?;
        let (mut port, mut memory, now) = match store.cut.take() {
            Some(cut) => cut,
            None => (store.port.clone(), store.memory.clone(), now),
        };
        port.set_variant(VARIANT);
        port.cut_power(now, &mut memory, extent);
        let mut unit = Self::start(self.image, port, memory)?;
        unit.expect_save_light(false, "after a start")?;
        Ok(unit)
    }

    /// Opens the first project in the list after a start, and plays its first scene.
    fn open_and_play(&mut self) -> Checked {
        self.tap(FIRST_KEY)?;
        self.wait(200)?;
        self.tap(FIRST_KEY)?;
        self.wait(1_000)?;
        self.expect_save_light(false, "after a load")?;
        self.tap(SCENE_KEY)?;
        let level = self.wait(2_500)?;
        ensure(level >= LOUD, || {
            format!("the loudest sample of the opened project is {level}")
        })?;
        self.tap(PLAY)?;
        self.wait(1_500).map(|_| ())
    }

    fn expect_no_write(&mut self, reason: &str) -> Checked {
        let before = self.operations()?;
        self.tap(SAVE)?;
        self.wait(1_500)?;
        let after = self.operations()?;
        ensure(before == after, || format!("a save goes on with {reason}"))
    }

    fn expect_refusal(&mut self, reason: &str) -> Checked {
        self.expect_no_write(reason)?;
        self.expect_save_light(true, "after a refused save")
    }
}

fn saves_and_loads(image: &[u8]) -> Checked {
    let mut unit = Unit::new(image)?;
    unit.expect_save_light(false, "before any change")?;
    unit.change(STEPS[0])?;
    let operations = unit.await_save()?;
    ensure(operations > 1, || "the save writes nothing".to_owned())?;
    let saved = unit.project()?;
    ensure(saved.is_some(), || "no project is saved".to_owned())?;
    let mut unit = unit.restart(Extent::Full)?;
    unit.open_and_play()?;
    let again = unit.project()?;
    ensure(again == saved, || {
        "the project has changed without a save".to_owned()
    })
}

fn refuses(image: &[u8]) -> Checked {
    let mut unit = Unit::new(image)?;
    unit.change(STEPS[0])?;
    unit.set_battery(LOW_BATTERY)?;
    unit.expect_save_light(false, "with a low battery")?;
    unit.expect_no_write("a low battery")?;
    unit.set_battery(FULL_BATTERY)?;
    unit.expect_save_light(true, "with a charged battery")?;
    unit.store()?.port.set_variant(Variant {
        identifier: [0; 3],
        ..VARIANT
    });
    unit.expect_refusal("another chip")
}

/// Cuts the power at each erase and each page of the second save in turn.
fn loses_no_project(image: &[u8]) -> Checked {
    let prepare = |cut_in: Option<u32>| {
        let mut unit = Unit::new(image)?;
        unit.change(STEPS[0])?;
        let first = unit.await_save()?;
        let old = unit.project()?;
        unit.store()?.cut_in = cut_in.map(|operation| first + operation);
        unit.change(STEPS[1])?;
        let operations = unit.await_save()?;
        let new = unit.project()?;
        ensure(old != new, || "the second save changes nothing".to_owned())?;
        Ok::<_, String>((unit, old, new, operations))
    };
    let (_, _, _, operations) = prepare(None)?;
    for (operation, extent) in
        (1..=operations).zip(iter::repeat([Extent::None, Extent::Full]).flatten())
    {
        let (unit, old, new, _) = prepare(Some(operation))?;
        let mut unit = unit.restart(extent)?;
        let found = unit.project()?;
        ensure(found.is_some() && (found == old || found == new), || {
            format!("a power cut at operation {operation} of {operations} loses the project")
        })?;
        unit.open_and_play()?;
    }
    Ok(())
}

/// Lets the chip stay busy for ever at an erase. The firmware has to reset the cores.
fn resets(image: &[u8]) -> Checked {
    let mut unit = Unit::new(image)?;
    unit.change(STEPS[0])?;
    let stuck = Variant::new(u64::MAX / 2, 1);
    unit.store()?.port.set_variant(stuck);
    unit.tap(SAVE)?;
    for _ in (0..LONGEST_SAVE_MILLIS).step_by(usize::try_from(STEP_MILLIS).unwrap_or(1)) {
        let end = unit.script.board.soc().periph.ms() + STEP_MILLIS;
        while unit.script.board.soc().periph.ms() < end {
            if let Stop::CoreReset {
                interrupts_enabled, ..
            } = unit.script.board.run(INSTRUCTIONS_PER_STEP)?
            {
                ensure(!interrupts_enabled, || {
                    "interrupts are enabled at the reset".to_owned()
                })?;
                let mut unit = unit.restart(Extent::None)?;
                ensure(unit.project()?.is_none(), || {
                    "an erase that never ended gives a project".to_owned()
                })?;
                unit.change(STEPS[0])?;
                return unit.await_save().map(|_| ());
            }
        }
    }
    Err("a chip that stays busy leads to no reset".to_owned())
}

/// The name and the steps with an image.
type Scenario = (&'static str, fn(&[u8]) -> Checked);

const SCENARIOS: [Scenario; 4] = [
    ("save and load", saves_and_loads),
    ("refusals", refuses),
    ("power cut", loses_no_project),
    ("chip that stays busy", resets),
];

/// Saves projects with the audible firmware through its panel, restarts it, and cuts its power.
///
/// # Errors
///
/// Returns the first scenario that fails, with the reason.
pub fn check_saving(image: &[u8]) -> Result<usize, String> {
    let image = with_clock_ticks(image, clock_ticks_at(NOMINAL_MHZ));
    for (name, scenario) in SCENARIOS {
        scenario(&image).map_err(|reason| format!("{name}: {reason}"))?;
    }
    Ok(SCENARIOS.len())
}
