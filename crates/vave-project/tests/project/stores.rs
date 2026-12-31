use core::{cell::Cell, fmt::Debug, num::NonZeroU32};

use vave_mod::{
    Curve, Descriptor, InsertIndex, Interpolation, LaneIndex, ModuleDescriptor, ModuleKind, Norm,
    Patch, Place, Unit as ValueUnit,
};
use vave_project::{
    DeleteError, FlashError, FlashPlace, LoadFault, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex,
    Progress, Project, ProjectFlash, SECTOR_BYTES, SaveError, SaveStart, SectorIndex, SharedModule,
    SlotContent, Store, write_copy,
};

use vave_seq::{Edit, LaneSettings, PhantomStep};

use crate::{
    compare::assert_same,
    flash::{CONFIRMATION, Fault, HEADER, Unit, ZEROS, slot},
    labels::{label, set_label},
    modules::{CATALOGUE, FILTER, SAMPLER},
    projects::{add_module, clip, edit, insert, largest, note, random, typical},
    raw::{BODY, Image, body_of, correct, crc, stored},
};

pub(crate) fn named(name: &str) -> Project {
    let mut project = Project::new();
    set_label(&mut project, name);
    project
}

/// What the list shows for a slot, with the checksum of the copy.
type Shown = (SlotContent, Option<u32>);

const EMPTY: Shown = (SlotContent::Empty, None);

/// Returns what the list shows for a slot, with the two flags.
fn state(unit: &Unit, number: u8) -> (Shown, bool, bool) {
    let state = unit.store().slot(slot(number));
    (
        (state.content(), state.checksum()),
        state.is_older_copy(),
        state.is_interrupted(),
    )
}

fn ready(name: &str) -> Shown {
    ready_project(&named(name))
}

fn ready_project(project: &Project) -> Shown {
    let checksum = crc(&Image::of(project).body);
    (SlotContent::Ready, Some(checksum))
}

/// A silent build has filled the second sector of the fourth place with this pattern.
fn pattern(offset: usize) -> u8 {
    let mixed = (offset * 7) ^ ((offset >> 8) * 0x35) ^ 0xa5;
    mixed.to_le_bytes()[0]
}

#[test]
fn a_place_with_only_the_pattern_of_a_test_is_empty_and_takes_projects() {
    let mut unit = Unit::new(1);
    let mut place = Box::new([0xff; PLACE_BYTES]);
    for (offset, byte) in place[SECTOR_BYTES..2 * SECTOR_BYTES].iter_mut().enumerate() {
        *byte = pattern(offset);
    }
    unit.set_place(3, place);
    unit.start();
    for number in 0..4 {
        assert_eq!(state(&unit, number), (EMPTY, false, false));
    }
    for build in [largest, typical] {
        let project = build();
        for number in 0..4 {
            unit.save(number, &project).unwrap();
            unit.start();
            assert_eq!(state(&unit, number).0, ready_project(&project));
            assert_same(&unit.load(number).unwrap(), &project);
        }
    }
    assert!(unit.erased().contains(&3));
}

#[test]
fn projects_of_every_size_survive_a_restart() {
    let mut unit = Unit::new(1);
    let projects = vec![Project::new(), typical(), largest(), named("Four")];
    for (number, project) in (0..).zip(&projects) {
        unit.save(number, project).unwrap();
    }
    unit.start();
    for (number, project) in (0..).zip(&projects) {
        assert_same(&unit.load(number).unwrap(), project);
    }
}

/// A save encodes the project page by page, and a copy is encoded in one go.
#[test]
fn a_save_gives_the_bytes_of_a_copy() {
    for project in (0..100).map(random).chain([largest()]) {
        let mut unit = Unit::new(1);
        unit.save(0, &project).unwrap();
        assert!(
            *unit.place(0) == stored(&project),
            "{:?}",
            project.settings()
        );
    }
}

#[test]
fn an_empty_flash_shows_empty_slots() {
    let unit = Unit::new(1);
    for number in 0..4 {
        assert_eq!(state(&unit, number), (EMPTY, false, false));
        let fault = unit.load(number).unwrap_err().fault();
        assert_eq!(fault, LoadFault::EmptySlot);
    }
    assert_eq!(unit.writes(), 0);
}

#[test]
fn an_unchanged_project_is_not_written_again() {
    let mut unit = Unit::new(1);
    let project = &mut typical();
    unit.save(0, project).unwrap();
    let writes = unit.writes();
    unit.save(0, project).unwrap();
    assert_eq!(unit.writes(), writes);

    set_label(project, "Other");
    unit.save(0, project).unwrap();
    assert!(unit.writes() > writes, "a new tuning is a change");
}

