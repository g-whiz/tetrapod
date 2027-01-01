//! Saves projects with the firmware, as a user does at the panel.

use core::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};

use fm1_core::Bus as _;
use vave_hal::{
    Facts, Refusal,
    simulated::{Extent, FlashPort, Variant},
};
use vave_kernels::fill_largest_project;
use vave_mod::Patch;
use vave_project::{
    CATALOGUE, FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, Project, ProjectFlash,
    ProjectSlot, SectorIndex, SlotContent, Store, write_copy,
};
use vave_recovery::{FlashAnswer, SectorMark};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, TrackIndex,
};

use crate::{
    block::{clock_ticks_at, with_clock_ticks},
    board::{Board, Stop},
    clock::RAM,
    flash_sector::written_byte,
    instrument::LOUD,
    machine::NOMINAL_MHZ,
    pool::failures_of,
    prototype::{CLIP_KEYS, EDIT, FIRST_KEY, HOME, LIT, PLAY, SCENE_KEY, SEL, SELECT, Script},
    store_board::{
        CYCLES_PER_MS, Checked, OLD_DATA, RECOVERY_CYCLES, Scenario, StoreBoard, Use, chip, ensure,
        size_of_image, store_places, test_places,
    },
    unit::{BATTERY_CHANNEL, FULL_BATTERY, LOW_BATTERY},
};

const SAVE: u8 = 9;
/// The white keys of two steps, which have no note in an empty project.
const STEPS: [u8; 2] = [FIRST_KEY, FIRST_KEY + 2];
/// Longer than the start takes, with its pictures and its looks at the flash.
const START_MILLIS: u64 = 3_000;
/// Longer than the start takes until the keys work. A unit after a power cut is watched for
/// longer than [`START_MILLIS`] all the same, because it then opens its project.
const SHORT_START_MILLIS: u64 = 1_500;
/// Longer than a small project takes with the slowest chip, with the pauses.
const LONGEST_SAVE_MILLIS: u64 = 40_000;
/// Longer than the slowest erase with its pause, after which a write has ended.
const QUIET_MILLIS: u64 = 2_500;
/// The oldest feed of the watchdog with which an operation may begin.
const LONGEST_FEED_AGE: u64 = 1_000;
const STEP_MILLIS: u64 = 20;
/// A chip that needs 14.5 ms for an erase and 2.2 ms for a page, as the one of the unit does.
const VARIANT: Variant = Variant {
    recovery_time: RECOVERY_CYCLES,
    ..Variant::new(CYCLES_PER_MS * 29 / 2, CYCLES_PER_MS * 11 / 5)
};
const INSTRUCTIONS_PER_STEP: u32 = 20_000;
/// Gives a load of the largest project about 28 ms.
const SLOW_MHZ: u32 = 60;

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

/// Returns the checksum of the project in a slot of a chip, if there is one. Every check of a
/// load has to accept it.
fn project_in(memory: &[u8], slot: u8) -> Checked<Option<u32>> {
    let (places, _) = memory[store_places()].as_chunks::<PLACE_BYTES>();
    let store = Store::scan(Places(places));
    let slot = ProjectSlot::new(slot).map_err(|error| error.to_string())?;
    let state = store.slot(slot);
    if state.content() == SlotContent::Empty {
        return Ok(None);
    }
    let checked = store.check(slot, &CATALOGUE, &mut Patch::new());
    checked.map_err(|error| format!("a project does not load: {error}"))?;
    Ok(state.checksum())
}

/// Returns a project of the largest size.
fn largest_project() -> Checked<Project> {
    let mut project = Project::new();
    ensure(fill_largest_project(&mut project), || {
        "the project does not take everything".to_owned()
    })?;
    Ok(project)
}

