use vave_ui::Knob;

use crate::stage::{Stage, black, track};

/// The first row of the strip with the tetrapods and the water.
const TOP: usize = 219;
/// The first row of the tiles that show it.
const TILES_TOP: usize = 216;
const WATER: [u8; 2] = pixel(26, 52, 84);
const FOAM: [u8; 2] = pixel(206, 224, 236);

const fn pixel(red: u16, green: u16, blue: u16) -> [u8; 2] {
    let red = (red * 31 + 127) / 255;
    let green = (green * 63 + 127) / 255;
    let blue = (blue * 31 + 127) / 255;
    (red << 11 | green << 5 | blue).to_be_bytes()
}

fn play(stage: &mut Stage, millis: u32, peak: f32) {
    stage.session.set_peak(track(1), peak);
    stage.play(millis);
}

/// Returns the pixels of the strip that have this colour, from the row `first` on.
fn count(stage: &Stage, first: usize, colour: [u8; 2]) -> usize {
    let pixels = stage.display[first * 240..].iter();
    pixels.filter(|pixel| **pixel == colour).count()
}

#[test]
fn the_waves_follow_the_loudness() {
    let mut stage = Stage::with_demo();
    let mut most_water = Vec::new();
    for peak in [0.0, 0.2, 0.6] {
        let mut most = 0;
        for _ in 0..50 {
            for _ in 0..7 {
                play(&mut stage, 6, peak);
            }
            stage.draw();
            most = most.max(count(&stage, TOP, WATER));
        }
        most_water.push(most);
    }
    assert!(most_water.is_sorted(), "{most_water:?}");
    assert!(most_water[2] > most_water[0] + 300, "{most_water:?}");
    assert!(count(&stage, TOP, FOAM) > 100, "a loud wave has foam");
}

#[test]
fn a_loud_hit_throws_up_spray_that_comes_down_again() {
    /// The rows that no wave reaches.
    const WAVES_TOP: usize = 228;
    let mut stage = Stage::with_demo();
    let spray = |stage: &Stage| count(stage, TOP, FOAM) - count(stage, WAVES_TOP, FOAM);
    for (peak, has_spray) in [(0.2, false), (0.6, true)] {
        let mut most = 0;
        for number in 0..60 {
            let peak = if number == 0 { peak } else { 0.0 };
            stage.session.set_peak(track(0), peak);
            (0..6).for_each(|_| stage.session.set_peak(track(0), 0.0));
            stage.play(41);
            stage.draw();
            most = most.max(spray(&stage));
        }
        assert_eq!(most > 0, has_spray, "peak {peak}: {most} pixels");
        assert_eq!(spray(&stage), 0);
    }
}

#[test]
fn quiet_water_moves_slowly_and_little() {
    let mut stage = Stage::with_demo();
    stage.wait(1_000);
    stage.draw();
    let mut moves = 0;
    for _ in 0..100 {
        stage.wait(16);
        let sent = stage.draw();
        assert!(sent <= 16 * 240, "{sent} pixels");
        moves += usize::from(sent > 0);
    }
    assert!((5..=10).contains(&moves), "{moves} moves in 1.6 s");
}

/// Something changes between all steps, and the breaks between two pictures have random
/// lengths. Now and then, a step for the water comes in the middle of a picture.
#[test]
fn the_water_changes_nothing_else_and_gives_way_at_any_time() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(2_000);
    stage.draw();
    let (mut random, mut water, mut steps_left) = (5_u32, [0; 3], 9);
    let mut is_finished = true;
    for number in 0..6_000 {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        play(&mut stage, 3, if number % 40 == 0 { 0.7 } else { 0.0 });
        if number % 500 == 0 {
            stage.turn(Knob::Select, 1);
        }
        if steps_left > 0 || random >> 28 == 0 {
            let before = stage.display.clone();
            let (_, sent) = stage.decorate_step();
            assert!(sent == 0 || is_finished, "step {number}");
            let end = TILES_TOP * 240;
            assert!(stage.display[..end] == before[..end], "step {number}");
            let strips = stage.display[end..]
                .chunks(8 * 240)
                .zip(before[end..].chunks(8 * 240));
            for (count, (new, old)) in water.iter_mut().zip(strips) {
                *count += usize::from(new != old);
            }
            steps_left = u32::saturating_sub(steps_left, 1);
        } else {
            is_finished = stage.draw_step().0;
            if is_finished {
                steps_left = (random >> 20) % 12;
            }
        }
    }
    assert!(
        water.iter().all(|count| *count > 5),
        "the strips were drawn {water:?} times"
    );
    stage.draw();
    stage.draw();
    assert!(stage.display == stage.drawn_from(0), "a change is missing");
}

/// A picture that waits for the display is finished after as many steps as without water.
#[test]
fn the_water_takes_no_step_of_a_picture() {
    let mut stage = Stage::with_demo();
    stage.tap(black(6));
    stage.play(2_000);
    stage.draw();
    let mut calm = stage.fork();
    calm.draw();
    for round in 0..200 {
        play(&mut stage, 41, 0.7);
        play(&mut calm, 41, 0.0);
        let steps = |stage: &mut Stage| (1..500).find(|_| stage.draw_step().0);
        assert_eq!(steps(&mut stage), steps(&mut calm));
        for _ in 0..round % 7 {
            stage.decorate_step();
        }
        assert_eq!(steps(&mut stage), Some(1), "nothing but the water moved");
        stage.draw();
        assert!(
            stage.display == stage.drawn_from(0),
            "the rest of the water of round {round} is missing"
        );
    }
}
