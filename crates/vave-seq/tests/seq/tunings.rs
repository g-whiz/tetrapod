use vave_seq::{BuiltInTuning, FineOffset, Key, Mode, NoteNumber, OCTAVE, Tuning, TuningOffset};

/// The steps from each degree to the next one, in tenths of a cent.
fn steps(mode: Mode, tuning: BuiltInTuning, key: Key) -> Vec<i32> {
    let tuning = Tuning::from(tuning);
    let degrees = mode.semitones().iter().copied().chain([12]);
    let pitches: Vec<_> = degrees
        .map(|semitone| {
            let note = NoteNumber::new(48 + key.semitones() + semitone).unwrap();
            tuning.pitch(note, FineOffset::ZERO, key).tenths()
        })
        .collect();
    pitches.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

#[test]
fn the_maqamat_have_their_steps_in_every_key() {
    let table = [
        (Mode::Rast, BuiltInTuning::Rast, [4, 3, 3, 4, 4, 3, 3]),
        (Mode::Bayati, BuiltInTuning::Bayati, [3, 3, 4, 4, 2, 4, 4]),
        (Mode::Sikah, BuiltInTuning::Sikah, [3, 4, 4, 3, 3, 4, 3]),
        (Mode::Huzam, BuiltInTuning::Huzam, [3, 4, 2, 6, 2, 4, 3]),
        (Mode::Saba, BuiltInTuning::Saba, [3, 3, 2, 6, 2, 4, 4]),
    ];
    for (mode, tuning, quarter_tones) in table {
        for key in 0..12 {
            let key = Key::new(key).unwrap();
            assert_eq!(
                steps(mode, tuning, key),
                quarter_tones.map(|step| step * 500)
            );
        }
    }
}

#[test]
fn modes_ascend_from_their_key_within_an_octave() {
    for mode in Mode::ALL {
        let semitones = mode.semitones();
        assert_eq!(semitones.first(), Some(&0));
        assert!(semitones.is_sorted_by(|low, high| low < high));
        assert!(semitones.iter().all(|semitone| *semitone < 12));
    }
    assert_eq!(Mode::ALL.len(), 18);
}

#[test]
fn an_offset_applies_in_every_octave_and_moves_with_the_key() {
    let mut offsets = [TuningOffset::ZERO; OCTAVE];
    offsets[3] = TuningOffset::new(-147).unwrap();
    let tuning = Tuning::new(offsets);
    let key = Key::new(10).unwrap();
    for note in 0..=127 {
        let number = NoteNumber::new(note).unwrap();
        let pitch = tuning.pitch(number, FineOffset::new(25).unwrap(), key);
        let offset = if note % 12 == 1 { -147 } else { 0 };
        assert_eq!(pitch.tenths(), i32::from(note) * 1000 + 250 + offset);
    }
}

#[test]
fn equal_temperament_gives_whole_semitones() {
    for note in 0..=127 {
        let number = NoteNumber::new(note).unwrap();
        let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
        assert_eq!(pitch.semitones().to_bits(), f32::from(note).to_bits());
    }
}

#[test]
fn offsets_and_keys_stay_in_their_range() {
    for (tenths, is_valid) in [
        (-12_001, false),
        (-12_000, true),
        (12_000, true),
        (12_001, false),
    ] {
        assert_eq!(TuningOffset::new(tenths).is_ok(), is_valid);
    }
    assert!(Key::new(11).is_ok());
    assert!(Key::new(12).is_err());
}

#[test]
fn an_octave_down_gives_a_pitch_below_note_0() {
    let tuning = Tuning::new([TuningOffset::new(-12_000).unwrap(); 12]);
    let note = NoteNumber::new(0).unwrap();
    let pitch = tuning.pitch(note, FineOffset::ZERO, Key::C);
    assert_eq!((pitch.tenths(), pitch.semitones()), (-12_000, -12.0));
}