/// Returns a project with as many notes as a song can have.
fn full_song() -> Checked<Project> {
    let mut project = Project::new();
    let pitch = NoteNumber::new(60).map(Pitch::Note);
    let pitch = pitch.map_err(|error| error.to_string())?;
    let length = NoteLength::new(240).map_err(|error| error.to_string())?;
    let clips = TrackIndex::all()
        .flat_map(|track| ClipIndex::all().map(move |clip| ClipId::new(track, clip)));
    for clip in clips {
        for step in (0..32).filter_map(|step| ClipStep::new(step).ok()) {
            let edit = Edit::Note(clip, Note::new(step, length, pitch));
            if project.edit_song(&edit).is_err() {
                break;
            }
        }
    }
    Ok(project)
}

/// Returns a chip that holds nothing but a project in the first slot.
fn chip_with(image: &[u8], project: &Project) -> Checked<Vec<u8>> {
    let slot = ProjectSlot::new(0).map_err(|error| error.to_string())?;
    let mut bytes = [0; PLACE_BYTES];
    ensure(
        write_copy(project, slot, NonZeroU32::MIN, &mut bytes),
        || "the project does not fit in a place".to_owned(),
    )?;
    let mut memory = chip(image, size_of_image(image));
    memory[store_places()][..PLACE_BYTES].copy_from_slice(&bytes);
    Ok(memory)
}

/// How a unit went through the operations of a write.
#[derive(Clone, Copy, Debug)]
struct Pace {
    operations: usize,
    /// From the beginning of the first operation to that of the last one.
    millis: u64,
    /// The age of the last feed of the watchdog when an operation began, at most.
    feed_age: u64,
    /// The longest time between two feeds of the watchdog.
    unfed: u64,
}

/// Returns the addresses of the words in which the firmware marks an operation.
fn mark_places() -> [u32; SectorMark::WORDS] {
    let start = u32::try_from(SectorMark::ADDRESS).unwrap_or(u32::MAX);
    [start, start + 4]
}

