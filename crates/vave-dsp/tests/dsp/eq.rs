use core::f64::consts::{SQRT_2, TAU};

use vave_dsp::{
    RangeError,
    eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf},
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    response::Response,
    spectrum::Spectrum,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = vave_dsp::TICK_FRAMES as usize;

#[test]
fn a_band_frequency_keeps_its_range() {
    assert_range(BandFrequency::new, BandFrequency::hertz, 40.0, 16_000.0);
}

#[test]
fn a_gain_keeps_its_range() {
    assert_range(Gain::new, Gain::decibels, -18.0, 18.0);
}

#[test]
fn a_quality_keeps_its_range() {
    assert_range(Quality::new, Quality::value, 0.25, 4.0);
}

#[test]
fn a_band_keeps_its_setting() -> Result<(), RangeError> {
    let (frequency, gain) = (BandFrequency::new(250.0)?, Gain::new(-6.0)?);
    let quality = Quality::new(1.5)?;
    let shelf = Shelf::new(frequency, gain);
    assert_eq!((shelf.frequency(), shelf.gain()), (frequency, gain));
    let peak = Peak::new(frequency, gain, quality);
    assert_eq!(
        (peak.frequency(), peak.gain(), peak.quality()),
        (frequency, gain, quality)
    );
    Ok(())
}

/// The frequency, the gain, and the quality factor of a band. A shelf has no
/// quality factor and ignores it.
type Band = [f32; 3];

const FLAT: Band = [1000.0, 0.0, 1.0];

fn shelf([frequency, gain, _]: Band) -> Shelf {
    Shelf::new(
        BandFrequency::new(frequency).unwrap(),
        Gain::new(gain).unwrap(),
    )
}

fn peak([frequency, gain, quality]: Band) -> Peak {
    Peak::new(
        BandFrequency::new(frequency).unwrap(),
        Gain::new(gain).unwrap(),
        Quality::new(quality).unwrap(),
    )
}

fn eq([low, first, second, high]: [Band; 4]) -> Eq {
    Eq::new(shelf(low), peak(first), peak(second), shelf(high))
}

fn set(kernel: &mut Eq, [low, first, second, high]: [Band; 4]) {
    kernel.set(shelf(low), peak(first), peak(second), shelf(high));
}

/// The coefficients b0, b1, b2, a0, a1, and a2 of the cookbook, where a shelf has
/// the slope 1, which is a quality factor of the square root of 1/2.
fn cookbook(place: usize, [frequency, gain, quality]: Band) -> [f64; 6] {
    let [frequency, gain, quality] = [frequency, gain, quality].map(f64::from);
    let (sin, cos) = (TAU * frequency / SAMPLE_RATE).sin_cos();
    let a = 10.0_f64.powf(gain / 40.0);
    let (up, down) = (a + 1.0, a - 1.0);
    let root = a.sqrt() * sin * SQRT_2;
    let alpha = sin / (2.0 * quality);
    match place {
        0 => [
            a * (up - down * cos + root),
            2.0 * a * (down - up * cos),
            a * (up - down * cos - root),
            up + down * cos + root,
            -2.0 * (down + up * cos),
            up + down * cos - root,
        ],
        3 => [
            a * (up + down * cos + root),
            -2.0 * a * (down + up * cos),
            a * (up + down * cos - root),
            up - down * cos + root,
            2.0 * (down - up * cos),
            up - down * cos - root,
        ],
        _ => [
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        ],
    }
}

fn size([first, second, third]: [f64; 3], hertz: f64) -> f64 {
    let (sin, cos) = (TAU * hertz / SAMPLE_RATE).sin_cos();
    let (sin_twice, cos_twice) = (2.0 * sin * cos, 2.0 * cos * cos - 1.0);
    (first + second * cos + third * cos_twice).hypot(second * sin + third * sin_twice)
}

fn expected(bands: [Band; 4], hertz: f64) -> f64 {
    bands
        .into_iter()
        .enumerate()
        .map(|(place, band)| {
            let [b0, b1, b2, a0, a1, a2] = cookbook(place, band);
            decibels(size([b0, b1, b2], hertz) / size([a0, a1, a2], hertz))
        })
        .sum()
}

