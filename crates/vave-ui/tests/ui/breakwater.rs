use vave_ui::Knob;

use crate::stage::{Stage, black, track};

/// The first row of the breakwater with the tetrapods and the water.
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

/// Returns the number of pixels of the breakwater that have this colour, from the row `first` on.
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
    let mut stage = Stage::with_demo();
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

/// Returns the pixels of spray above the highest waves.
fn spray(stage: &Stage) -> usize {
    const WAVES_TOP: usize = 228;
    count(stage, TOP, FOAM) - count(stage, WAVES_TOP, FOAM)
}

/// A sound that fell only as slowly as the meter would hide the second hit behind the first.
#[test]
fn a_second_hit_soon_after_the_first_throws_up_spray_of_its_own() {
    let shown = |second: f32| {
        let mut stage = Stage::with_demo();
        let sprays = (0..300).map(|block| {
            let peak = match block {
                0 => 0.9,
                32 => second,
                _ => 0.0,
            };
            play(&mut stage, 6, peak);
            stage.draw();
            spray(&stage)
        });
        sprays.sum::<usize>()
    };
    let (one, two) = (shown(0.0), shown(0.9));
    assert!(two > one * 3 / 2, "{one} and {two} pixels");
}

#[test]
fn a_loud_sound_that_rises_by_a_quarter_throws_up_spray() {
    let most = |peak: f32| {
        let mut stage = Stage::with_demo();
        for _ in 0..40 {
            stage.session.set_peak(track(0), 0.25);
            stage.wait(40);
        }
        stage.session.set_peak(track(0), peak);
        let sprays = (0..25).map(|_| {
            stage.wait(40);
            stage.draw();
            spray(&stage)
        });
        sprays.max()
    };
    assert_eq!(most(39.0 / 128.0), Some(0));
    assert!(most(40.0 / 128.0) > Some(0));
}

#[test]
fn a_hit_while_four_have_spray_in_the_air_throws_up_none() {
    let shown = |hits: u32| {
        let mut stage = Stage::with_demo();
        for number in 0..=hits {
            let peak = if number < hits { 0.5 } else { 0.0 };
            stage.session.set_peak(track(0), peak);
            stage.wait(40);
            (0..60).for_each(|_| stage.session.set_peak(track(0), 0.0));
            stage.wait(40);
        }
        for _ in 2 * (hits + 1)..12 {
            stage.wait(40);
        }
        stage.draw();
        spray(&stage)
    };
    assert!(shown(4) > shown(3));
    assert_eq!(shown(5), shown(4));
}

/// The water has moved before each break, and a break leaves time for a single step. The six
/// parts that a step can draw have to take turns. Calm water moves only in the lowest strip.
#[test]
fn single_steps_between_two_pictures_reach_all_the_water() {
    const TILES: usize = 8 * 3;
    const MOST_ROUNDS: u32 = 8;
    for peak in [0.0, 0.7] {
        let mut stage = Stage::with_demo();
        stage.tap(black(6));
        stage.play(2_000);
        stage.draw();
        let (mut rounds, mut most_rounds, mut changes) = ([0; TILES], [0; TILES], [0; TILES]);
        for round in 0..600 {
            let peak = if round % 5 == 0 { peak } else { 0.0 };
            stage.session.set_peak(track(1), peak);
            (0..7).for_each(|_| stage.session.set_peak(track(1), 0.0));
            stage.play(41);
            while !stage.draw_step().0 {}
            let before = stage.display.clone();
            stage.decorate_step();
            let present = stage.drawn_from(0);
            for tile in 0..TILES {
                let start = (TILES_TOP + tile / 8 * 8) * 240 + tile % 8 * 30;
                let is_same = |other: &[[u8; 2]]| {
                    (0..8)
                        .map(|row| start + row * 240)
                        .all(|first| stage.display[first..first + 30] == other[first..first + 30])
                };
                changes[tile] += usize::from(!is_same(&before));
                rounds[tile] = if is_same(&present) {
                    0
                } else {
                    rounds[tile] + 1
                };
                most_rounds[tile] = most_rounds[tile].max(rounds[tile]);
            }
        }
        assert!(
            most_rounds.iter().all(|rounds| *rounds <= MOST_ROUNDS),
            "{peak}: {most_rounds:?} rounds with old water"
        );
        let first = if peak > 0.0 { 8 } else { 16 };
        assert!(
            changes[first..].iter().all(|count| *count > 20),
            "{changes:?}"
        );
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
    for number in 0..8_000 {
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
