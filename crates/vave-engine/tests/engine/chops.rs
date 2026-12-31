use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SampleFormat,
    chops::{CHOP, Chop, ChopError, ChopLength, ChopSettings, Chops},
};
use vave_mod::{Curve, Norm};

fn recording(data: &[u8], samples: u32, bars: u8) -> Recording<'_> {
    Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, samples, bars).unwrap()
}

#[test]
fn a_chop_outside_the_limits_is_refused() {
    let largest = Chop::MAX_END;
    for (recording, start, end, expected) in [
        (0, 0, 256, None),
        (63, largest - 256, largest, None),
        (64, 0, 256, Some(ChopError::Recording)),
        (0, 0, 255, Some(ChopError::Length)),
        (0, 0, 0, Some(ChopError::Length)),
        (0, 500, 500, Some(ChopError::Length)),
        (0, 501, 500, Some(ChopError::Length)),
        (0, u32::MAX, 500, Some(ChopError::Length)),
        (0, 0, largest + 1, Some(ChopError::End)),
        (0, 0, u32::MAX, Some(ChopError::End)),
    ] {
        let chop = Chop::new(recording, start, end);
        assert_eq!(chop.err(), expected, "{start} {end}");
        if let Ok(chop) = chop {
            assert_eq!((chop.start(), chop.end()), (start, end));
            assert_eq!(chop.recording(), recording);
        }
    }
}

#[test]
fn a_changed_chop_changes_no_other() {
    let mut chops = Chops::new();
    let chop = |start| Chop::new(1, start, start + 300).unwrap();
    for number in 0..16 {
        assert_eq!(chops.get(number), None);
        chops.set(number, Some(chop(u32::from(number)))).unwrap();
    }
    chops.set(7, Some(chop(99))).unwrap();
    chops.set(15, None).unwrap();
    for number in 0..15 {
        let start = if number == 7 { 99 } else { u32::from(number) };
        assert_eq!(chops.get(number), Some(chop(start)));
    }
    let before = chops.clone();
    for number in 15..=u8::MAX {
        assert_eq!(chops.get(number), None);
        if number > 15 {
            assert_eq!(chops.set(number, None), Err(ChopError::Number));
        }
    }
    assert_eq!(chops, before);
}

#[test]
fn equal_parts_join_and_leave_the_other_chops_empty() {
    let data = vec![0; 192 * 200];
    let samples = 505 * 200 - 7;
    for bars in 1..=4 {
        for (length, per_bar) in [
            (ChopLength::Sixteenth, 16),
            (ChopLength::Eighth, 8),
            (ChopLength::Quarter, 4),
        ] {
            let mut chops = Chops::new();
            let stale = Chop::new(1, 0, 1000).unwrap();
            chops.set(15, Some(stale)).unwrap();
            let source = recording(&data, samples, bars);
            chops.divide(9, &source, length).unwrap();
            let count = per_bar * u32::from(bars);
            for number in 0..16 {
                let place = |part: u32| samples * part / count;
                let part = u32::from(number);
                let expected =
                    (part < count).then(|| Chop::new(9, place(part), place(part + 1)).unwrap());
                assert_eq!(chops.get(number), expected, "{length:?} {bars} {number}");
            }
        }
    }
}

#[test]
fn the_parts_of_the_longest_recording_are_exact() {
    let samples = Chop::MAX_END;
    let data = vec![0; usize::try_from(samples.div_ceil(505)).unwrap() * 192];
    let mut chops = Chops::new();
    chops
        .divide(0, &recording(&data, samples, 4), ChopLength::Quarter)
        .unwrap();
    for number in 0..16 {
        let place = |part: u64| u32::try_from(u64::from(samples) * part / 16).unwrap();
        let expected = Chop::new(0, place(number), place(number + 1)).unwrap();
        assert_eq!(chops.get(u8::try_from(number).unwrap()), Some(expected));
    }
}

#[test]
fn a_recording_that_cannot_be_divided_changes_nothing() {
    let data = vec![0; 192 * 100];
    let mut chops = Chops::new();
    let mut divide = |recording: u8, source: &Recording<'_>| {
        let before = chops.clone();
        let result = chops.divide(recording, source, ChopLength::Sixteenth);
        assert_eq!(result.is_err(), chops == before);
        result
    };
    assert_eq!(divide(0, &recording(&data[..192 * 9], 4096, 1)), Ok(()));
    assert_eq!(
        divide(0, &recording(&data[..192 * 9], 4095, 1)),
        Err(ChopError::Length)
    );
    assert_eq!(
        divide(64, &recording(&data, 50_000, 1)),
        Err(ChopError::Recording)
    );
    let four_bit = Recording::new(SampleFormat::FourBit, &[0; 256], SAMPLE_RATE, 505, 1);
    assert_eq!(divide(0, &four_bit.unwrap()), Err(ChopError::Format));
    let data = vec![0; 192 * 33_300];
    let source = recording(&data, 505 * 33_300, 1);
    assert_eq!(divide(0, &source), Err(ChopError::End));
}

