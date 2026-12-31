//! Projects from the controls of the screens through the store into another session.

use core::{cell::Cell, num::NonZeroU32};

use vave_demo::{Frame, KeepError, Keeper, KeeperMemory, RamFlash, open_project, write_project};
use vave_engine::{CHANNEL, KIT, MIXER, chops::Chop};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, MacroIndex, Modulator, ModulatorKind, Norm, Patch,
    PatchChange, Place, SlotIndex, Source,
};
use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, Progress, Project, ProjectFlash,
    ProjectSlot, SectorIndex, SharedModule, Store, write_copy,
};
use vave_seq::{
    ClipIndex, Command, Key as MusicalKey, Launch, Mode, RecordSettings, TRACKS, TrackIndex,
};
use vave_ui::canvas::{Canvas, Colour, Pixels, ROWS, Unpacked, WIDTH};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Screen, Session, Time, fill_with_demo,
};

use crate::{SECOND, sound};

/// What a flash does with a write once it takes no more.
#[derive(Clone, Copy, Debug)]
enum Failure {
    Refuses,
    DoesNothing,
    /// The chip does it, and an error follows.
    Succeeds,
}

/// A flash that fails at every write after some.
struct TestFlash {
    flash: Box<RamFlash>,
    /// The number of writes that it still takes.
    writes: &'static Cell<u32>,
    failure: Failure,
}

impl TestFlash {
    fn write(
        &mut self,
        write: impl FnOnce(&mut RamFlash) -> Result<(), FlashError>,
    ) -> Result<(), FlashError> {
        if let Some(left) = self.writes.get().checked_sub(1) {
            self.writes.set(left);
            return write(&mut self.flash);
        }
        match self.failure {
            Failure::Refuses => return Err(FlashError::Refused),
            Failure::DoesNothing => {}
            Failure::Succeeds => write(&mut self.flash)?,
        }
        Err(FlashError::Failed)
    }
}

impl ProjectFlash for TestFlash {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        self.flash.bytes(place)
    }

    fn refresh(&mut self, _: FlashPlace) {}

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        self.write(|flash| flash.erase(place, sector))
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        self.write(|flash| flash.program(place, page, bytes))
    }
}

struct Device {
    keeper: Keeper<'static, TestFlash>,
    writes: &'static Cell<u32>,
    interface: Interface,
    session: Box<Session>,
    time: u32,
    steps: u32,
}

impl Device {
    /// Switches a device on, whose flash can hold projects.
    fn new(flash: Box<RamFlash>) -> Self {
        Self::with_failure(flash, Failure::Refuses)
    }

    fn with_failure(flash: Box<RamFlash>, failure: Failure) -> Self {
        let writes = Box::leak(Box::new(Cell::new(u32::MAX)));
        let flash = TestFlash {
            flash,
            writes,
            failure,
        };
        let memory = Box::leak(Box::new(KeeperMemory::new()));
        let mut keeper = Keeper::new(flash, memory);
        let mut interface = Interface::new();
        interface.set_asks_to_save(true);
        keeper.offer(&mut interface);
        let mut session = Box::new(Session::new());
        session.set_breaks(sound().breaks());
        Self {
            keeper,
            writes,
            interface,
            session,
            time: 0,
            steps: 0,
        }
    }

    fn send(&mut self, event: Event) {
        self.time += 1;
        let time = Time::from_millis(self.time);
        self.interface.handle(event, &mut self.session, time);
        let steps = &mut self.steps;
        self.keeper
            .serve(&mut self.interface, &mut self.session, |_, _| *steps += 1);
    }

    fn tap(&mut self, button: Button) {
        self.send(Event::Press(Control::Button(button)));
        self.send(Event::Release(Control::Button(button)));
    }

    fn turn(&mut self, knob: Knob, detents: i8) {
        self.send(Event::Turn(knob, detents));
    }

    fn select(&mut self, place: i8) {
        self.turn(Knob::Select, -4);
        self.turn(Knob::Select, place);
    }

    /// Returns whether SAVE has something to save.
    fn can_save(&self) -> bool {
        let time = Time::from_millis(self.time);
        let lights = self.interface.lights(&self.session, time);
        lights.is_on(Control::Button(Button::Save))
    }
}

/// Returns the project that a save would write.
fn project_of(session: &Session) -> Box<Project> {
    let mut project = Box::new(Project::new());
    write_project(session, &mut project).unwrap();
    project
}