/// The body of the settings alone is the beginning of every other body.
#[test]
fn a_project_whose_body_begins_like_the_stored_one_is_written() {
    let mut longer = named("Same");
    edit(&mut longer, Edit::Note(clip(0, 0), note(0, 60)));
    let shorter = named("Same");
    let bodies = [&longer, &shorter].map(stored);
    assert!(body_of(&bodies[0]).starts_with(body_of(&bodies[1])));
    for [first, second] in [[&longer, &shorter], [&shorter, &longer]] {
        let mut unit = Unit::new(1);
        unit.save(0, first).unwrap();
        let writes = unit.writes();
        unit.save(0, second).unwrap();
        assert!(unit.writes() > writes);
        assert_same(&unit.load(0).unwrap(), second);
    }
}

/// Returns whether a unit still has the projects of three slots, and in slot 0 the old or
/// the new one. A deletion leaves nothing there.
fn has_all(unit: &Unit, new: Option<&Project>) -> bool {
    let is_first = [ready("Old"), new.map_or(EMPTY, ready_project)];
    let others = [(1, "B"), (2, "C"), (3, "D")];
    is_first.contains(&state(unit, 0).0)
        && others
            .iter()
            .all(|(number, name)| state(unit, *number).0 == ready(name))
}

/// The writes of the cleaning when one place is free. Only the first try after a start makes
/// them, so the refused write of the later ones comes that much further on.
const CLEANING: usize = 2;

/// Repeats an operation with a refusal of each of its writes in turn, and then without one.
/// A place that counted as failed would change the place of the last try.
fn refuse_each_write<E: Debug + PartialEq>(
    new: Option<&Project>,
    refused: &E,
    operate: impl Fn(&mut Unit) -> Result<(), E>,
) -> usize {
    let mut start = Unit::new(1);
    for (number, name) in (0..).zip(["Old", "B", "C", "D"]) {
        start.save(number, &named(name)).unwrap();
    }
    start.start();
    let mut expected = start.clone();
    operate(&mut expected).unwrap();
    let count = expected.writes() - start.writes();
    for write in 0..count {
        let mut unit = start.clone();
        for _ in 0..PLACES {
            unit.fail_after(write, Fault::Refused);
            let result = operate(&mut unit);
            if result.is_ok() {
                break;
            }
            assert_eq!(result.as_ref(), Err(refused), "{write}");
            assert!(has_all(&unit, new), "{write}");
            let mut restarted = unit.clone();
            restarted.start();
            assert!(has_all(&restarted, new), "{write} after a start");
        }
        unit.clear_fault();
        operate(&mut unit).unwrap();
        assert!(has_all(&unit, new), "{write}");
        let has_header = write + CLEANING + 2 > count;
        let is_same = (0..)
            .zip([(); PLACES])
            .all(|(place, ())| unit.place(place) == expected.place(place));
        assert!(has_header || is_same, "{write} led to another place");
    }
    count
}

#[test]
fn a_refused_write_counts_no_place_as_failed() {
    let mut project = largest();
    set_label(&mut project, "New");
    let save = |unit: &mut Unit| unit.save(0, &project);
    let writes = refuse_each_write(Some(&project), &SaveError::FlashRefused, save);
    assert!(writes > 50, "{writes}");
    let delete = |unit: &mut Unit| unit.delete(0);
    refuse_each_write(None, &DeleteError::FlashRefused, delete);
}

/// After zeros whose erase was refused, the old header could come back.
#[test]
fn the_save_after_a_refused_erase_cleans_the_free_places_again() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let before = unit.erased().len();
    unit.save(0, &named("B")).unwrap();
    assert_eq!(unit.erased().len(), before + 1, "nothing to clean");
    unit.fail_after(ZEROS + 1, Fault::Refused);
    let refused = unit.save(0, &named("C"));
    assert_eq!(refused, Err(SaveError::FlashRefused));
    unit.clear_fault();
    let before = unit.erased().len();
    unit.save(0, &named("C")).unwrap();
    assert_eq!(unit.erased().len(), before + 4, "3 cleaned and 1 written");
}