#[test]
fn a_new_chop_has_the_defaults_of_the_table() {
    let settings = Chop::new(0, 0, 256).unwrap().settings();
    assert_eq!(settings, ChopSettings::DEFAULT);
    for (number, parameter) in (0..).zip(CHOP) {
        assert_eq!(parameter.number(), number);
        assert_eq!(
            settings.value(number),
            parameter.default_value(),
            "{number}"
        );
    }
    assert_eq!(settings.value(11), Norm::ZERO);
    assert_eq!(settings.with(11, Norm::ONE), settings);
    assert_eq!(settings.applied(ChopSettings::LEVEL), 1.0);
    assert_eq!(settings.applied(ChopSettings::PAN), 0.0);
    assert!((settings.applied(ChopSettings::ATTACK) - 0.001).abs() < 1e-6);
}

#[test]
fn a_setting_comes_back_as_it_was_set() {
    for (number, parameter) in (0..).zip(CHOP) {
        let steps = match parameter.curve() {
            Curve::Choices(names) => u16::try_from(names.len() - 1).unwrap(),
            _ if number == ChopSettings::PITCH => 32_768,
            _ => 240,
        };
        for step in 0..=steps {
            let value = if let Curve::Choices(names) = parameter.curve() {
                let count = u8::try_from(names.len()).unwrap();
                Norm::for_choice(u8::try_from(step).unwrap(), count)
            } else {
                let value = u32::from(step) * 32_768 / u32::from(steps);
                Norm::new(u16::try_from(value).unwrap()).unwrap()
            };
            let settings = ChopSettings::DEFAULT.with(number, value);
            let read = settings.value(number);
            assert!(read.steps().abs_diff(value.steps()) <= 1, "{number} {step}");
            assert_eq!(settings.with(number, read), settings);
            assert_eq!(
                ChopSettings::from_bytes(settings.to_bytes()),
                Some(settings)
            );
            for other in (0..11).filter(|other| *other != number) {
                assert_eq!(settings.value(other), ChopSettings::DEFAULT.value(other));
            }
        }
    }
}

#[test]
fn a_cycle_and_a_free_length_start_at_their_usual_values() {
    let settings = ChopSettings::DEFAULT;
    let cycle = settings.applied(ChopSettings::CYCLE);
    assert!((cycle - 0.035).abs() < 0.0002, "{cycle}");
    let length = settings.applied(ChopSettings::LENGTH);
    assert!((length - 1.0).abs() < 1e-5, "{length}");
    for (number, lowest, highest) in [
        (ChopSettings::CYCLE, 0.003, 0.096),
        (ChopSettings::LENGTH, 0.25, 8.0),
    ] {
        let ends = [Norm::ZERO, Norm::ONE].map(|end| settings.with(number, end).applied(number));
        assert!((ends[0] / lowest - 1.0).abs() < 1e-5, "{ends:?}");
        assert!((ends[1] / highest - 1.0).abs() < 1e-5, "{ends:?}");
    }
}

#[test]
fn bytes_that_no_settings_give_are_refused() {
    let bytes = ChopSettings::DEFAULT.to_bytes();
    assert_eq!(bytes, [0x40, 0, 0x40, 240, 120, 0, 24, 42, 170, 96, 0, 0]);
    for (place, byte) in [
        (0, 0x44),
        (0, 0x48),
        (0, 0x60),
        (0, 0xc0),
        (2, 0x81),
        (3, 241),
        (4, 241),
        (5, 255),
        (6, 241),
        (7, 241),
        (8, 241),
        (9, 241),
        (10, 1),
        (11, 5),
        (11, 8),
    ] {
        let mut wrong = bytes;
        wrong[place] = byte;
        assert_eq!(ChopSettings::from_bytes(wrong), None, "{place} {byte}");
    }
}

/// The first group has the byte that older projects hold, so their chops end each other.
#[test]
fn each_choke_group_has_its_byte() {
    for (choice, group, byte) in [
        (1, Some(1), 0),
        (2, Some(2), 1),
        (3, Some(3), 2),
        (4, Some(4), 3),
        (0, None, 4),
    ] {
        let choice = Norm::for_choice(choice, 5);
        let settings = ChopSettings::DEFAULT.with(ChopSettings::CHOKE, choice);
        assert_eq!(settings.choke_group(), group);
        let bytes = settings.to_bytes();
        assert_eq!(bytes[11], byte);
        assert_eq!(bytes[..11], ChopSettings::DEFAULT.to_bytes()[..11]);
        assert_eq!(ChopSettings::from_bytes(bytes), Some(settings));
        assert!(!ChopSettings::have_later_feature(bytes));
    }
    let mut bytes = ChopSettings::DEFAULT.to_bytes();
    for (byte, is_later) in [(5, false), (7, false), (8, true), (0x80, true)] {
        bytes[11] = byte;
        assert_eq!(ChopSettings::have_later_feature(bytes), is_later, "{byte}");
    }
}

#[test]
fn a_fade_out_falls_from_its_start_to_the_end_of_the_chop() {
    let whole = ChopSettings::DEFAULT.with(ChopSettings::FADE_OUT, Norm::ONE);
    let gains = [1.0, 0.5, 0.0, -0.1].map(|rest| whole.gain_before_end(rest));
    assert_eq!(gains, [1.0, 0.25, 0.0, 0.0]);
    let envelope = whole.with(ChopSettings::MODE, Norm::ONE);
    assert_eq!(envelope.gain_before_end(0.0), 1.0);
    assert_eq!(ChopSettings::DEFAULT.gain_before_end(0.0), 1.0);
}