/// Returns the bytes that a save would write.
fn stored(session: &Session) -> Box<[u8; PLACE_BYTES]> {
    bytes_of(&project_of(session))
}

fn bytes_of(project: &Project) -> Box<[u8; PLACE_BYTES]> {
    let mut bytes = Box::new([0; PLACE_BYTES]);
    let slot = ProjectSlot::new(0).unwrap();
    assert!(write_copy(project, slot, NonZeroU32::MIN, &mut bytes));
    bytes
}

/// Changes something on most screens of each track.
fn change_much(device: &mut Device) {
    fill_with_demo(&mut device.session).unwrap();
    let mut state = 7_u32;
    let mut random = |count: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) % count
    };
    let buttons = [
        Button::Edit,
        Button::Edit,
        Button::Sel,
        Button::Fx,
        Button::OctaveUp,
        Button::Env,
        Button::Seq,
        Button::Home,
    ];
    for round in 0..6_000 {
        if round % 60 == 0 {
            while device.interface.screen() != Screen::Overview {
                device.tap(Button::Home);
            }
            device.turn(Knob::Select, i8::try_from(random(4)).unwrap() - 1);
            continue;
        }
        let detents = i8::try_from(random(21)).unwrap() - 10;
        match random(12) {
            0 | 1 => {
                let button = buttons[random(8) as usize];
                if button != Button::Home || device.interface.screen() != Screen::Overview {
                    device.tap(button);
                }
            }
            2 => {
                let key = Control::Key(Key::white(u8::try_from(random(16)).unwrap()).unwrap());
                device.send(Event::Press(key));
                device.send(Event::Release(key));
            }
            3 => device.turn(Knob::Select, detents.signum()),
            4 => device.turn(Knob::Algorithm, detents.signum()),
            5 if detents == 0 => device.turn(Knob::Presets, 1),
            5 => {
                let lfo = Control::Button(Button::Lfo);
                device.send(Event::Press(lfo));
                device.turn(Knob::Algorithm, detents.signum());
                if detents % 3 == 0 {
                    device.tap(Button::Edit);
                } else {
                    device.turn(Knob::Two, detents);
                }
                device.send(Event::Release(lfo));
            }
            number => {
                let knobs = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
                device.turn(knobs[number as usize % 4], detents);
            }
        }
        if device.session.is_running() {
            device.tap(Button::Play);
        }
    }
}

/// Assigns a modulator to a value of the first insert effect of the first track.
fn move_an_effect(device: &mut Device) {
    while device.interface.screen() != Screen::Overview {
        device.tap(Button::Home);
    }
    device.select(0);
    device.tap(Button::Fx);
    device.turn(Knob::Select, -2);
    device.turn(Knob::Algorithm, -9);
    device.turn(Knob::Algorithm, 1);
    device.tap(Button::Edit);
    assert_eq!(device.interface.screen(), Screen::Insert);
    let lfo = Control::Button(Button::Lfo);
    device.send(Event::Press(lfo));
    for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
        device.turn(knob, 9);
    }
    device.send(Event::Release(lfo));
}

/// Returns what a second of the first clips sounds like, after a time in which the values of the
/// session reach the sound.
fn play(session: &Session) -> Vec<Frame> {
    let mut sound = sound();
    let mut session = Box::new(session.clone());
    sound.render(&mut session, &mut vec![[0; 2]; SECOND / 10]);
    for track in TrackIndex::all() {
        let launch = Launch::Start(ClipIndex::new(0).unwrap());
        session.command(Command::Launch(track, launch));
    }
    session.command(Command::Start);
    let mut frames = vec![[0; 2]; SECOND];
    sound.render(&mut session, &mut frames);
    assert!(!sound.take_refusal());
    frames
}