/// Zeros that fail over a header count against the place, although the refusal of the erase
/// after them does not.
#[test]
fn failed_zeros_before_a_refused_erase_count_against_the_place() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    unit.refuse_programs(vec![1]);
    unit.fail_after(ZEROS + 1, Fault::Refused);
    let refused = unit.save(0, &named("B"));
    assert_eq!(refused, Err(SaveError::FlashRefused));
    unit.clear_fault();
    unit.refuse_programs(Vec::new());
    unit.save(0, &named("B")).unwrap();
    assert_eq!(unit.erased().last(), Some(&2), "place 1 has failed");
    assert_eq!(state(&unit, 0).0, ready("B"));
}

/// Zeros that are refused after an erase has failed end the save, and no other write follows.
#[test]
fn refused_zeros_after_a_failed_erase_end_the_save() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    unit.break_places(vec![1]);
    let writes = unit.writes();
    unit.fail_after(ZEROS + 2, Fault::Refused);
    let refused = unit.save(0, &named("B"));
    assert_eq!(refused, Err(SaveError::FlashRefused));
    assert_eq!(
        unit.writes(),
        writes + 3,
        "zeros, an erase, and refused zeros"
    );
    assert_eq!(state(&unit, 0).0, ready("A"));
}

/// The bytes of the project are still there, but a load would take them for an interrupted save,
/// or a newer copy is damaged.
#[test]
fn a_copy_that_is_not_sound_or_not_the_newest_is_written_again() {
    for has_newer_copy in [false, true] {
        let mut unit = Unit::new(1);
        unit.save(0, &named("A")).unwrap();
        if has_newer_copy {
            let mut image = Image::of(&named("B"));
            image.sequence = 7;
            unit.set_place(1, image.bytes());
            unit.flip(1, 512);
        } else {
            let mut bytes = unit.place(0).clone();
            bytes[256..512].fill(0xff);
            unit.set_place(0, bytes);
        }
        let writes = unit.writes();
        unit.save(0, &named("A")).unwrap();
        assert!(unit.writes() > writes);
        assert_eq!(state(&unit, 0), (ready("A"), false, false));
    }
}

/// A wrong header ends the save before the page that confirms it.
#[test]
fn no_confirmation_follows_a_header_that_reads_wrong() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    unit.fail_after(HEADER, Fault::WrongBit);
    assert_eq!(unit.save(0, &named("B")), Err(SaveError::Verify));
    assert_eq!(unit.writes(), writes + HEADER + 1);
    assert_eq!(state(&unit, 0).0, ready("A"));
}

/// The confirmation itself is right, so a load would take the copy, but a page of the place does
/// not hold what was written.
#[test]
fn a_wrong_bit_behind_the_confirmation_counts_against_the_place() {
    let mut other = Unit::new(1);
    let mut unit = Unit::new(1);
    for unit in [&mut other, &mut unit] {
        unit.save(0, &named("A")).unwrap();
    }
    other.save(0, &named("B")).unwrap();
    let mut bytes = other.place(1).clone();
    bytes[2 * PAGE_BYTES - 1] ^= 1;
    unit.set_place_after(CONFIRMATION + 1, 1, bytes);
    assert_eq!(unit.save(0, &named("B")), Err(SaveError::Verify));
    unit.save(0, &named("C")).unwrap();
    assert_eq!(unit.erased().last(), Some(&2), "place 1 has failed");
}

/// An erase reports a success and leaves one of the first two pages. The save ends before it
/// writes the copy, and makes both pages invalid.
#[test]
fn a_page_that_an_erase_leaves_ends_the_save_before_the_copy() {
    for page in [0, 1] {
        let mut unit = Unit::new(1);
        for _ in 0..PLACES {
            unit.save(0, &named("A")).unwrap();
            unit.save(0, &named("B")).unwrap();
        }
        unit.keep_page(page);
        let writes = unit.writes();
        assert_eq!(unit.save(0, &named("C")), Err(SaveError::Flash));
        assert_eq!(unit.writes(), writes + 4, "page {page}");
        let place = *unit.erased().last().unwrap();
        assert_eq!(unit.place(place)[..2 * PAGE_BYTES], [0; 2 * PAGE_BYTES]);
        assert_eq!(state(&unit, 0).0, ready("B"));
    }
}

