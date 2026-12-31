use core::cell::Cell;

use vave_app::{
    App, BLOCK_FRAMES, Block, Cores, Input, Keeper, KeeperMemory, OneCore, PacketKind, RamFlash,
    Region, Storage, Time,
};

pub(crate) const PLAY: u8 = 39;
/// The colour of a lost track, as the display gets it.
const RED: [u8; 2] = 0xe249_u16.to_be_bytes();
/// The ticks of the 24 MHz crystal that a block lasts.
#[cfg(feature = "load-report")]
const BLOCK_TICKS: u32 = 139_264;

thread_local! {
    static TICKS: Cell<u32> = const { Cell::new(0) };
    /// The ticks that pass between two reads of the clock.
    pub(crate) static PACE: Cell<u32> = const { Cell::new(7) };
}

fn ticks() -> u32 {
    TICKS.set(TICKS.get().wrapping_add(PACE.get()));
    TICKS.get()
}

pub(crate) fn new_app() -> App {
    App::new(Box::leak(Box::new(Storage::new())), ticks)
}

pub(crate) fn tap(app: &mut App, number: u8, now: Time) {
    for kind in [PacketKind::Press, PacketKind::Release] {
        let input = Input::from_packet([kind as u8, number, 0, 0]).unwrap();
        app.take(input, now);
    }
}

pub(crate) fn loudest(app: &mut App, blocks: usize) -> u32 {
    let mut block: Block = [[0; 2]; BLOCK_FRAMES];
    let mut loudest = 0;
    for _ in 0..blocks {
        app.render(&mut block, &mut OneCore);
        let sizes = block.iter().flatten().map(|sample| sample.unsigned_abs());
        loudest = loudest.max(sizes.max().unwrap());
    }
    loudest
}

/// Renders until the output is silent, and then carries out the request for a project.
fn serve(app: &mut App, projects: &mut Keeper<'_, &mut RamFlash>) {
    let mut blocks = 0;
    while !app.serve_projects(projects, |_| ()) {
        loudest(app, 1);
        blocks += 1;
        assert!(blocks < 10, "the request is never carried out");
    }
    assert!(blocks > 1, "the output may still play");
    assert!(
        !app.serve_projects(projects, |_| ()),
        "nothing is left to do"
    );
}

/// Draws until the picture is complete, and returns the number of its regions.
pub(crate) fn draw(app: &mut App, now: Time) -> usize {
    let mut regions = 0;
    draw_each(app, now, |_| regions += 1);
    regions
}