#[test]
fn a_saved_project_comes_back_after_the_device_was_off() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    assert_eq!(device.interface.screen(), Screen::Overview);
    change_much(&mut device);
    let used = |device: &Device| {
        let kinds = TrackIndex::all().flat_map(|track| device.session.effects().slots(track));
        let assigned = TrackIndex::all()
            .flat_map(|track| device.session.modulation().track(track).assignments())
            .flatten();
        let modulators = TrackIndex::all().flat_map(|track| {
            let modulators = device.session.modulation().track(track);
            SlotIndex::all().map(move |slot| modulators.get(slot).kind())
        });
        [
            kinds.filter(|(_, effect)| effect.kind().is_some()).count(),
            assigned.count(),
            modulators
                .filter(|kind| *kind != ModulatorKind::Lfo)
                .count(),
        ]
    };
    let used = used(&device);
    assert!(used.iter().all(|count| *count > 3), "{used:?}");
    let mut plain = Box::new(Session::new());
    fill_with_demo(&mut plain).unwrap();
    let settings = |session: &Session| {
        let chops = (0..16).map(|number| session.chops().get(number).map(Chop::settings));
        chops.collect::<Vec<_>>()
    };
    assert_ne!(settings(&device.session), settings(&plain));
    let hits =
        |session: &Session| [0, 16, 32, 48].map(|sample| session.sounds().kit().stored(sample));
    assert_ne!(hits(&device.session), hits(&plain));
    assert!(device.can_save());
    device.tap(Button::Save);
    assert!(!device.can_save(), "the save failed");
    assert!(device.steps > 4, "{} steps", device.steps);

    let mut later = Device::new(device.keeper.into_flash().flash);
    assert_eq!(later.interface.screen(), Screen::Projects);
    later.tap(Button::Sel);
    assert_eq!(later.interface.screen(), Screen::Overview);
    assert!(!later.can_save());
    let is_same = stored(&later.session) == stored(&device.session);
    assert!(is_same);
    let is_same = play(&device.session) == play(&later.session);
    assert!(is_same);
}

#[test]
fn modulators_that_move_the_mixer_and_an_effect_come_back() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    change_much(&mut device);
    move_an_effect(&mut device);
    let assigned = |session: &Session| {
        let tracks =
            TrackIndex::all().map(|track| *session.modulation().track(track).assignments());
        tracks.collect::<Vec<_>>()
    };
    let expected = assigned(&device.session);
    let is_moved = |is_place: fn(Place) -> bool| {
        let mut assignments = expected.iter().flatten().flatten();
        assignments.any(|assignment| is_place(assignment.target().0))
    };
    assert!(is_moved(|place| place == Place::Channel));
    assert!(is_moved(|place| matches!(place, Place::Insert(_))));
    device.tap(Button::Save);
    assert!(!device.can_save(), "the save failed");

    let mut later = Device::new(device.keeper.into_flash().flash);
    later.tap(Button::Sel);
    assert_eq!(later.interface.screen(), Screen::Overview);
    assert_eq!(assigned(&later.session), expected);
    let is_same = stored(&later.session) == stored(&device.session);
    assert!(is_same);
    let mut other = Box::new(later.session.clone());
    let mut project = Box::new(Project::new());
    write_project(&device.session, &mut project).unwrap();
    open_project(&project, &mut other).unwrap();
    let is_same = play(&other) == play(&later.session);
    assert!(is_same);
}

#[test]
fn the_list_at_the_start_waits_for_a_project() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    change_much(&mut device);
    device.tap(Button::Save);
    let saved = stored(&device.session);
    let mut later = Device::new(device.keeper.into_flash().flash);
    let home = Control::Button(Button::Home);
    later.send(Event::Press(home));
    later.time += 1_000;
    later.send(Event::Release(home));
    for button in [
        Button::Home,
        Button::Play,
        Button::Seq,
        Button::Fx,
        Button::Env,
        Button::Save,
        Button::Rec,
    ] {
        later.tap(button);
        assert_eq!(later.interface.screen(), Screen::Projects, "{button:?}");
    }
    assert!(!later.session.is_running());
    later.select(1);
    later.tap(Button::Sel);
    assert_eq!(later.interface.screen(), Screen::Overview);
    let empty = stored(&later.session);
    let is_same = empty == saved;
    assert!(!is_same);
    later.tap(Button::Home);
    later.select(0);
    later.tap(Button::Sel);
    let is_same = stored(&later.session) == saved;
    assert!(is_same);
}

#[test]
fn a_flash_that_refuses_leaves_the_project_unsaved_until_it_works() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    fill_with_demo(&mut device.session).unwrap();
    device.turn(Knob::One, 1);
    device.writes.set(3);
    device.tap(Button::Save);
    assert!(device.can_save());
    device.tap(Button::Home);
    device.select(1);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::SaveQuestion);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Projects);
    assert!(device.can_save(), "another project is open");
    device.writes.set(u32::MAX);
    device.tap(Button::Save);
    assert!(!device.can_save());
}