/// No mark can be written, so the deletion erases. The last erase fails and leaves the header of
/// the project readable, but the zeros after it hold.
#[test]
fn a_deletion_forgets_a_header_that_came_back_before_the_zeros() {
    let ready_to_erase = || {
        let mut unit = Unit::new(1);
        for number in 0..4 {
            unit.save(number, &named("A")).unwrap();
        }
        unit.kill_places(vec![4]);
        assert_eq!(unit.save(1, &named("B")), Err(SaveError::NoGoodPlace));
        unit.kill_places(Vec::new());
        unit
    };
    let mut unit = ready_to_erase();
    let copy = unit.place(0).clone();
    let before = unit.writes();
    unit.delete(0).unwrap();
    let writes = unit.writes() - before;
    let mut unit = ready_to_erase();
    assert_eq!(unit.place(0), &copy);
    unit.fail_after(writes - 1, Fault::Error);
    unit.set_place_after(writes, 0, copy);
    unit.delete(0).unwrap();
    assert_eq!(unit.erased().last(), Some(&0));
    assert_eq!(unit.writes(), before + writes + 2, "zeros over two pages");
    assert_eq!(state(&unit, 0).0, EMPTY);
}

/// A deletion that has to erase, because no mark can be written, does not begin to erase
/// after a refusal.
#[test]
fn a_deletion_does_not_erase_after_a_refusal() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let erased = unit.erased().len();
    unit.fail_after(ZEROS, Fault::Refused);
    assert_eq!(unit.delete(0), Err(DeleteError::FlashRefused));
    assert_eq!(unit.erased().len(), erased);
    assert_eq!(state(&unit, 0).0, ready("A"));
}

#[test]
fn the_first_save_after_a_start_always_writes() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    unit.start();
    let writes = unit.writes();
    unit.save(0, &named("A")).unwrap();
    assert!(unit.writes() > writes);
}

#[test]
fn a_copy_that_was_damaged_after_the_save_is_written_again() {
    for byte in [0, 256, 512] {
        let mut unit = Unit::new(1);
        unit.save(0, &named("A")).unwrap();
        unit.flip(0, byte);
        unit.save(0, &named("A")).unwrap();
        unit.start();
        assert_eq!(state(&unit, 0).0, ready("A"));
    }
}

#[test]
fn a_deletion_leaves_an_empty_slot_and_is_not_repeated() {
    let mut unit = Unit::new(1);
    unit.save(2, &named("A")).unwrap();
    unit.delete(2).unwrap();
    let writes = unit.writes();
    unit.delete(2).unwrap();
    assert_eq!(unit.writes(), writes);
    unit.start();
    assert_eq!(state(&unit, 2), (EMPTY, false, false));
    let fault = unit.load(2).unwrap_err().fault();
    assert_eq!(fault, LoadFault::EmptySlot);
}

#[test]
fn a_save_without_a_step_writes_nothing() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    let progress = unit.save_partly((0, None), &named("B"), 0);
    assert_eq!(progress, Ok(Progress::Working));
    assert_eq!(unit.writes(), writes);
    assert_eq!(state(&unit, 0).0, ready("A"));
}

/// Makes the steps of a write until it ends, and then `more` steps, which have to return the
/// same result.
fn drive<E: Copy + Debug + PartialEq>(
    mut step: impl FnMut() -> Result<Progress, E>,
    more: usize,
) -> Result<Progress, E> {
    let end = loop {
        let result = step();
        if result != Ok(Progress::Working) {
            break result;
        }
    };
    for _ in 0..more {
        assert_eq!(step(), end);
    }
    end
}

/// Ends a save in the first slot, and checks that more steps of it change nothing in the
/// flash.
fn end_save(unit: &Unit, project: &Project) -> Result<Progress, SaveError> {
    let end = |more| {
        let (mut unit, mut scratch) = (unit.clone(), Patch::new());
        let store = unit.store_mut();
        let save = store.save(slot(0), None, project, &CATALOGUE, &mut scratch);
        let Ok(SaveStart::Writing(mut save)) = save else {
            panic!("nothing to write");
        };
        (drive(|| save.step(), more), unit)
    };
    let ((result, ended), (_, stepped)) = (end(0), end(5));
    assert_same_flash(&ended, &stepped);
    result
}

/// Does the same with a deletion.
fn end_deletion(unit: &Unit) -> Result<Progress, DeleteError> {
    let end = |more| {
        let mut unit = unit.clone();
        let mut delete = unit.store_mut().delete(slot(0), None).unwrap();
        (drive(|| delete.step(), more), unit)
    };
    let ((result, ended), (_, stepped)) = (end(0), end(5));
    assert_same_flash(&ended, &stepped);
    result
}

fn assert_same_flash(ended: &Unit, stepped: &Unit) {
    assert_eq!(ended.writes(), stepped.writes());
    for place in 0..5 {
        assert!(ended.place(place) == stepped.place(place), "place {place}");
    }
}