/// Saves a project in a place that holds other bytes, and lets `run` do the rest.
pub(crate) fn with_save<T>(image: &[u8], run: impl FnOnce(&mut Board) -> Checked<T>) -> Checked<T> {
    let image = with_clock_ticks(image, clock_ticks_at(NOMINAL_MHZ));
    let mut unit = Unit::new(&image)?;
    unit.change(STEPS[0])?;
    unit.tap(SAVE)?;
    run(&mut unit.script.board)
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
        for (offset, byte) in memory[test_places()].iter_mut().enumerate() {
            *byte = written_byte(offset);
        }
        Self::start(image, FlashPort::new(VARIANT, Facts::fm1(0).status), memory)
    }

    /// Switches a unit on and lets it write once its first picture shows.
    fn start(image: &'a [u8], port: FlashPort, memory: Vec<u8>) -> Checked<Self> {
        Self::start_at(image, NOMINAL_MHZ, port, memory)
    }

    /// Switches a unit on whose processors run at `mhz`, which the image has to expect.
    fn start_at(image: &'a [u8], mhz: u32, port: FlashPort, memory: Vec<u8>) -> Checked<Self> {
        let mut unit = Self::switch_on(image, mhz, port, memory);
        unit.begin(START_MILLIS)?;
        Ok(unit)
    }

    /// Returns a unit that has not run any instruction.
    fn switch_on(image: &'a [u8], mhz: u32, port: FlashPort, memory: Vec<u8>) -> Self {
        let store = StoreBoard::new(Facts::fm1(0), Use::SavesProjects, port, memory);
        let mut board = Board::power_on_with_store(image, mhz, store);
        board.bus().expect_second_core();
        board.bus().soc.periph.adc_value[BATTERY_CHANNEL] = FULL_BATTERY;
        let script = Script::new(board, b"");
        Self { image, script }
    }

    fn begin(&mut self, millis: u64) -> Checked {
        self.wait(millis)?;
        ensure(self.operations()? == 0, || {
            "the start erases or programs".to_owned()
        })?;
        self.store()?.allow_writes();
        Ok(())
    }

    /// Expects this reason in the answer for the host, which lies in RAM.
    fn expect_reason(&mut self, refusal: Option<Refusal>) -> Checked {
        let expected = refusal.map_or(0, |refusal| refusal as u8);
        let bus = self.script.board.bus();
        let words: Vec<_> = RAM.step_by(4).map(|address| bus.read32(address)).collect();
        let found: Vec<_> = words
            .windows(FlashAnswer::BYTES / 4)
            .filter_map(|words| {
                let bytes: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
                FlashAnswer::from_message(bytes.try_into().ok()?)
            })
            .map(|answer| answer.refusal)
            .collect();
        ensure(found.contains(&expected), || {
            format!("the answers for the host have the reasons {found:?}, expected {expected}")
        })
    }

    fn store(&mut self) -> Checked<&mut StoreBoard> {
        self.script.board.bus().store_board()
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
        self.await_end(first)
    }

    /// Copies the selected project in the list to the first empty place.
    fn copy(&mut self) -> Checked<u32> {
        let first = self.operations()?;
        let choose = |script: &mut Script| {
            script.tap(EDIT)?;
            script.tap(SEL)
        };
        choose(&mut self.script).map_err(|error| error.to_string())?;
        self.await_end(first)
    }

    /// Returns how the write went that ended last and began after `first` operations. No
    /// operation may begin with an older feed than the driver accepts.
    fn pace(&mut self, first: u32) -> Checked<Pace> {
        let begun = self.store()?.begun_at.clone();
        let begun = begun.get(usize::try_from(first).unwrap_or(usize::MAX)..);
        let [start, .., end] = begun.unwrap_or_default() else {
            return Err("the write has fewer than two operations".to_owned());
        };
        let fed = &self.script.board.bus().bridge.fed_at;
        let ages = begun.unwrap_or_default().iter().map(|begin| {
            let last = fed.iter().rfind(|fed| *fed <= begin);
            begin - last.unwrap_or(&0)
        });
        let feed_age = ages.max().unwrap_or(u64::MAX) / CYCLES_PER_MS;
        let gaps = fed.windows(2).map(|pair| pair[1] - pair[0]);
        let pace = Pace {
            operations: begun.unwrap_or_default().len(),
            millis: (end - start) / CYCLES_PER_MS,
            feed_age,
            unfed: gaps.max().unwrap_or(u64::MAX) / CYCLES_PER_MS,
        };
        ensure(pace.feed_age <= LONGEST_FEED_AGE, || format!("{pace:?}"))?;
        Ok(pace)
    }

    /// Deletes the open project in the list.
    fn delete(&mut self) -> Checked<u32> {
        self.tap(HOME)?;
        self.delete_selected()
    }

    fn delete_selected(&mut self) -> Checked<u32> {
        let first = self.operations()?;
        let choose = |script: &mut Script| {
            script.tap(EDIT)?;
            script.turn(SELECT, 1)?;
            script.tap(SEL)?;
            script.tap(SEL)
        };
        choose(&mut self.script).map_err(|error| error.to_string())?;
        self.await_end(first)
    }

    fn await_end(&mut self, first: u32) -> Checked<u32> {
        let mut last = (first, 0);
        for passed in (0..LONGEST_SAVE_MILLIS).step_by(100) {
            self.wait(100)?;
            let operations = self.operations()?;
            if operations != last.0 {
                last = (operations, passed);
            } else if passed - last.1 > QUIET_MILLIS {
                break;
            }
        }
        self.expect_save_light(false, "after a write")?;
        Ok(self.operations()? - first)
    }

    fn project(&mut self) -> Checked<Option<u32>> {
        self.project_in(0)
    }

    fn project_in(&mut self, slot: u8) -> Checked<Option<u32>> {
        project_in(&self.store()?.memory, slot)
    }

    /// Switches the power off and on again.
    fn restart(self, extent: Extent) -> Checked<Self> {
        self.restart_with(extent, [0; 2])
    }

    /// Does the same, and then puts the mark of an operation that a reset has ended into RAM.
    fn restart_with(mut self, extent: Extent, mark: [u32; SectorMark::WORDS]) -> Checked<Self> {
        let now = self.script.board.soc().periph.cycles;
        let (port, memory) = self.store()?.lose_power(now, VARIANT, extent);
        let mut unit = Self::switch_on(self.image, NOMINAL_MHZ, port, memory);
        for (address, word) in mark_places().into_iter().zip(mark) {
            unit.script.board.bus().write32(address, word);
        }
        unit.begin(START_MILLIS)?;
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
        self.play()
    }

    /// Plays the first scene until it sounds.
    fn play(&mut self) -> Checked {
        self.tap(SCENE_KEY)?;
        let mut level = 0;
        for _ in 0..60 {
            level = self.wait(50)?;
            if level >= LOUD {
                return Ok(());
            }
        }
        Err(format!("the loudest sample of the song is {level}"))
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
    unit.await_save()?;
    let pace = unit.pace(0)?;
    ensure(
        (10..30).contains(&pace.operations) && pace.millis <= 700,
        || format!("the save {pace:?}"),
    )?;
    let saved = unit.project()?;
    ensure(saved.is_some(), || "no project is saved".to_owned())?;
    let mut unit = unit.restart(Extent::Full)?;
    unit.open_and_play()?;
    unit.wait(2_000)?;
    unit.tap(PLAY)?;
    unit.wait(1_500)?;
    let again = unit.project()?;
    ensure(again == saved, || {
        "the project has changed without a save".to_owned()
    })
}