#[test]
fn a_copy_and_a_deletion_last() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    fill_with_demo(&mut device.session).unwrap();
    device.turn(Knob::One, 1);
    device.tap(Button::Save);
    let saved = stored(&device.session);
    device.tap(Button::Home);
    device.tap(Button::Edit);
    assert_eq!(device.interface.screen(), Screen::ProjectActions);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Projects);
    device.select(0);
    device.tap(Button::Edit);
    device.turn(Knob::Select, 1);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::DeleteQuestion);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Projects);
    let is_same = stored(&device.session) == saved;
    assert!(!is_same);

    let mut later = Device::new(device.keeper.into_flash().flash);
    assert_eq!(later.interface.screen(), Screen::Projects);
    later.tap(Button::Sel);
    let is_same = stored(&later.session) == saved;
    assert!(is_same);
    later.tap(Button::Home);
    later.select(0);
    later.tap(Button::Edit);
    assert_eq!(later.interface.screen(), Screen::Projects, "it is empty");
}

#[test]
fn a_damaged_project_is_on_the_list_and_cannot_be_opened() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    fill_with_demo(&mut device.session).unwrap();
    device.turn(Knob::One, 1);
    device.tap(Button::Save);
    let mut flash = device.keeper.into_flash().flash;
    for place in FlashPlace::all() {
        let page = PageIndex::new(3).unwrap();
        flash.program(place, page, &[0; PAGE_BYTES]).unwrap();
    }
    let mut later = Device::new(flash);
    assert_eq!(later.interface.screen(), Screen::Projects);
    later.tap(Button::Sel);
    assert_eq!(later.interface.screen(), Screen::Projects);
    later.tap(Button::Edit);
    later.tap(Button::Sel);
    assert_eq!(later.interface.screen(), Screen::ProjectActions, "no copy");
    later.turn(Knob::Select, 1);
    later.tap(Button::Sel);
    later.tap(Button::Sel);
    let flash = later.keeper.into_flash().flash;
    let empty = Device::new(flash);
    assert_eq!(empty.interface.screen(), Screen::Overview);
}

/// Returns a flash with the same bytes.
fn copy_of(flash: &impl ProjectFlash) -> Box<RamFlash> {
    let mut copy = Box::new(RamFlash::new());
    for place in FlashPlace::all() {
        let (pages, _) = flash.bytes(place).as_chunks::<PAGE_BYTES>();
        for (number, bytes) in (0..).zip(pages) {
            let page = PageIndex::new(number).unwrap();
            copy.program(place, page, bytes).unwrap();
        }
    }
    copy
}

/// Returns for each place whether the list of projects shows a project there.
fn listed(device: &mut Device) -> [bool; 4] {
    if device.interface.screen() != Screen::Projects {
        device.tap(Button::Home);
    }
    assert_eq!(device.interface.screen(), Screen::Projects);
    [0, 1, 2, 3].map(|place| {
        device.select(place);
        let time = Time::from_millis(device.time);
        let lights = device.interface.lights(&device.session, time);
        lights.is_on(Control::Button(Button::Edit))
    })
}

/// Lets the flash fail at each write of a copy or a deletion in turn, and compares the list with
/// the one of a device that starts with the same flash.
fn check_list_after_a_failure(is_deletion: bool) {
    let mut saved = Device::new(Box::new(RamFlash::new()));
    fill_with_demo(&mut saved.session).unwrap();
    saved.turn(Knob::One, 1);
    saved.tap(Button::Save);
    let saved = saved.keeper.into_flash().flash;
    let try_with = |writes: u32, failure: Failure| {
        let mut device = Device::with_failure(copy_of(&*saved), failure);
        device.tap(Button::Sel);
        assert_eq!(device.interface.screen(), Screen::Overview);
        device.tap(Button::Home);
        device.tap(Button::Edit);
        if is_deletion {
            device.turn(Knob::Select, 1);
            device.tap(Button::Sel);
            assert_eq!(device.interface.screen(), Screen::DeleteQuestion);
        }
        device.writes.set(writes);
        device.tap(Button::Sel);
        device
    };
    let needed = u32::MAX - try_with(u32::MAX, Failure::Refuses).writes.get();
    assert!(needed > 1, "it has to fail more than once");
    for failure in [Failure::Refuses, Failure::DoesNothing, Failure::Succeeds] {
        for writes in 0..needed {
            let mut device = try_with(writes, failure);
            let shown = listed(&mut device);
            let can_save = device.can_save();
            let flash = device.keeper.into_flash().flash;
            let stored = listed(&mut Device::new(flash));
            assert_eq!(shown, stored, "{failure:?} after {writes} writes");
            let is_kept = stored[0] || can_save || !is_deletion;
            assert!(
                is_kept,
                "{failure:?} after {writes} writes loses the session"
            );
        }
    }
}