#[test]
fn an_ended_save_writes_nothing_more() {
    let new = named("New");
    let mut unit = Unit::new(1);
    unit.save(0, &named("Old")).unwrap();
    assert_eq!(end_save(&unit, &new), Ok(Progress::Done));
    unit.fail_after(HEADER, Fault::Error);
    assert_eq!(end_save(&unit, &new), Err(SaveError::Flash));
    unit.fail_after(CONFIRMATION, Fault::WrongBit);
    assert_eq!(end_save(&unit, &new), Err(SaveError::Verify));
    unit.clear_fault();
    for (_, project) in refused_projects() {
        let result = end_save(&unit, &project);
        assert!(matches!(result, Err(SaveError::Refused(_))), "{result:?}");
    }

    for number in 1..4 {
        unit.save(number, &named("Other")).unwrap();
    }
    unit.break_places(vec![4]);
    assert_eq!(end_save(&unit, &new), Err(SaveError::NoGoodPlace));
}

#[test]
fn a_deletion_that_changes_nothing_is_not_done() {
    let mut unit = Unit::new(1);
    for number in 0..4 {
        unit.save(number, &named("Old")).unwrap();
    }
    unit.ignore_erases(vec![0, 1, 2, 3, 4]);
    unit.ignore_programs(vec![0, 1, 2, 3, 4]);
    for _ in 0..2 {
        assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
        assert_eq!(label(&unit.load(0).unwrap()), "Old");
    }
}

#[test]
fn an_erase_that_changes_nothing_ends_a_save() {
    let mut unit = Unit::new(1);
    for name in ["First", "Second", "Third", "Fourth", "Fifth"] {
        unit.save(0, &named(name)).unwrap();
    }
    unit.ignore_erases(vec![0]);
    assert_eq!(unit.save(0, &named("Sixth")), Err(SaveError::Flash));
    assert_eq!(label(&unit.load(0).unwrap()), "Fifth");
    unit.save(0, &named("Sixth")).unwrap();
    assert_eq!(label(&unit.load(0).unwrap()), "Sixth");
}

#[test]
fn an_ended_deletion_writes_nothing_more() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    assert_eq!(end_deletion(&unit), Ok(Progress::Done));
    unit.fail_after(ZEROS + 2, Fault::Error);
    assert_eq!(end_deletion(&unit), Err(DeleteError::Flash));
    unit.clear_fault();

    for number in 1..4 {
        unit.save(number, &named("Other")).unwrap();
    }
    unit.break_places(vec![4]);
    assert_eq!(end_deletion(&unit), Ok(Progress::Done));
    unit.kill_places(vec![4]);
    assert_eq!(end_deletion(&unit), Err(DeleteError::NotErased));
}

/// Projects that [`Project`] can hold and no load takes, each with the fault.
fn refused_projects() -> Vec<(LoadFault, Project)> {
    let mut fixed = named("Refused");
    let insert = Place::Insert(InsertIndex::new(0).unwrap());
    add_module(&mut fixed, 0, insert, &FILTER);
    let parameter = fixed.patches()[0].parameter(insert, 7).unwrap();
    let lane = LaneSettings::new(parameter, Interpolation::Hold, PhantomStep::Wrap);
    let lane = Edit::Lane(clip(0, 0), LaneIndex::new(0).unwrap(), Some(lane));
    edit(&mut fixed, lane);
    let mut unknown = named("Refused");
    add_module(&mut unknown, 0, insert, &UNKNOWN);
    let mut twice = named("Refused");
    for on in [0, 3] {
        add_module(&mut twice, on, Place::Instrument, &SAMPLER);
    }
    vec![
        (LoadFault::RefusedLane, fixed),
        (LoadFault::UnknownModule, unknown),
        (LoadFault::TooManyTracks, twice),
    ]
}

const fn one_parameter(number: u8) -> [Descriptor; 1] {
    let curve = Curve::Linear { min: 0.0, max: 1.0 };
    [Descriptor::new(
        number,
        "Value",
        ValueUnit::Percent,
        curve,
        Norm::ZERO,
    )]
}