/// Saves the first project on a unit whose flash still holds data of other firmware.
fn saves_over_old_data(image: &[u8]) -> Checked {
    for fill in OLD_DATA {
        let mut memory = chip(image, size_of_image(image));
        fill(&mut memory[store_places()]);
        let port = FlashPort::new(VARIANT, Facts::fm1(0).status);
        let mut unit = Unit::start(image, port, memory)?;
        for slot in 0..4 {
            ensure(unit.project_in(slot)?.is_none(), || {
                format!("the old data counts as project {slot}")
            })?;
        }
        unit.expect_save_light(false, "before any change")?;
        unit.change(STEPS[0])?;
        unit.await_save()?;
        let saved = unit.project()?;
        ensure(saved.is_some(), || "no project is saved".to_owned())?;
        let mut unit = unit.restart(Extent::Full)?;
        unit.open_and_play()?;
        ensure(unit.project()? == saved, || {
            "the project has changed without a save".to_owned()
        })?;
    }
    Ok(())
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

/// Saves right after the song was stopped, while its last notes still sound.
fn saves_while_notes_fade(image: &[u8]) -> Checked {
    let mut unit = Unit::new(image)?;
    unit.change(STEPS[0])?;
    unit.play()?;
    unit.tap(PLAY)?;
    unit.await_save()?;
    ensure(unit.project()?.is_some(), || {
        "no project is saved".to_owned()
    })
}

/// Copies a project of the largest size with a slow processor, which takes longer for the load than
/// the pause before an operation lasts. The caches of the chip make it that slow.
fn copies_slowly(image: &[u8]) -> Checked {
    let image = &*with_clock_ticks(image, clock_ticks_at(SLOW_MHZ));
    let port = FlashPort::new(VARIANT, Facts::fm1(0).status);
    let memory = chip_with(image, &largest_project()?)?;
    let mut unit = Unit::start_at(image, SLOW_MHZ, port, memory)?;
    unit.copy()?;
    ensure(
        unit.project()?.is_some() && unit.project_in(1)?.is_some(),
        || "the copy or the original is missing".to_owned(),
    )
}

/// Copies a project with a full song, and deletes the original.
fn copies_and_deletes(image: &[u8]) -> Checked {
    let port = FlashPort::new(VARIANT, Facts::fm1(0).status);
    let mut unit = Unit::start(image, port, chip_with(image, &full_song()?)?)?;
    let original = unit.project()?;
    ensure(original.is_some() && unit.project_in(1)?.is_none(), || {
        "the chip does not hold one project".to_owned()
    })?;
    unit.copy()?;
    let copied = unit.pace(0)?;
    let first = unit.operations()?;
    ensure(
        unit.project()? == original && unit.project_in(1)?.is_some(),
        || "the copy is missing, or the original has changed".to_owned(),
    )?;
    let copy = unit.project_in(1)?;
    unit.wait(200)?;
    unit.tap(FIRST_KEY)?;
    unit.delete_selected()?;
    let deleted = unit.pace(first)?;
    ensure(
        unit.project()?.is_none() && unit.project_in(1)? == copy,
        || "the deletion leaves the original, or takes the copy".to_owned(),
    )?;
    ensure(
        copied.operations > 30 && copied.millis <= 1_800 && deleted.millis <= 200,
        || format!("the copy {copied:?}, the deletion {deleted:?}"),
    )
}

/// Saves on chips whose erases and pages take long, up to the limits of the driver. The
/// watchdog must not expire.
fn saves_with_slow_chips(image: &[u8]) -> Checked {
    for (erase, page) in [(400, 3), (1_900, 45)] {
        let mut unit = Unit::new(image)?;
        unit.change(STEPS[0])?;
        unit.store()?.port.set_variant(Variant {
            erase_time: Some(erase * CYCLES_PER_MS),
            program_time: Some(page * CYCLES_PER_MS),
            ..VARIANT
        });
        unit.await_save()?;
        ensure(unit.project()?.is_some(), || {
            format!("no project is saved with erases of {erase} ms")
        })?;
        let pace = unit.pace(0)?;
        ensure(pace.unfed <= LONGEST_FEED_AGE + erase + 400, || {
            format!("erases of {erase} ms lead to {pace:?}")
        })?;
    }
    Ok(())
}

/// What a chip holds after a loss of power, and the two projects of which it has to hold one.
struct Loss {
    memory: Vec<u8>,
    projects: [Option<u32>; 2],
    moment: String,
}

/// Saves a project, saves over it, and deletes it, and returns what is left if the power fails
/// at one of the erases and pages, before it, in the middle of it, and after it. The end of one
/// operation is the beginning of the next, so each content of the chip comes only once.
fn losses(image: &[u8]) -> Checked<Vec<Loss>> {
    let mut unit = Unit::new(image)?;
    unit.store()?.keeps_beginnings = true;
    let mut losses = Vec::new();
    let mut old = None;
    for (write, step) in [
        ("first save", Some(STEPS[0])),
        ("second save", Some(STEPS[1])),
        ("deletion", None),
    ] {
        if let Some(step) = step {
            unit.change(step)?;
            unit.await_save()?;
        } else {
            unit.delete()?;
        }
        let new = unit.project()?;
        ensure(old != new && new.is_some() == step.is_some(), || {
            format!("the {write} changes nothing")
        })?;
        let first = losses.len();
        let beginnings = core::mem::take(&mut unit.store()?.beginnings);
        for (number, beginning) in (1..).zip(&beginnings) {
            for extent in [Extent::None, Extent::Half, Extent::Full] {
                let memory = beginning.cut_power(extent);
                let known = losses.iter().skip(first);
                if !known
                    .map(|loss: &Loss| &loss.memory)
                    .any(|known| *known == memory)
                {
                    losses.push(Loss {
                        memory,
                        projects: [old, new],
                        moment: format!(
                            "at operation {number} of {} of the {write}, {extent:?}",
                            beginnings.len()
                        ),
                    });
                }
            }
        }
        old = new;
    }
    Ok(losses)
}

fn loses_no_project(image: &[u8], loss: &Loss) -> Checked {
    let start = || {
        let port = FlashPort::new(VARIANT, Facts::fm1(0).status);
        let mut unit = Unit::switch_on(image, NOMINAL_MHZ, port, loss.memory.clone());
        unit.begin(SHORT_START_MILLIS)?;
        unit.expect_save_light(false, "after a start")?;
        let found = unit.project()?;
        ensure(loss.projects.contains(&found), || {
            "the project is lost".to_owned()
        })?;
        if found.is_some() {
            unit.open_and_play()?;
        } else {
            unit.change(STEPS[0])?;
        }
        ensure(unit.operations()? == 0, || {
            "a start without a save erases or programs".to_owned()
        })
    };
    start().map_err(|reason| format!("a power cut {}: {reason}", loss.moment))
}

/// Lets the second processor never start. Nothing is written then until the next start.
fn refuses_without_second_processor(image: &[u8]) -> Checked {
    let port = FlashPort::new(VARIANT, Facts::fm1(0).status);
    let mut unit = Unit::switch_on(image, NOMINAL_MHZ, port, chip(image, size_of_image(image)));
    unit.script.board.bus().cpu1_rules.never_starts = true;
    unit.begin(START_MILLIS)?;
    unit.expect_reason(Some(Refusal::SecondProcessor))?;
    unit.expect_no_write("a second processor that does not start")
}

/// Lets the chip stay busy for ever at an erase. The firmware has to reset the cores, and the next
/// start has to tell why.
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
                let board = &mut unit.script.board;
                let mark = mark_places().map(|address| board.bus().read32(address));
                let mut unit = unit.restart_with(Extent::None, mark)?;
                unit.expect_reason(Some(Refusal::Interrupted))?;
                ensure(unit.project()?.is_none(), || {
                    "an erase that never ended gives a project".to_owned()
                })?;
                unit.change(STEPS[0])?;
                unit.await_save()?;
                return unit.expect_reason(None);
            }
        }
    }
    Err("a chip that stays busy leads to no reset".to_owned())
}