#[test]
fn the_list_shows_what_a_failed_copy_has_left() {
    check_list_after_a_failure(false);
}

#[test]
fn the_list_shows_what_a_failed_deletion_has_left() {
    check_list_after_a_failure(true);
}

#[test]
fn a_project_that_is_damaged_later_shows_as_damaged_after_the_try_to_open_it() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    fill_with_demo(&mut device.session).unwrap();
    device.turn(Knob::One, 1);
    device.tap(Button::Save);
    device.tap(Button::Home);
    device.select(1);
    device.tap(Button::Sel);
    for place in FlashPlace::all() {
        let page = PageIndex::new(3).unwrap();
        let flash = &mut device.keeper.flash_mut().flash;
        flash.program(place, page, &[0; PAGE_BYTES]).unwrap();
    }
    device.tap(Button::Home);
    device.select(0);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Projects);
    device.tap(Button::Edit);
    let time = Time::from_millis(device.time);
    let lights = device.interface.lights(&device.session, time);
    let can_copy = lights.is_on(Control::Button(Button::Sel));
    assert!(!can_copy, "nothing can read it");
}

/// Returns for each card of the list of projects how many pixels show a fault in red.
fn faults_on_the_list(device: &mut Device) -> [usize; 4] {
    const RED: Colour = Colour::new(229, 72, 77);
    listed(device);
    let mut pixels: Pixels = [[0; WIDTH]; ROWS];
    let mut shapes = Unpacked::new();
    Canvas::new(&mut pixels, &mut shapes, 0).clear(RED);
    let red = pixels[0][0];
    let mut counts = [0; 4];
    let height = i16::try_from(ROWS).unwrap();
    for top in (0..240).step_by(ROWS) {
        let time = Time::from_millis(device.time);
        let canvas = &mut Canvas::new(&mut pixels, &mut shapes, top);
        device.interface.draw(canvas, &device.session, time);
        for (y, row) in (top..top + height).zip(&pixels) {
            for (x, pixel) in row.iter().enumerate() {
                if *pixel == red {
                    counts[usize::from(x >= WIDTH / 2) + 2 * usize::from(y >= 120)] += 1;
                }
            }
        }
    }
    counts
}

/// Returns a flash with a project in every place and two versions of the fourth one, and where
/// the newer one of them lies. If `is_deleted`, the version before it is a deletion.
fn with_a_newer_version(is_deleted: bool) -> (Box<RamFlash>, FlashPlace) {
    let mut device = Device::new(Box::new(RamFlash::new()));
    for place in 0..4 {
        listed(&mut device);
        device.select(place);
        device.tap(Button::Sel);
        assert_eq!(device.interface.screen(), Screen::Overview);
        fill_with_demo(&mut device.session).unwrap();
        device.turn(Knob::One, 1);
        device.tap(Button::Save);
        assert!(!device.can_save());
    }
    if is_deleted {
        delete(&mut device, 3);
        device.select(3);
        device.tap(Button::Sel);
        fill_with_demo(&mut device.session).unwrap();
    }
    let before = copy_of(&*device.keeper.flash_mut().flash);
    device.turn(Knob::One, 1);
    device.tap(Button::Save);
    assert!(!device.can_save());
    let flash = device.keeper.into_flash().flash;
    let is_new = |place: &FlashPlace| flash.bytes(*place) != before.bytes(*place);
    let place = FlashPlace::all().find(is_new).unwrap();
    (flash, place)
}

fn damage(flash: &mut RamFlash, place: FlashPlace) {
    let page = PageIndex::new(3).unwrap();
    flash.program(place, page, &[0; PAGE_BYTES]).unwrap();
}

/// Returns a device that starts with a damaged newer version of the fourth project.
fn with_a_damaged_version(is_deleted: bool) -> Device {
    let (mut flash, place) = with_a_newer_version(is_deleted);
    damage(&mut flash, place);
    Device::new(flash)
}

fn delete(device: &mut Device, place: i8) {
    listed(device);
    device.select(place);
    device.tap(Button::Edit);
    device.turn(Knob::Select, 1);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::DeleteQuestion);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Projects);
}