/// Returns a project whose first insert is `last`. No catalogue would accept its modules.
fn oversized(last: &'static ModuleDescriptor) -> Project {
    static LONGEST: ModuleDescriptor =
        ModuleDescriptor::declare(ModuleKind::new(98), &one_parameter(254));
    let mut project = Project::new();
    project
        .shared_mut()
        .fill(SharedModule::new(&LONGEST).unwrap());
    for on in 0..4 {
        for number in 0..3 {
            add_module(&mut project, on, insert(number), &LONGEST);
        }
    }
    add_module(&mut project, 0, insert(0), last);
    for (place, count) in [(0, 128), (1, 128), (2, 128), (3, 78)] {
        for number in 0..count {
            let note = note(number / 8, number % 8);
            edit(&mut project, Edit::Note(clip(0, place), note));
        }
    }
    let parameter = project.patches()[0].parameter(insert(1), 254).unwrap();
    let lane = LaneSettings::new(parameter, Interpolation::Hold, PhantomStep::Wrap);
    let lane = Edit::Lane(clip(0, 0), LaneIndex::new(0).unwrap(), Some(lane));
    edit(&mut project, lane);
    project
}

#[test]
fn a_body_of_more_than_15_872_bytes_is_too_large() {
    static FITTING: ModuleDescriptor =
        ModuleDescriptor::declare(ModuleKind::new(97), &one_parameter(251));
    static TOO_LONG: ModuleDescriptor =
        ModuleDescriptor::declare(ModuleKind::new(97), &one_parameter(252));
    let fitting = oversized(&FITTING);
    assert_eq!(body_of(&stored(&fitting)).len(), 15_872);
    let mut unit = Unit::new(1);
    let error = unit.save(0, &fitting).unwrap_err();
    assert!(matches!(error, SaveError::Refused(_)), "{error}");

    let too_long = oversized(&TOO_LONG);
    let mut bytes = [0x5a; PLACE_BYTES];
    assert!(!write_copy(&too_long, slot(0), NonZeroU32::MIN, &mut bytes));
    assert_eq!(bytes, [0x5a; PLACE_BYTES]);
    let writes = unit.writes();
    assert_eq!(unit.save(0, &too_long), Err(SaveError::TooLarge));
    assert_eq!(unit.writes(), writes);
}

/// A module that the catalogue does not have.
static UNKNOWN: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(99), &[]);

#[test]
fn a_save_that_no_load_would_take_names_the_fault_and_writes_nothing() {
    for (fault, project) in refused_projects() {
        let mut unit = Unit::new(1);
        for number in 0..4 {
            unit.save(number, &named("Old")).unwrap();
        }
        unit.save(0, &named("New")).unwrap();
        unit.flip(4, 512);
        let writes = unit.writes();
        let error = unit.save(1, &named("B")).unwrap_err();
        let SaveError::DamagedCopy(copy) = error else {
            panic!("another error than a damaged copy");
        };
        for number in 0..4 {
            let result = unit.save_partly((number, Some(copy)), &project, usize::MAX);
            let SaveError::Refused(error) = result.unwrap_err() else {
                panic!("another error than a refusal");
            };
            assert_eq!(error.fault(), fault);
            assert!(error.position().is_some());
        }
        assert_eq!(unit.writes(), writes);
        unit.start();
        assert_eq!(state(&unit, 0), (ready("Old"), true, false));
    }
}

#[test]
fn a_refused_save_does_not_make_the_store_forget_its_last_write() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    for (_, project) in refused_projects() {
        unit.save(0, &project).unwrap_err();
    }
    let writes = unit.writes();
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.writes(), writes);
}

/// Fills every place but one: three projects, and a newer copy of the second one that is
/// damaged. A write in the first slot takes the last place.
fn with_one_place_left() -> Unit {
    let mut unit = Unit::new(1);
    for (number, name) in [(1, "B"), (2, "Old C"), (3, "D"), (2, "New C")] {
        unit.save(number, &named(name)).unwrap();
    }
    unit.flip(3, 512);
    unit
}

#[test]
fn a_save_without_room_does_not_make_the_store_forget_its_last_write() {
    let mut unit = with_one_place_left();
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    let error = unit.save(1, &named("New B")).unwrap_err();
    assert!(matches!(error, SaveError::DamagedCopy(_)), "{error}");
    let error = unit.delete(1).unwrap_err();
    assert!(matches!(error, DeleteError::DamagedCopy(_)), "{error}");
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.writes(), writes);
}

#[test]
fn a_save_without_room_does_not_make_the_store_forget_its_last_deletion() {
    let mut unit = with_one_place_left();
    unit.delete(0).unwrap();
    let writes = unit.writes();
    let error = unit.save(1, &named("New B")).unwrap_err();
    assert!(matches!(error, SaveError::DamagedCopy(_)), "{error}");
    unit.delete(0).unwrap();
    assert_eq!(unit.writes(), writes);
}