fn assert_response(bands: [Band; 4]) {
    let mut kernel = eq(bands);
    println!("{bands:?}");
    Response::of(1000, |left, right| kernel.process(left, right))
        .assert_matches(|hertz| expected(bands, hertz), 0.1);
}

#[test]
fn each_band_has_its_analytic_response() {
    for place in 0..4 {
        for frequency in [40.0, 41.2, 3000.0, 16_000.0] {
            for gain in [-18.0, 0.0, 18.0] {
                for quality in [0.25, 1.0, 4.0] {
                    if (place == 0 || place == 3) && quality > 0.25 {
                        continue;
                    }
                    let mut bands = [FLAT; 4];
                    bands[place] = [frequency, gain, quality];
                    assert_response(bands);
                }
            }
        }
    }
}

#[test]
fn four_bands_have_their_analytic_response_together() {
    for bands in [
        [
            [40.0, -18.0, 1.0],
            [41.2, 18.0, 4.0],
            [40.0, 18.0, 0.25],
            [49.4, 12.3, 1.0],
        ],
        [
            [40.0, 18.0, 1.0],
            [40.0, -18.0, 4.0],
            [16_000.0, 18.0, 4.0],
            [16_000.0, -18.0, 1.0],
        ],
        [
            [120.0, 6.0, 1.0],
            [500.0, -9.0, 1.5],
            [2500.0, 4.5, 0.7],
            [8000.0, -3.0, 1.0],
        ],
    ] {
        assert_response(bands);
    }
}

#[test]
fn a_ramp_ends_on_the_new_response() {
    let bands = [
        [120.0, 6.0, 1.0],
        [500.0, -9.0, 1.5],
        [2500.0, 4.5, 0.7],
        [8000.0, -3.0, 1.0],
    ];
    let mut kernel = eq([FLAT; 4]);
    set(&mut kernel, bands);
    kernel.process(&mut [0.0; TICK], &mut [0.0; TICK]);
    Response::of(1000, |left, right| kernel.process(left, right))
        .assert_matches(|hertz| expected(bands, hertz), 0.1);
}

/// Jumps between -18 and 18 dB every 512 frames, which a change of the
/// coefficients at once would turn into clicks of -28.7 dB.
#[test]
#[expect(clippy::cast_possible_truncation, reason = "the kernel takes f32")]
fn a_jump_of_the_gain_sets_in_without_a_click() {
    let bands = |gain| [FLAT, [1000.0, gain, 1.0], FLAT, FLAT];
    let mut kernel = eq(bands(-18.0));
    let mut output: Vec<f32> = (0..16_384_u32)
        .map(|frame| (TAU * 1000.0 / SAMPLE_RATE * f64::from(frame)).sin() as f32)
        .collect();
    for (block, samples) in output.chunks_mut(512).enumerate() {
        set(
            &mut kernel,
            bands(if block % 2 == 0 { -18.0 } else { 18.0 }),
        );
        kernel.process(samples, &mut [0.0; 512]);
    }
    let clicks = 10.0 * Spectrum::new(&output).power(5000.0..22_000.0, &[]).log10();
    println!("the clicks have {clicks:.1} dB");
    assert!(clicks < -36.0, "the clicks have {clicks} dB");
}

fn random_bands(random: &mut Random) -> [Band; 4] {
    [(); 4].map(|()| {
        [
            random.between(40.0, 16_000.0),
            random.between(-18.0, 18.0),
            random.between(0.25, 4.0),
        ]
    })
}

#[test]
fn an_equalizer_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut random = Random::new(3);
        let mut kernel = eq(random_bands(&mut random));
        set(&mut kernel, random_bands(&mut random));
        move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
    });
}

#[test]
fn an_equalizer_stays_finite_and_falls_silent() {
    let mut kernel = eq([FLAT; 4]);
    assert_stays_finite(|random, left, right| {
        set(&mut kernel, random_bands(random));
        kernel.process(left, right);
    });
    set(&mut kernel, [[40.0, 18.0, 4.0]; 4]);
    assert_falls_to(1e-6, 4, |left, right| kernel.process(left, right));
}

#[test]
fn the_state_of_an_equalizer_is_small() {
    assert!(size_of::<Eq>() <= 160);
}
