//! Tests of the simulated device through the interface that the page uses.

use core::ptr;

use vave_web::{Device, FRAMES, PICTURE_BYTES, exports};

const PLAY: u8 = 27 + 12;
const EDIT: u8 = 27 + 6;
const HOME: u8 = 27 + 8;
const SEL: u8 = 27 + 3;
/// The fifth white key, which launches the first clip of the second track.
const FIRST_BREAK: u8 = 7;

const BREAKS: &[u8] = include_bytes!("../../../../assets/breaks/breaks.bin");

#[expect(clippy::expect_used, reason = "no test can go on without a device")]
fn device() -> Device {
    Device::with_breaks(BREAKS.to_vec()).expect("the file is the right one")
}

fn run(device: &mut Device, millis: usize) -> f32 {
    (0..millis * 441 / 10 / FRAMES).fold(0.0, |peak, _| {
        let samples = device.render().as_flattened().iter();
        samples.fold(peak, |peak: f32, sample| peak.max(sample.abs()))
    })
}

fn tap(device: &mut Device, control: u8) {
    device.press(control);
    run(device, 50);
    device.release(control);
    run(device, 50);
}

fn is_lit(device: &Device, control: u8) -> bool {
    device.lights()[usize::from(control / 32)] >> (control % 32) & 1 == 1
}

/// Returns whether the light of PLAY changes within a second, as it does while the song
/// plays.
fn flashes(device: &mut Device) -> bool {
    let mut seen = [false; 2];
    for _ in 0..50 {
        run(device, 20);
        seen[usize::from(is_lit(device, PLAY))] = true;
    }
    assert!(seen[1], "PLAY always works");
    seen[0]
}

#[test]
fn a_new_device_is_silent_and_shows_its_first_picture() {
    let mut device = device();
    assert_eq!(run(&mut device, 100), 0.0);
    assert_eq!(device.pictures(), 1);
    assert_eq!(run(&mut device, 1_600), 0.0);
    let moves = device.pictures() - 1;
    assert!(
        (8..=11).contains(&moves),
        "only the water moves, {moves} times"
    );
    assert_eq!(device.pixels().len(), PICTURE_BYTES);
    let (pixels, _) = device.pixels().as_chunks::<4>();
    assert!(pixels.iter().all(|[.., opacity]| *opacity == u8::MAX));
    assert!(pixels.iter().any(|pixel| *pixel != pixels[0]));
}

#[test]
fn a_clip_key_plays_and_play_stops() {
    let mut device = device();
    tap(&mut device, 0);
    assert!(run(&mut device, 1_000) > 0.05);
    assert!(flashes(&mut device));
    tap(&mut device, PLAY);
    assert!(!flashes(&mut device));
}

#[test]
fn a_moving_picture_shows_at_least_twenty_times_a_second() {
    let mut device = device();
    tap(&mut device, 0);
    let before = device.pictures();
    run(&mut device, 2_000);
    let pictures = device.pictures() - before;
    assert!((40..=62).contains(&pictures), "{pictures} pictures");
}

#[test]
fn a_held_key_and_a_turned_knob_change_a_step() {
    let mut device = device();
    device.press(0);
    tap(&mut device, EDIT);
    device.release(0);
    tap(&mut device, PLAY);
    run(&mut device, 500);
    let before = device.pixels().to_vec();
    device.press(0);
    run(&mut device, 200);
    device.turn(3, -10);
    run(&mut device, 200);
    device.release(0);
    run(&mut device, 500);
    assert!(device.pixels() != before);
}

#[test]
fn another_project_opens_after_the_question_and_the_first_one_comes_back() {
    let mut device = device();
    device.press(0);
    device.turn(3, -1);
    device.release(0);
    let choose = |device: &mut Device, detents: i8| {
        tap(device, HOME);
        device.turn(0, detents);
        tap(device, SEL);
    };
    choose(&mut device, 1);
    assert!(is_lit(&device, SEL) && flashes(&mut device));
    tap(&mut device, SEL);
    assert!(!is_lit(&device, SEL) && !flashes(&mut device));
    assert!(!is_lit(&device, 0), "the clips are empty");
    choose(&mut device, -1);
    assert!(is_lit(&device, 0));
}

#[test]
fn numbers_without_a_control_do_nothing() {
    let (mut device, mut untouched) = (device(), device());
    run(&mut device, 100);
    run(&mut untouched, 100);
    for number in [41, 64, u8::MAX] {
        device.press(number);
        device.release(number);
        device.turn(number, 1);
    }
    run(&mut device, 500);
    run(&mut untouched, 500);
    assert_eq!(device.lights(), untouched.lights());
    assert_eq!(device.pictures(), untouched.pictures());
    assert!(device.pixels() == untouched.pixels());
}

#[test]
#[expect(unsafe_code, reason = "the page writes the file to an address too")]
fn the_exports_need_the_breaks_of_the_file() {
    assert!(exports::render().is_null());
    assert!(exports::pixels().is_null());
    exports::press(0);
    assert_eq!(exports::lights(2), 0);
    exports::breaks(5);
    assert!(!exports::start(), "five bytes are not the breaks");
    assert!(exports::render().is_null());

    let place = exports::breaks(BREAKS.len());
    // SAFETY: The address belongs to as many bytes until the next call of an export.
    unsafe { ptr::copy_nonoverlapping(BREAKS.as_ptr(), place, BREAKS.len()) };
    assert!(exports::start());
    assert!(!exports::render().is_null());
    assert!(!exports::pixels().is_null());
}

#[test]
fn the_break_track_plays_the_breaks_of_the_file() {
    let play = |mut device: Device| -> Vec<f32> {
        tap(&mut device, FIRST_BREAK);
        let parts = (0..200).flat_map(|_| device.render().as_flattened().to_vec());
        parts.collect()
    };
    let samples = play(device());
    assert!(samples.iter().any(|sample| sample.abs() > 0.05));
    let mut others = BREAKS.to_vec();
    others[..100 * 192].as_chunks_mut::<192>().0.reverse();
    let others = Device::with_breaks(others).map(play);
    assert!(others.is_some_and(|others| samples != others));
}

#[test]
fn a_file_with_other_breaks_is_refused() {
    assert!(Device::with_breaks(BREAKS[192..].to_vec()).is_none());
    assert!(Device::with_breaks([BREAKS, &[0; 192][..]].concat()).is_none());
}

#[test]
fn the_simulated_battery_can_be_set() {
    const GLO: u8 = 27 + 7;
    let mut device = device();
    run(&mut device, 500);
    device.press(GLO);
    run(&mut device, 500);
    let full = device.pixels().to_vec();
    device.set_battery(500, false);
    run(&mut device, 5_000);
    let empty = device.pixels().to_vec();
    assert!(full != empty);
    device.set_battery(500, true);
    run(&mut device, 500);
    assert!(device.pixels() != empty);
}