#[test]
fn a_save_without_a_number_left_does_not_make_the_store_forget_its_last_write() {
    let mut unit = Unit::new(1);
    let mut image = Image::of(&Project::new());
    (image.slot, image.sequence) = (1, u32::MAX);
    unit.set_place(0, image.bytes());
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    let error = unit.save(1, &named("B")).unwrap_err();
    assert_eq!(error, SaveError::SequenceExhausted);
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.writes(), writes);
}

#[test]
fn saves_take_turns_on_the_free_places() {
    let mut unit = Unit::new(1);
    for name in ["A", "B", "C", "D", "E", "F"] {
        unit.save(0, &named(name)).unwrap();
    }
    let order = &unit.erased()[PLACES..];
    assert_eq!(order, [0, 1, 2, 3, 4, 0]);
}

#[test]
fn a_damaged_newer_copy_shows_the_older_one() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("Old")).unwrap();
    unit.save(0, &named("New")).unwrap();
    unit.flip(1, 512);
    unit.start();
    assert_eq!(state(&unit, 0), (ready("Old"), true, false));
    assert_eq!(label(&unit.load(0).unwrap()), "Old");
}

#[test]
fn a_slot_without_a_sound_copy_is_damaged_and_keeps_its_checksum() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("Only")).unwrap();
    unit.flip(0, 512);
    unit.start();
    let damaged = (SlotContent::Damaged, ready("Only").1);
    assert_eq!(state(&unit, 0), (damaged, false, false));
    let fault = unit.load(0).unwrap_err().fault();
    assert_eq!(fault, LoadFault::Damaged);

    unit.protect(vec![0]);
    for number in 1..4 {
        unit.save(number, &named("Other")).unwrap();
    }
    unit.save(1, &named("More")).unwrap();
    assert_eq!(state(&unit, 0).0, damaged);
}

#[test]
fn an_unconfirmed_copy_shows_an_interruption() {
    let mut unit = Unit::new(1);
    unit.fail_after(2 * PLACES + CONFIRMATION, Fault::CutBefore);
    unit.save(0, &named("First")).unwrap_err();
    unit.start();
    assert_eq!(state(&unit, 0), (ready("First"), false, true));

    unit.save(0, &named("Second")).unwrap();
    unit.fail_after(CONFIRMATION, Fault::CutBefore);
    unit.save(0, &named("Third")).unwrap_err();
    unit.start();
    assert_eq!(state(&unit, 0), (ready("Second"), false, true));
}

#[test]
fn both_flags_can_be_set_at_once() {
    let mut unit = Unit::new(1);
    let copy = |sequence, name: &str| {
        let mut image = Image::of(&named(name));
        image.sequence = sequence;
        image.bytes()
    };
    unit.set_place(0, copy(1, "Old"));
    unit.set_place(1, copy(2, "Broken"));
    unit.flip(1, 512);
    unit.set_place(2, copy(3, "Cut"));
    unit.flip(2, 256);
    unit.start();
    assert_eq!(state(&unit, 0), (ready("Old"), true, true));
}

#[test]
fn a_project_of_a_newer_firmware_is_shown_and_never_overwritten() {
    let mut unit = Unit::new(1);
    let mut image = Image::of(&named("Later"));
    image.version = 2;
    unit.set_place(3, image.bytes());
    unit.protect(vec![3]);
    unit.start();
    assert_eq!(state(&unit, 0).0, ready("Later"));
    let fault = unit.load(0).unwrap_err().fault();
    assert_eq!(fault, LoadFault::NewerVersion);
    for round in 0..4 {
        for number in 1..4 {
            let name = ["A", "B", "C", "D"][round];
            unit.save(number, &named(name)).unwrap();
        }
    }
    assert_eq!(unit.place(3), &image.bytes());
}

#[test]
fn a_new_save_is_newer_than_every_copy_with_a_valid_header() {
    let mut unit = Unit::new(1);
    let mut image = Image::of(&Project::new());
    image.sequence = 700;
    unit.set_place(2, image.bytes());
    unit.flip(2, 512);
    unit.start();
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.place(3)[8..12], 701_u32.to_le_bytes());
}

#[test]
fn a_header_that_changes_after_the_scan_is_damaged() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let mut image = Image::of(&Project::new());
    image.sequence = 2;
    unit.set_place(0, image.bytes());
    let fault = unit.load(0).unwrap_err().fault();
    assert_eq!(fault, LoadFault::Damaged);
}

/// A flash whose bytes change after a number of reads.
struct Unstable {
    flash: [Unit; 2],
    reads: Cell<usize>,
    /// The number of the first read that returns other bytes.
    changes_at: Cell<usize>,
}

