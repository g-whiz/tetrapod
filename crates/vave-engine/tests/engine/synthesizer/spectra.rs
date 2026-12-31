use vave_mod::Norm;

use super::{
    pitches::{hertz, size_of_tone},
    stage::{NOISE, PULSE, SINE, Stage, cutoff, down, number, plain, share},
};

/// Returns the sizes of the harmonics with these numbers in a held note, after `change` was
/// made to the sounding voice.
fn harmonics<const COUNT: usize>(
    settings: &[(u8, Norm)],
    change: &[(u8, Norm)],
    numbers: [f64; COUNT],
) -> [f64; COUNT] {
    let mut stage = Stage::new(settings);
    stage.press(&[down(0, 0, 45, 128)]);
    stage.run(1024);
    for (number, value) in change {
        stage.set(*number, *value);
    }
    stage.run(24_000);
    numbers.map(|number| size_of_tone(&stage.audio[0][4000..], number * hertz(45.0)))
}

/// Checks settings from the start of a note, and as a change of a sounding one.
fn assert_harmonics<const COUNT: usize>(
    changes: &[(u8, Norm)],
    numbers: [f64; COUNT],
    is_expected: impl Fn([f64; COUNT]) -> bool,
) {
    let settings = [plain(), changes.to_vec()].concat();
    for sizes in [
        harmonics(&settings, &[], numbers),
        harmonics(&plain(), changes, numbers),
    ] {
        assert!(is_expected(sizes), "{sizes:?} for {changes:?}");
    }
}

#[test]
fn each_oscillator_has_its_own_shape_and_width() {
    let width = |value: f64| share((value - 0.05) / 0.9);
    let oscillators = [
        (
            Norm::ZERO,
            [number::FIRST_SHAPE, number::FIRST_WIDTH],
            number::SECOND_WIDTH,
        ),
        (
            Norm::ONE,
            [number::SECOND_SHAPE, number::SECOND_WIDTH],
            number::FIRST_WIDTH,
        ),
    ];
    for (mix, [shape, own], other) in oscillators {
        let saw = [(number::MIX, mix)];
        assert_harmonics(&saw, [1.0, 2.0], |[first, second]| {
            (second / first - 0.5).abs() < 0.01
        });
        for (value, share_of_second) in [(0.5, 0.0), (0.25, 0.707)] {
            let pulse = [
                (number::MIX, mix),
                (shape, PULSE),
                (own, width(value)),
                (other, width(0.75 - value)),
            ];
            assert_harmonics(&pulse, [1.0, 2.0], |[first, second]| {
                (second / first - share_of_second).abs() < 0.01
            });
        }
        for (value, share_of_third) in [(0.0, 0.0), (1.0, 0.1111)] {
            let sine = [
                (number::MIX, mix),
                (shape, SINE),
                (own, share(value)),
                (other, share(1.0 - value)),
            ];
            assert_harmonics(&sine, [1.0, 3.0], |[first, third]| {
                (third / first - share_of_third).abs() < 0.01
            });
        }
    }
}

/// Equal noises add up to twice the amplitude, and different ones to twice the power.
#[test]
fn notes_and_oscillators_have_a_noise_of_their_own() {
    let power = |mix, second_shape, keys: &[u8]| {
        let mut settings = plain();
        settings.extend([
            (number::FIRST_SHAPE, NOISE),
            (number::SECOND_SHAPE, second_shape),
            (number::MIX, mix),
        ]);
        let presses: Vec<_> = keys
            .iter()
            .map(|key| down(0, *key, 45 + key, 128))
            .collect();
        let sound = Stage::play(&settings, &presses, 16_384);
        let sound = &sound[1024..];
        sound
            .iter()
            .map(|sample| f64::from(*sample).powi(2))
            .sum::<f64>()
    };
    let one = power(Norm::ZERO, NOISE, &[0]);
    let chord = power(Norm::ZERO, NOISE, &[0, 1]) / one;
    assert!(
        (chord - 2.0).abs() < 0.1,
        "a chord has {chord} times the power"
    );
    let both = power(Norm::HALF, NOISE, &[0]) / one;
    assert!(
        (both - 0.5).abs() < 0.03,
        "both have {both} times the power"
    );
}

#[test]
fn each_type_of_the_filter_passes_its_part_of_the_sound() {
    let numbers = [1.0, 10.0, 100.0];
    let open = harmonics(&plain(), &[], numbers);
    let near = |value: f64, expected: f64| (value / expected - 1.0).abs() < 0.2;
    for (choice, expected) in [
        (0, [1.0, 0.71, 0.066]),
        (1, [1.0, 0.7, 0.007]),
        (2, [1.0, 0.7, 0.000_039]),
        (3, [0.14, 1.0, 0.11]),
        (4, [0.1, 0.71, 1.0]),
        (5, [0.01, 0.7, 1.0]),
        (6, [0.0001, 0.7, 1.0]),
    ] {
        let settings = [
            (number::FILTER, Norm::for_choice(choice, 7)),
            (number::CUTOFF, cutoff(1100.0)),
            (number::RESONANCE, share((0.7_f64 / 0.5).log2() / 6.321_928)),
        ];
        assert_harmonics(&settings, numbers, |sizes| {
            let gains = [0, 1, 2].map(|place| sizes[place] / open[place]);
            (0..3).all(|place| near(gains[place], expected[place]))
        });
    }
}