/// The damaged version takes the only free place. The sign of a failed save goes away after a second.
#[test]
fn the_list_shows_which_project_blocks_the_saves_and_deletes_it() {
    for is_deleted in [false, true] {
        let mut device = with_a_damaged_version(is_deleted);
        device.select(0);
        device.tap(Button::Sel);
        device.turn(Knob::One, 1);
        device.tap(Button::Save);
        assert!(device.can_save(), "the save has room");
        device.time += 1_100;
        let session = stored(&device.session);

        let [first, second, third, fourth] = faults_on_the_list(&mut device);
        assert_eq!([first, second, third], [0; 3]);
        assert!(fourth > 0, "nothing shows the reason");
        delete(&mut device, 3);
        assert_eq!(faults_on_the_list(&mut device), [0; 4]);

        device.select(0);
        device.tap(Button::Sel);
        device.tap(Button::Save);
        assert!(!device.can_save(), "the save still fails");
        let mut later = Device::new(device.keeper.into_flash().flash);
        assert_eq!(listed(&mut later), [true, true, true, false]);
        later.select(0);
        later.tap(Button::Sel);
        let is_same = stored(&later.session) == session;
        assert!(is_same);
    }
}

#[test]
fn a_failed_save_shows_what_has_been_damaged_since_the_start() {
    let (flash, place) = with_a_newer_version(false);
    let mut device = Device::new(flash);
    device.select(0);
    device.tap(Button::Sel);
    damage(&mut device.keeper.flash_mut().flash, place);
    device.turn(Knob::One, 1);
    device.tap(Button::Save);
    assert!(device.can_save(), "the save has room");
    device.time += 1_100;
    assert!(faults_on_the_list(&mut device)[3] > 0);
}

#[test]
fn a_save_over_a_damaged_newer_version_ends_the_fault() {
    let mut device = with_a_damaged_version(false);
    assert!(faults_on_the_list(&mut device)[3] > 0);
    device.select(3);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Overview);
    assert!(faults_on_the_list(&mut device)[3] > 0, "it is open");
    device.tap(Button::Sel);
    device.turn(Knob::One, 2);
    assert!(device.can_save());
    device.tap(Button::Save);
    assert!(!device.can_save());
    assert_eq!(faults_on_the_list(&mut device), [0; 4]);
}

/// Returns whether a project is refused, or a save after it writes the same bytes.
fn is_refused_or_kept(project: &Project) -> (bool, bool) {
    let mut session = Box::new(Session::new());
    if open_project(project, &mut session).is_err() {
        return (true, true);
    }
    (false, stored(&session) == bytes_of(project))
}

/// Returns a value that differs from the present one also in the stored form.
fn other_value(curve: Curve, present: Norm) -> Norm {
    match curve {
        Curve::Choices(names) => {
            let count = u8::try_from(names.len()).unwrap();
            Norm::for_choice((present.choice(count) + 1) % count, count)
        }
        _ if present == Norm::ONE => Norm::saturating(present.steps() - 1),
        _ => Norm::saturating(present.steps() ^ 1),
    }
}

/// Every parameter of every module in the patches of a project.
fn parameters(patch: &Patch) -> Vec<(Place, u8, Curve)> {
    let inserts = vave_mod::InsertIndex::all().map(Place::Insert);
    let slots = SlotIndex::all().map(Place::Slot);
    [Place::NoteEffects, Place::Instrument, Place::Channel]
        .into_iter()
        .chain(inserts)
        .chain(slots)
        .flat_map(|place| {
            patch
                .parameters(place)
                .map(move |(descriptor, _)| (place, descriptor.number(), descriptor.curve()))
        })
        .collect()
}

#[test]
fn the_values_of_the_macros_come_back() {
    let mut session = Box::new(Session::new());
    fill_with_demo(&mut session).unwrap();
    let mut project = project_of(&session);
    let value = |track: TrackIndex, number: u8| {
        Norm::saturating(100 * u16::from(track.number()) + u16::from(number) + 1)
    };
    for (track, patch) in TrackIndex::all().zip(project.parts_mut().1) {
        for number in 0..4 {
            let parameter = patch.parameter(Place::Channel, number).unwrap();
            let change = PatchChange::Base(parameter, value(track, number));
            patch.apply(&change).unwrap();
        }
    }
    open_project(&project, &mut session).unwrap();
    for track in TrackIndex::all() {
        let expected = [0, 1, 2, 3].map(|number| value(track, number));
        assert_eq!(session.modulation().track(track).macros(), &expected);
    }
    let is_same = stored(&session) == bytes_of(&project);
    assert!(is_same);
}