/// Draws until the picture is complete, and passes on its regions.
fn draw_each(app: &mut App, now: Time, mut show: impl FnMut(Region<'_>)) {
    let steps = (0..2_000).take_while(|_| app.draw_next(now, &mut show));
    assert!(steps.count() < 2_000, "the picture never ends");
}

#[test]
fn the_song_plays_after_a_scene_is_started_and_not_before() {
    let mut app = new_app();
    assert!(app.has_whole_demo());
    assert_eq!(loudest(&mut app, 100), 0);
    app.play_demo(Time::from_millis(1));
    assert!(loudest(&mut app, 400) > 1 << 18);
    app.take(Input::Volume(0.0), Time::from_millis(2));
    loudest(&mut app, 100);
    assert_eq!(loudest(&mut app, 100), 0);
}

#[test]
fn the_reports_of_the_whole_demo_tell_no_fault() {
    let mut app = new_app();
    app.play_demo(Time::from_millis(1));
    loudest(&mut app, 400);
    assert!(!app.take_refusal());
    assert_eq!(app.take_load().values[2..], [0; 2]);
}

#[cfg(not(feature = "measurement"))]
#[test]
fn a_second_start_of_the_demo_changes_nothing_without_the_measurement() {
    let mut app = new_app();
    app.play_demo(Time::from_millis(1));
    app.play_demo(Time::from_millis(2));
    assert!(loudest(&mut app, 400) > 1 << 18);
}

#[test]
fn samples_have_24_bits() {
    let mut app = new_app();
    app.play_demo(Time::from_millis(1));
    assert!(loudest(&mut app, 2_000) < 1 << 23);
}

#[test]
fn a_picture_is_drawn_once_in_40_ms_and_only_where_it_changed() {
    const FIRST_ROW_OF_THE_WATER: u16 = 216;
    let mut app = new_app();
    assert!(draw(&mut app, Time::from_millis(0)) >= 30);
    assert!(!app.draw_next(Time::from_millis(39), |_| {}));
    draw_each(&mut app, Time::from_millis(40), |region| {
        assert!(region.y() >= FIRST_ROW_OF_THE_WATER, "{}", region.y());
    });
}

/// The water is all that changes in the last three strips of the first screen.
#[cfg(feature = "load-report")]
#[test]
fn the_water_moves_and_is_neither_a_picture_nor_missing_in_the_load() {
    const FIRST_ROW: u16 = 216;
    let mut app = new_app();
    draw(&mut app, Time::from_millis(0));
    app.play_demo(Time::from_millis(1));
    draw(&mut app, Time::from_millis(40));
    let mut regions = 0;
    for now in (2..=75).map(|picture| Time::from_millis(40 * picture)) {
        loudest(&mut app, 7);
        app.advance(now);
        loop {
            app.take_load();
            PACE.set(300);
            let mut is_water = false;
            let has_worked = app.draw_next(now, |region| is_water = region.y() >= FIRST_ROW);
            PACE.set(7);
            if !has_worked {
                break;
            }
            regions += usize::from(is_water);
            assert_eq!(app.take_load().values[1], 300);
        }
    }
    assert!(regions > 100, "{regions} regions of water");
    assert_eq!(app.take_load().pictures, 25);
}

/// A display that takes a millisecond for each step is busy for most of the time. A move that is
/// left out makes a gap of about 80 ms.
#[test]
fn the_water_never_skips_a_move_while_the_song_plays() {
    const FIRST_ROW: u16 = 224;
    const LONGEST_BREAK: u32 = 8;
    let mut app = new_app();
    draw(&mut app, Time::from_millis(0));
    app.play_demo(Time::from_millis(1));
    let (mut last, mut starts) = (0, Vec::new());
    for millis in 1..6_000 {
        let now = Time::from_millis(millis);
        if millis % 6 == 0 {
            loudest(&mut app, 1);
        }
        app.advance(now);
        app.draw_next(now, |region| {
            if region.y() >= FIRST_ROW {
                if millis > last + LONGEST_BREAK {
                    starts.push(millis);
                }
                last = millis;
            }
        });
    }
    starts.retain(|start| *start > 3_000);
    let gaps = starts.array_windows().map(|[one, two]| two - one);
    let longest = gaps.max().unwrap();
    assert!(longest < 60, "{longest} ms");
}

/// Returns the bytes of the parts that change.
fn picture(app: &mut App, now: Time) -> Vec<u8> {
    let mut bytes = Vec::new();
    while app.draw_next(now, |region: Region<'_>| {
        bytes.extend_from_slice(region.bytes());
    }) {}
    bytes
}

/// Opens the settings of the project with GLO and EDIT, and returns the bytes of the picture.
fn picture_with_battery(count: Option<u16>, is_host_connected: bool) -> Vec<u8> {
    const EDIT: u8 = 33;
    const GLO: u8 = 34;
    let mut app = new_app();
    for (kind, control) in [
        (PacketKind::Press, GLO),
        (PacketKind::Press, EDIT),
        (PacketKind::Release, EDIT),
        (PacketKind::Release, GLO),
    ] {
        let input = Input::from_packet([kind as u8, control, 0, 0]).unwrap();
        app.take(input, Time::from_millis(0));
    }
    for now in (0..20).map(|reading| Time::from_millis(100 * reading)) {
        app.set_battery(count, is_host_connected);
        app.advance(now);
    }
    picture(&mut app, Time::from_millis(2_000))
}

#[test]
fn the_battery_reaches_the_interface() {
    let full = picture_with_battery(Some(700), false);
    let is_same = [(Some(500), false), (None, false), (Some(700), true)]
        .map(|(count, is_connected)| picture_with_battery(count, is_connected) == full);
    assert_eq!(is_same, [false; 3]);
}

#[test]
fn the_projects_are_offered_and_saved() {
    const SAVE: u8 = 36;
    const HOME: u8 = 35;
    let start = Time::from_millis(0);
    let (mut flash, mut memory) = (Box::new(RamFlash::new()), Box::new(KeeperMemory::new()));
    let mut projects = Keeper::new(&mut *flash, &mut memory);
    let [mut app, mut without_list] = [new_app(), new_app()];
    assert!(app.offer_projects(&mut projects));
    let is_same = picture(&mut app, start) == picture(&mut without_list, start);
    assert!(is_same);
    let can_save = |app: &App| app.lights(start).unwrap().on[1] & 1 << (SAVE - 32) != 0;
    for app in [&mut app, &mut without_list] {
        app.take(
            Input::from_packet([PacketKind::Turn as u8, 3, 1, 0]).unwrap(),
            start,
        );
    }
    assert_eq!([can_save(&app), can_save(&without_list)], [true, false]);
    tap(&mut app, SAVE, start);
    serve(&mut app, &mut projects);
    assert!(!can_save(&app), "the change is not saved");
    let later = Time::from_millis(1_000);
    for app in [&mut app, &mut without_list] {
        tap(app, HOME, later);
    }
    let is_same = picture(&mut app, later) == picture(&mut without_list, later);
    assert!(!is_same, "HOME shows no list");
}

