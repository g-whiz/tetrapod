//! Projects from the controls of the screens through the store into another session.

use core::{cell::Cell, num::NonZeroU32};

use vave_demo::{Frame, Keeper, KeeperMemory, RamFlash, write_project};
use vave_engine::chops::Chop;
use vave_mod::{ModulatorKind, Place, SlotIndex};
use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, Project, ProjectFlash, ProjectSlot,
    SectorIndex, write_copy,
};
use vave_seq::{ClipIndex, Command, Launch, TrackIndex};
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

/// Returns the bytes that a save would write.
fn stored(session: &Session) -> Box<[u8; PLACE_BYTES]> {
    let mut project = Box::new(Project::new());
    assert!(write_project(session, &mut project));
    let mut bytes = Box::new([0; PLACE_BYTES]);
    let slot = ProjectSlot::new(0).unwrap();
    assert!(write_copy(&project, slot, NonZeroU32::MIN, &mut bytes));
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
    assert!(write_project(&device.session, &mut project));
    assert!(vave_demo::open_project(&project, &mut other));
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