#[test]
fn each_mode_and_unison_of_a_synthesizer_comes_back() {
    let mut session = Box::new(Session::new());
    fill_with_demo(&mut session).unwrap();
    let mut tracks = 0;
    for track in TrackIndex::all() {
        if session.sounds().synthesizer(track).is_none() {
            continue;
        }
        tracks += 1;
        for (mode, unison) in (0..2).flat_map(|mode| (0..4).map(move |unison| (mode, unison))) {
            let wanted = [
                (14, Norm::for_choice(mode, 2)),
                (21, Norm::for_choice(unison, 4)),
            ];
            let mut project = project_of(&session);
            let patch = &mut project.parts_mut().1[usize::from(track.number())];
            for (number, value) in wanted {
                let parameter = patch.parameter(Place::Instrument, number).unwrap();
                patch.apply(&PatchChange::Base(parameter, value)).unwrap();
            }
            open_project(&project, &mut session).unwrap();
            let sound = session.sounds().synthesizer(track).unwrap();
            assert_eq!(
                wanted.map(|(number, _)| sound.stored(number)),
                wanted.map(|(_, value)| value)
            );
            assert!(
                stored(&session) == bytes_of(&project),
                "{track:?} {mode} {unison}"
            );
        }
    }
    assert!(tracks > 1, "{tracks} synthesizers");
}

/// Returns a change of a patch after which no screen shows all of it.
type Change = fn(&Patch) -> PatchChange;

#[test]
fn a_project_that_no_screen_can_show_is_refused_and_changes_nothing() {
    let changes: [(&str, Change); 3] = [
        ("another instrument", |_| {
            PatchChange::Module(Place::Instrument, Some(&KIT))
        }),
        ("an unknown insert", |_| {
            let insert = vave_mod::InsertIndex::new(0).unwrap();
            PatchChange::Module(Place::Insert(insert), Some(&CHANNEL))
        }),
        ("an unknown connection", |patch| {
            let level = patch.parameter(Place::Channel, 4).unwrap();
            let connection = Connection::new(Source::NoteLevel, level, Amount::new(5).unwrap());
            PatchChange::Connection(ConnectionIndex::new(0).unwrap(), Some(connection))
        }),
    ];
    let mut session = Box::new(Session::new());
    fill_with_demo(&mut session).unwrap();
    let before = stored(&session);
    let empty = project_of(&Session::new());
    for (what, change) in changes {
        let mut project = empty.clone();
        let patch = &mut project.parts_mut().1[1];
        let change = change(patch);
        patch.apply(&change).unwrap();
        let opened = open_project(&project, &mut session);
        assert_eq!(opened, Err(KeepError::NotShown), "{what}");
        let is_same = stored(&session) == before;
        assert!(is_same, "{what}");
    }
}

#[test]
fn a_failed_request_tells_why_until_the_next_one_works() {
    for (failure, reason) in [
        (Failure::Refuses, KeepError::FlashRefused),
        (Failure::DoesNothing, KeepError::NoGoodPlace),
    ] {
        let mut device = Device::with_failure(Box::new(RamFlash::new()), failure);
        fill_with_demo(&mut device.session).unwrap();
        device.turn(Knob::One, 1);
        device.writes.set(0);
        device.tap(Button::Save);
        assert_eq!(device.keeper.last_error(), Some(reason), "{failure:?}");
        device.writes.set(u32::MAX);
        device.time += 1_100;
        device.tap(Button::Save);
        assert_eq!(device.keeper.last_error(), None, "{failure:?}");
    }
}

#[test]
fn the_caller_gets_a_turn_only_between_two_steps_of_a_write() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    fill_with_demo(&mut device.session).unwrap();
    device.turn(Knob::One, 1);
    device.tap(Button::Save);
    let mut flash = device.keeper.into_flash().flash;
    let mut device = Device::new(copy_of(&*flash));
    let mut store = Store::scan(&mut *flash);
    let mut delete = store.delete(ProjectSlot::new(0).unwrap(), None).unwrap();
    let mut steps = 1;
    while delete.step().unwrap() == Progress::Working {
        steps += 1;
    }
    device.tap(Button::Edit);
    device.turn(Knob::Select, 1);
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::DeleteQuestion);
    device.steps = 0;
    device.tap(Button::Sel);
    assert_eq!(device.interface.screen(), Screen::Projects);
    assert_eq!(device.steps, steps - 1);
}

