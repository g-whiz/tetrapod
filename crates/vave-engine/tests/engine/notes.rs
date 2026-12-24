use vave_engine::note::{note_values, pan_gains};
use vave_mod::{Amount, Norm, NoteValues};
use vave_seq::{Balance, FineOffset, Frame, Key, Level, NoteId, NoteNumber, NoteStart, Tuning};

#[test]
fn every_value_of_a_note_reaches_the_modulation() {
    let number = NoteNumber::new(61).unwrap();
    let pitch = Tuning::EQUAL.pitch(number, FineOffset::new(30).unwrap(), Key::C);
    let note = NoteStart::new(Frame::new(9).unwrap(), NoteId::new(5), number, pitch, 1234)
        .with_level(Level::new(32).unwrap())
        .with_pan(Balance::new(-16).unwrap())
        .with_engine_value(Balance::new(48).unwrap());
    let expected = NoteValues::new(1234, pitch.semitones(), Norm::new(8192).unwrap())
        .with_pan(Amount::new(-4096).unwrap())
        .with_engine_value(Amount::new(12_288).unwrap());
    assert!(pitch.semitones() > 61.0);
    assert_eq!(note_values(note), expected);
}

fn amount(value: i16) -> Amount {
    Amount::new(value).unwrap()
}

#[test]
fn a_pan_keeps_the_power_and_follows_a_quarter_turn() {
    for step in -64..=64_i16 {
        let pan = f32::from(step) / 64.0;
        let [left, right] = pan_gains(pan, Amount::ZERO);
        let angle = (pan + 1.0) * core::f32::consts::FRAC_PI_4;
        assert!((left - angle.cos()).abs() < 1e-6, "{pan}");
        assert!((right - angle.sin()).abs() < 1e-6, "{pan}");
        assert!((left * left + right * right - 1.0).abs() < 2e-6, "{pan}");
        assert_eq!(pan_gains(0.0, amount(step * 256)), [left, right]);
    }
}

#[test]
fn the_pan_of_a_note_moves_that_of_the_voice_up_to_the_ends() {
    assert_eq!(pan_gains(-0.5, amount(8192)), pan_gains(0.0, Amount::ZERO));
    assert_eq!(pan_gains(0.25, amount(4096)), pan_gains(0.5, Amount::ZERO));
    let ends = [(-1.0, amount(-16_384)), (1.0, Amount::ONE)];
    for (pan, note) in ends {
        assert_eq!(pan_gains(pan, note), pan_gains(pan, Amount::ZERO));
    }
    let [left, right] = pan_gains(1.0, Amount::ONE);
    assert!(left == 0.0 && (right - 1.0).abs() < 1e-6);
}

#[test]
fn a_pan_that_is_no_number_gives_finite_gains() {
    let left_end = pan_gains(-1.0, Amount::ZERO);
    assert_eq!(pan_gains(f32::NAN, Amount::ONE), left_end);
    assert_eq!(pan_gains(f32::NEG_INFINITY, Amount::ONE), left_end);
    assert_eq!(
        pan_gains(f32::INFINITY, Amount::ZERO),
        pan_gains(1.0, Amount::ZERO)
    );
}