impl ProjectFlash for Unstable {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let is_changed = self.reads.get() >= self.changes_at.get();
        self.reads.set(self.reads.get() + 1);
        self.flash[usize::from(is_changed)].place(place.number())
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

/// Changes the 4 bytes of the seed so that the body has the given checksum. Each bit
/// of them flips a fixed set of bits of the checksum, which gives 32 linear equations.
fn forge(body: &mut [u8], checksum: u32) {
    const SEED: usize = 4 + 7;
    let present = crc(body);
    let mut rows: Vec<(u32, u32)> = Vec::new();
    let reduce = |rows: &[(u32, u32)], mut row: (u32, u32)| {
        for (change, bits) in rows {
            if row.0 ^ change < row.0 {
                row = (row.0 ^ change, row.1 ^ bits);
            }
        }
        row
    };
    for bit in 0..32 {
        let byte = SEED + bit / 8;
        body[byte] ^= 1 << (bit % 8);
        let row = reduce(&rows, (crc(body) ^ present, 1 << bit));
        body[byte] ^= 1 << (bit % 8);
        rows.push(row);
        rows.sort_unstable_by(|first, second| second.cmp(first));
    }
    let (rest, bits) = reduce(&rows, (checksum ^ present, 0));
    assert_eq!(rest, 0);
    for (byte, bits) in body[SEED..].iter_mut().zip(bits.to_le_bytes()) {
        *byte ^= bits;
    }
}

#[test]
fn a_flash_that_reads_differently_leaves_an_empty_project() {
    let mut sound = Unit::new(1);
    sound.save(0, &typical()).unwrap();
    let bytes = sound.place(0).clone();
    let length = body_of(&bytes).len();

    let mut other_body = bytes.clone();
    other_body[600] ^= 1;
    let mut other_header = bytes.clone();
    other_header[8] ^= 1;
    correct(&mut other_header);
    let mut wrong_record = bytes.clone();
    let body = &mut wrong_record[BODY..][..length];
    body[length - 1] = 0xff;
    forge(body, crc(body_of(&bytes)));
    assert_eq!(crc(body_of(&wrong_record)), crc(body_of(&bytes)));

    for changed in [other_body, other_header, wrong_record] {
        let other = Unit::new(1);
        other.set_place(0, changed);
        let store = Store::scan(Unstable {
            flash: [sound.clone(), other],
            reads: Cell::new(0),
            changes_at: Cell::new(usize::MAX),
        });
        let flash = store.flash();
        flash.changes_at.set(flash.reads.get() + 1);
        let mut project = largest();
        let mut scratch = Patch::new();
        let result = store.load(slot(0), &CATALOGUE, &mut scratch, &mut project);
        assert_eq!(result.unwrap_err().fault(), LoadFault::Unstable);
        assert_same(&project, &Project::new());
        assert_eq!(project.patches(), Project::new().patches());
    }
}

/// A body that changes in flash and keeps its checksum, but that no load would take.
#[test]
fn a_save_checks_the_body_that_flash_holds() {
    let project = typical();
    let mut other = Unit::new(1);
    other.save(0, &project).unwrap();
    let mut bytes = other.place(0).clone();
    let length = body_of(&bytes).len();
    let checksum = crc(body_of(&bytes));
    bytes[..BODY].fill(0xff);
    let body = &mut bytes[BODY..][..length];
    body[length - 1] = 0xff;
    forge(body, checksum);

    let mut unit = Unit::new(1);
    unit.set_place_after(other.writes() - 2, 0, bytes);
    let result = unit.save(0, &project);
    assert!(matches!(result, Err(SaveError::Refused(_))), "{result:?}");
    unit.start();
    assert_eq!(state(&unit, 0), (EMPTY, false, false));
}

#[test]
fn a_failed_load_changes_no_project() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    unit.flip(0, 512);
    unit.start();
    let mut project = typical();
    let mut scratch = Patch::new();
    let result = unit
        .store()
        .load(slot(0), &CATALOGUE, &mut scratch, &mut project);
    assert_eq!(result.unwrap_err().fault(), LoadFault::Damaged);
    assert_same(&project, &typical());
}

#[test]
fn every_slot_can_be_saved_again_while_all_are_full() {
    let mut unit = Unit::new(1);
    for round in ["First", "Second", "Third"] {
        let project = |number: u8| named(&format!("{round} {number}"));
        for number in 0..4 {
            unit.save(number, &project(number)).unwrap();
        }
        unit.start();
        for number in 0..4 {
            assert_same(&unit.load(number).unwrap(), &project(number));
        }
    }
}
