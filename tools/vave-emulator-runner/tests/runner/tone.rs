use core::f64::consts::TAU;

use vave_emulator_runner::{SILENT_FRAMES, TONE_FRAMES, ToneError, check_tone};

const PEAK: f64 = 327.68;

#[expect(
    clippy::cast_possible_truncation,
    reason = "every test signal stays within 16 bits"
)]
fn channel(frequency: f64, peak: f64, offset: f64) -> Vec<i16> {
    let step = TAU * frequency * 544.0 / 24_000_000.0;
    let tone = (0..u32::try_from(TONE_FRAMES).unwrap())
        .map(|index| ((step * f64::from(index)).sin() * peak + offset).round() as i16);
    vec![0; SILENT_FRAMES].into_iter().chain(tone).collect()
}

fn stereo(left: &[i16], right: &[i16]) -> Vec<[i16; 2]> {
    left.iter().zip(right).map(|(l, r)| [*l, *r]).collect()
}

fn check_with_right(right: &[i16]) -> ToneError {
    check_tone(&stereo(&channel(1000.0, PEAK, 0.0), right)).unwrap_err()
}

#[test]
fn the_expected_tone_is_accepted_and_measured() {
    let tone = channel(1000.0, PEAK, 0.0);
    let [left, right] = check_tone(&stereo(&tone, &tone)).unwrap();
    assert_eq!(left, right);
    assert!((left.frequency_hz - 1000.0).abs() < 0.001, "{left}");
    assert!((left.level_dbfs + 40.0).abs() < 0.001, "{left}");
    assert!(left.offset.abs() < 0.01, "{left}");
    assert!((left.residual - 0.28).abs() < 0.02, "{left}");
}

#[test]
fn a_wrong_frequency_is_rejected_and_measured() {
    for frequency in [500.0, 990.0, 999.6, 999.98, 1000.02, 1002.0, 2000.0] {
        let error = check_with_right(&channel(frequency, PEAK, 0.0));
        let ToneError::Frequency { channel: 1, tone } = error else {
            panic!("{frequency} Hz gave {error}");
        };
        assert!((tone.frequency_hz - frequency).abs() < 0.001, "{tone}");
    }
}

#[test]
fn a_wrong_level_is_rejected() {
    for decibels in [-6.0, -0.02, 0.02, 6.0] {
        let peak = PEAK * 10_f64.powf(decibels / 20.0);
        let error = check_with_right(&channel(1000.0, peak, 0.0));
        assert!(
            matches!(error, ToneError::Level { channel: 1, .. }),
            "{decibels} dB gave {error}"
        );
    }
}

#[test]
fn a_silent_or_constant_channel_is_rejected() {
    for level in [0, 328] {
        let mut constant = vec![0; SILENT_FRAMES];
        constant.resize(SILENT_FRAMES + TONE_FRAMES, level);
        let error = check_with_right(&constant);
        assert_eq!(error, ToneError::Silent { channel: 1 });
    }
}

#[test]
fn an_offset_is_rejected() {
    let error = check_with_right(&channel(1000.0, PEAK, -1.5));
    assert!(
        matches!(error, ToneError::Offset { channel: 1, .. }),
        "{error}"
    );
}

#[test]
fn a_gap_anywhere_in_the_tone_is_rejected() {
    for start in [
        SILENT_FRAMES,
        2000,
        30_000,
        SILENT_FRAMES + TONE_FRAMES - 256,
    ] {
        let mut gapped = channel(1000.0, PEAK, 0.0);
        gapped[start..start + 256].fill(0);
        let error = check_with_right(&gapped);
        assert!(
            matches!(error, ToneError::Residual { channel: 1, .. }),
            "a gap at {start} gave {error}"
        );
    }
}

#[test]
fn a_sound_before_the_tone_is_rejected() {
    for frame in [0, SILENT_FRAMES - 1] {
        let mut early = channel(1000.0, PEAK, 0.0);
        early[frame] = 1;
        assert_eq!(check_with_right(&early), ToneError::NotMuted { frame });
    }
}

#[test]
fn a_tone_that_starts_a_block_late_is_rejected() {
    let mut late = channel(1000.0, PEAK, 0.0);
    late.rotate_right(256);
    late[..256].fill(0);
    let error = check_with_right(&late);
    assert!(
        matches!(error, ToneError::Residual { channel: 1, .. }),
        "{error}"
    );
}

#[test]
fn a_square_wave_of_the_right_frequency_is_rejected() {
    let square: Vec<i16> = channel(1000.0, PEAK, 0.0)
        .into_iter()
        .map(|sample| 257 * sample.signum())
        .collect();
    let error = check_with_right(&square);
    assert!(
        matches!(error, ToneError::Residual { channel: 1, .. }),
        "{error}"
    );
}

#[test]
fn the_left_channel_is_checked_too() {
    let tone = channel(1000.0, PEAK, 0.0);
    let silence = vec![0; tone.len()];
    assert_eq!(
        check_tone(&stereo(&silence, &tone)),
        Err(ToneError::Silent { channel: 0 })
    );
}

#[test]
fn a_short_recording_is_rejected() {
    let frames = vec![[0; 2]; SILENT_FRAMES + TONE_FRAMES - 1];
    assert_eq!(
        check_tone(&frames),
        Err(ToneError::TooShort {
            frames: frames.len()
        })
    );
}