#[test]
fn between_two_steps_of_a_save_the_panel_and_the_display_go_on_and_nothing_is_obeyed() {
    const SAVE: u8 = 36;
    let start = Time::from_millis(0);
    let (mut flash, mut memory) = (Box::new(RamFlash::new()), Box::new(KeeperMemory::new()));
    let mut projects = Keeper::new(&mut *flash, &mut memory);
    let mut app = new_app();
    let packet = |kind: PacketKind, number, value| {
        Input::from_packet([kind as u8, number, value, 0]).unwrap()
    };
    assert!(app.offer_projects(&mut projects));
    app.take(packet(PacketKind::Turn, 3, 1), start);
    app.take(packet(PacketKind::Press, SAVE, 0), start);
    loudest(&mut app, 10);
    let (mut steps, mut regions, mut volumes) = (0, 0, 0);
    let is_served = app.serve_projects(&mut projects, |pause| {
        steps += 1;
        let now = Time::from_millis(steps * 40);
        pause.advance(now);
        for input in [
            packet(PacketKind::Release, SAVE, 0),
            packet(PacketKind::Turn, 3, 5),
            packet(PacketKind::Press, 2, 0),
            packet(PacketKind::Release, 2, 0),
        ] {
            assert!(pause.take(input, now).is_none());
        }
        volumes += u32::from(matches!(
            pause.take(Input::Volume(0.5), now),
            Some(Input::Volume(_))
        ));
        assert_ne!(pause.lights(now).on, [0; 2]);
        for _ in 0..40 {
            pause.draw_next(now, |_| regions += 1);
        }
    });
    assert!(is_served, "nothing was saved");
    assert_eq!((volumes, steps > 1, regions > 0), (steps, true, true));
    let is_dark = |app: &App| app.lights(start).unwrap().on[1] & 1 << (SAVE - 32) == 0;
    assert!(is_dark(&app), "a turn has changed the saved project");
    app.take(packet(PacketKind::Turn, 3, 5), start);
    assert!(!is_dark(&app));
}

#[test]
fn a_saved_project_can_be_chosen_at_the_next_start() {
    const SEL: u8 = 30;
    let start = Time::from_millis(0);
    let (mut flash, mut memory) = (Box::new(RamFlash::new()), Box::new(KeeperMemory::new()));
    let mut projects = Keeper::new(&mut *flash, &mut memory);
    let [mut app, mut later, mut empty] = [new_app(), new_app(), new_app()];
    let demo = picture(&mut app, start);
    let mut nothing = Box::new(RamFlash::new());
    let mut nothing_memory = Box::new(KeeperMemory::new());
    empty.choose_project(&mut Keeper::new(&mut *nothing, &mut nothing_memory));
    let is_same = picture(&mut empty, start) == demo;
    assert!(!is_same, "the demo song is still there");
    assert!(app.offer_projects(&mut projects));
    later.choose_project(&mut projects);
    tap(&mut later, SEL, start);
    serve(&mut later, &mut projects);
    let is_same = picture(&mut later, start) == demo;
    assert!(is_same, "the saved song is not open");
}

#[test]
fn a_knob_that_turns_all_the_time_does_not_stop_the_pictures() {
    const SELECT: u8 = 0;
    const PRESETS: u8 = 1;
    const EDIT: u8 = 33;
    let mut app = new_app();
    let send = |app: &mut App, kind: PacketKind, number: u8, detents: u8, now: Time| {
        let input = Input::from_packet([kind as u8, number, detents, 0]).unwrap();
        app.take(input, now);
    };
    let start = Time::from_millis(0);
    send(&mut app, PacketKind::Turn, SELECT, 1, start);
    tap(&mut app, EDIT, start);
    send(&mut app, PacketKind::Press, 0, 0, start);
    tap(&mut app, EDIT, start);
    send(&mut app, PacketKind::Release, 0, 0, start);
    draw(&mut app, start);
    let mut regions = 0;
    for (turn, detents) in (0..20).zip([1, 0xff].into_iter().cycle()) {
        for step in 0..100 {
            let now = Time::from_millis(100 + 100 * turn + step);
            if step == 0 {
                send(&mut app, PacketKind::Turn, PRESETS, detents, now);
            }
            app.draw_next(now, |_| regions += 1);
        }
    }
    assert!(regions > 100, "{regions} regions in 20 turns");
}

