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
    assert_eq!(settings.value(8), Norm::ZERO);
    assert_eq!(settings.with(8, Norm::ONE), settings);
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
            for other in (0..8).filter(|other| *other != number) {
                assert_eq!(settings.value(other), ChopSettings::DEFAULT.value(other));
            }
        }
    }
}

/// The entries of the time-stretch are named after their cycles in milliseconds.
#[test]
fn the_names_of_the_speeds_tell_the_length_of_a_cycle() {
    let Curve::Choices(names) = CHOP[usize::from(ChopSettings::SPEED)].curve() else {
        panic!("the speed is a list");
    };
    let count = u8::try_from(names.len()).unwrap();
    for (index, name) in (0..count).zip(names) {
        let choice = Norm::for_choice(index, count);
        let settings = ChopSettings::DEFAULT.with(ChopSettings::SPEED, choice);
        let cycle = settings.speed().cycle();
        let milliseconds = cycle.map(|frames| f32::from(frames) * 1000.0 / SAMPLE_RATE);
        let expected = milliseconds.map(|time| format!("Str {time:.0}"));
        let is_stretched = name.starts_with("Str ");
        assert_eq!(expected, is_stretched.then(|| (*name).to_owned()));
    }
}

#[test]
fn bytes_that_no_settings_give_are_refused() {
    let bytes = ChopSettings::DEFAULT.to_bytes();
    assert_eq!(bytes, [0x40, 0, 0x40, 240, 120, 0, 24, 42]);
    for (place, byte) in [
        (0, 0x45),
        (0, 0x48),
        (0, 0x60),
        (0, 0xc0),
        (2, 0x81),
        (3, 241),
        (4, 241),
        (5, 255),
        (6, 241),
        (7, 241),
    ] {
        let mut wrong = bytes;
        wrong[place] = byte;
        assert_eq!(ChopSettings::from_bytes(wrong), None, "{place} {byte}");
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