#[test]
fn no_value_of_a_project_that_opens_is_lost_at_the_next_save() {
    let mut device = Device::new(Box::new(RamFlash::new()));
    change_much(&mut device);
    let mut lost = Vec::new();
    let mut kept = 0;
    let mut check = |project: &Project, what: String| match is_refused_or_kept(project) {
        (_, false) => lost.push(what),
        (is_refused, true) => kept += u32::from(!is_refused),
    };
    for track in 0..TRACKS {
        for (place, number, curve) in parameters(&project_of(&device.session).patches()[track]) {
            let mut project = project_of(&device.session);
            let patch = &mut project.parts_mut().1[track];
            let parameter = patch.parameter(place, number).unwrap();
            let value = other_value(curve, patch.base(parameter));
            patch.apply(&PatchChange::Base(parameter, value)).unwrap();
            check(&project, format!("{place:?} {number} of track {track}"));
        }
    }
    for descriptor in MIXER.parameters() {
        let mut project = project_of(&device.session);
        let mixer = &mut project.shared_mut()[0];
        let number = descriptor.number();
        let value = other_value(descriptor.curve(), mixer.value(number).unwrap());
        mixer.set(number, value).unwrap();
        check(&project, format!("{number} of the mixer"));
    }
    for place in 1..vave_project::SHARED_PLACES {
        let mut project = project_of(&device.session);
        project.shared_mut()[place] = SharedModule::new(&CHANNEL).unwrap();
        check(&project, format!("shared place {place}"));
    }
    for track in [0, 1] {
        let mut project = project_of(&device.session);
        let effects = PatchChange::Module(Place::NoteEffects, Some(&vave_seq::MELODIC_EFFECTS));
        project.parts_mut().1[track].apply(&effects).unwrap();
        check(&project, format!("the note effects of track {track}"));
    }
    let slot = SlotIndex::new(0).unwrap();
    let macros = Source::Macro(MacroIndex::new(0).unwrap());
    for track in 0..TRACKS {
        for (source, scaling) in [
            (macros, None),
            (Source::NoteLevel, None),
            (Source::KeyTracking, None),
            (Source::NoteRandom, None),
            (Source::Slot(slot), Some(macros)),
        ] {
            let mut project = project_of(&device.session);
            let patch = &mut project.parts_mut().1[track];
            let level = patch.parameter(Place::Channel, 4).unwrap();
            let mut connection = Connection::new(source, level, Amount::new(5).unwrap());
            if let Some(scaling) = scaling {
                connection = connection.scaled_by(scaling);
            }
            let index = ConnectionIndex::new(0).unwrap();
            let change = PatchChange::Connection(index, Some(connection));
            patch.apply(&change).unwrap();
            check(
                &project,
                format!("{source:?} by {scaling:?} on track {track}"),
            );
        }
        for kind in ModulatorKind::ALL {
            let mut project = project_of(&device.session);
            let patch = &mut project.parts_mut().1[track];
            for index in ConnectionIndex::all() {
                let change = PatchChange::Connection(index, None);
                patch.apply(&change).unwrap();
            }
            let modulator = Some(Modulator::new(kind));
            patch.apply(&PatchChange::Slot(slot, modulator)).unwrap();
            check(&project, format!("{modulator:?} on track {track}"));
        }
    }
    let mut project = project_of(&device.session);
    let settings = project.settings_mut();
    *settings = settings.with_mode(MusicalKey::new(2).unwrap(), Mode::Dorian);
    check(&project, "the key and the mode".to_owned());
    let mut project = project_of(&device.session);
    for bits in 0..8 {
        let settings = project.settings_mut();
        *settings = settings.with_record_settings(RecordSettings::from_bits(bits).unwrap());
        check(&project, format!("the settings {bits} of a recording"));
    }
    assert!(lost.is_empty(), "lost: {lost:#?}");
    assert!(kept > 350, "only {kept} values are kept");
}

#[test]
fn a_new_project_does_not_get_the_key_of_the_one_before() {
    let mut session = Box::new(Session::new());
    let empty = stored(&session);
    let mut project = project_of(&session);
    let settings = project.settings_mut();
    *settings = settings.with_mode(MusicalKey::new(2).unwrap(), Mode::Dorian);
    open_project(&project, &mut session).unwrap();
    session.open_empty();
    let is_empty = stored(&session) == empty;
    assert!(is_empty);
}