#[test]
fn the_light_of_play_is_on_without_the_song_and_flashes_with_it() {
    let mut app = new_app();
    let is_on = |app: &App| app.lights(Time::from_millis(0)).unwrap().on[1] & 1 << (PLAY - 32) != 0;
    assert!(is_on(&app));
    tap(&mut app, PLAY, Time::from_millis(0));
    let mut changes = 0;
    let mut was_on = true;
    for _ in 0..400 {
        loudest(&mut app, 1);
        changes += usize::from(is_on(&app) != was_on);
        was_on = is_on(&app);
    }
    assert!((11..=13).contains(&changes), "{changes} changes in 2.3 s");
}

#[cfg(feature = "load-report")]
#[test]
fn the_load_is_reported_by_the_second() {
    let mut app = new_app();
    app.note_block(BLOCK_TICKS / 2);
    app.note_block(BLOCK_TICKS / 4);
    app.give_way();
    app.advance(Time::from_millis(999));
    let report = app.take_load();
    assert_eq!((report.mean_permille, report.slowest_permille), (0, 500));
    app.note_block(BLOCK_TICKS / 4);
    draw(&mut app, Time::from_millis(999));
    app.advance(Time::from_millis(1_000));
    let report = app.take_load();
    assert_eq!((report.mean_permille, report.slowest_permille), (333, 250));
    assert_eq!((report.late_blocks, report.pictures), (1, 1));
    assert_eq!(report.blocks, 3);
    assert_eq!(app.take_load().slowest_permille, 0);

    app.advance(Time::from_millis(2_000));
    let report = app.take_load();
    assert_eq!((report.mean_permille, report.pictures), (0, 0));
    app.note_block(u32::MAX);
    assert_eq!(app.take_load().slowest_permille, 30_840);
}

#[cfg(feature = "load-report")]
#[test]
fn the_longest_input_and_the_longest_step_of_a_picture_are_reported() {
    let mut app = new_app();
    assert_eq!(app.take_load().values, [0; 4]);
    for pace in [100, 7] {
        PACE.set(pace);
        app.take(Input::Volume(0.5), Time::from_millis(0));
    }
    assert_eq!(app.take_load().values, [100, 0, 0, 0]);
    PACE.set(200);
    app.draw_next(Time::from_millis(0), |_| {});
    PACE.set(7);
    draw(&mut app, Time::from_millis(0));
    assert_eq!(app.take_load().values, [0, 200, 0, 0]);
    assert_eq!(app.take_load().values, [0; 4]);
}

#[test]
fn late_blocks_and_what_the_start_found_stay_in_every_report() {
    let mut app = new_app();
    app.note_start(7);
    app.give_way();
    app.give_way();
    for _ in 0..2 {
        let report = app.take_load();
        assert_eq!((report.late_blocks, report.values[3]), (2, 7));
    }
}

#[test]
fn a_late_block_takes_a_voice_from_the_pads() {
    let song = |late: usize| {
        let mut app = new_app();
        app.play_demo(Time::from_millis(1));
        for _ in 0..late {
            app.give_way();
        }
        let mut blocks = vec![[[0; 2]; BLOCK_FRAMES]; 400];
        for block in &mut blocks {
            app.render(block, &mut OneCore);
        }
        blocks
    };
    let (whole, thinner) = (song(0), song(3));
    assert!(thinner.iter().flatten().any(|frame| *frame != [0; 2]));
    let is_same = whole == thinner;
    assert!(!is_same);
    let keeps_one_voice = thinner == song(9);
    assert!(keeps_one_voice);
}

/// Never starts its second processor.
struct Lost;

impl<J> Cores<J> for Lost {
    fn join(&mut self, here: impl FnOnce(), _: &mut J) -> bool {
        here();
        false
    }
}

#[test]
fn a_lost_processor_is_reported_and_shown_and_the_drums_play_on() {
    let now = Time::from_millis(1);
    let mut app = new_app();
    app.play_demo(now);
    draw(&mut app, now);
    let mut block: Block = [[0; 2]; BLOCK_FRAMES];
    let mut loudest = 0;
    for _ in 0..200 {
        app.render(&mut block, &mut Lost);
        let sizes = block.iter().flatten().map(|sample| sample.unsigned_abs());
        loudest = loudest.max(sizes.max().unwrap());
    }
    assert!(loudest > 1 << 17, "the loudest sample is {loudest}");
    assert_eq!(app.take_load().values[2], 0b100);
    assert_eq!(app.take_load().values[2], 0b100, "the fault stays");
    let mut red = [0; 4];
    draw_each(&mut app, Time::from_millis(200), |region| {
        for (place, pixel) in region.bytes().as_chunks::<2>().0.iter().enumerate() {
            let column = usize::from(region.x()) + place % usize::from(region.width());
            let row = usize::from(region.y()) + place / usize::from(region.width());
            if *pixel == RED && row < 216 {
                red[row / 108 * 2 + column / 120] += 1;
            }
        }
    });
    assert!(red[2] > 20 && red[3] > 20 && red[..2] == [0; 2], "{red:?}");
}