const SCENARIOS: [Scenario; 9] = [
    ("save and load", saves_and_loads),
    ("old data of other firmware", saves_over_old_data),
    ("save while notes fade", saves_while_notes_fade),
    ("copy and deletion", copies_and_deletes),
    ("slow copy of the largest project", copies_slowly),
    ("slow chips", saves_with_slow_chips),
    ("refusals", refuses),
    (
        "second processor that never starts",
        refuses_without_second_processor,
    ),
    ("chip that stays busy", resets),
];

/// What one thread does with a unit of its own.
enum Run<'a> {
    Scenario(&'a Scenario),
    /// Finds what the chip holds after each power cut, for the runs that follow.
    Losses(&'a Mutex<Vec<Loss>>),
    Loss(&'a Loss),
}

impl Run<'_> {
    fn go(&self, image: &[u8]) -> Checked {
        match self {
            Self::Scenario((name, scenario)) => {
                scenario(image).map_err(|reason| format!("{name}: {reason}"))
            }
            Self::Losses(found) => {
                let losses = losses(image)?;
                *found.lock().unwrap_or_else(PoisonError::into_inner) = losses;
                Ok(())
            }
            Self::Loss(loss) => loses_no_project(image, loss),
        }
    }
}

/// Saves projects with the audible firmware through its panel, restarts it, and cuts its power.
/// Returns the number of scenarios and that of the power cuts, after which the chip holds
/// something different each time.
///
/// # Errors
///
/// Returns every scenario that fails, with the reason.
pub fn check_saving(image: &[u8]) -> Result<(usize, usize), String> {
    let image = &*with_clock_ticks(image, clock_ticks_at(NOMINAL_MHZ));
    let found = Mutex::new(Vec::new());
    let scenarios = SCENARIOS.iter().map(Run::Scenario);
    let runs: Vec<_> = [Run::Losses(&found)].into_iter().chain(scenarios).collect();
    let mut failures = failures_of(&runs, |run| run.go(image));
    let losses = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    let runs: Vec<_> = losses.iter().map(Run::Loss).collect();
    failures.extend(failures_of(&runs, |run| run.go(image)));
    if failures.is_empty() {
        Ok((SCENARIOS.len(), losses.len()))
    } else {
        Err(failures.join("\n"))
    }
}
