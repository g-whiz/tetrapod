use vave_mod::{Amount, Connection, ConnectionIndex, Norm, PatchChange, Place, Source};

use super::stage::{BLOCK, NOISE, Stage, cutoff, down, largest, number, plain, share};

/// The pitch at which the key tracking changes nothing.
const CENTRE: u8 = 36;
/// The number of samples of a note.
const LENGTH: u32 = 4096;

/// Returns the setting for a number of octaves of the cutoff for each octave of the pitch.
fn key_track(octaves: f64) -> (u8, Norm) {
    (number::KEY_TRACK, share(octaves / 2.5))
}

/// Returns settings with noise through a filter, so the sound shows only the cutoff and not the
/// pitch.
fn noise(hertz: f64) -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::FIRST_SHAPE, NOISE),
        (number::CUTOFF, cutoff(hertz)),
    ]);
    settings
}

fn note(settings: &[(u8, Norm)], changes: &[(u8, Norm)], key: u8) -> Vec<f32> {
    let settings = [settings, changes].concat();
    Stage::play(&settings, &[down(0, 0, key, 128)], LENGTH)
}

/// Returns the largest difference of two sounds as a share of the largest sample.
fn difference(first: &[f32], second: &[f32]) -> f32 {
    let pairs = first.iter().zip(second);
    let differences: Vec<f32> = pairs.map(|(first, second)| first - second).collect();
    largest(&differences) / largest(second)
}

#[test]
fn the_cutoff_rises_by_its_octaves_for_each_octave_above_the_centre() {
    for (octaves, key, hertz) in [
        (1.0, 48, 1000.0),
        (1.0, 24, 250.0),
        (0.5, 60, 1000.0),
        (2.5, 48, 500.0 * 2.5_f64.exp2()),
        (2.5, 24, 500.0 / 2.5_f64.exp2()),
        (2.5, 96, 20_000.0),
        (2.5, 12, 20.0),
    ] {
        let tracked = note(&noise(500.0), &[key_track(octaves)], key);
        let expected = note(&noise(hertz), &[], key);
        let error = difference(&tracked, &expected);
        assert!(error < 0.005, "{error} at key {key} with {octaves}");
    }
}

#[test]
fn the_note_at_the_centre_and_a_filter_without_key_tracking_stay_the_same() {
    let still = note(&noise(500.0), &[], CENTRE);
    assert!(
        note(&noise(500.0), &[key_track(2.5)], CENTRE) == still,
        "C2 keeps its cutoff"
    );
    let high = note(&noise(500.0), &[], CENTRE + 24);
    assert!(
        note(&noise(500.0), &[key_track(0.0)], CENTRE + 24) == high,
        "0 % tracks nothing"
    );
}

#[test]
fn the_pitch_of_the_oscillators_does_not_move_the_cutoff() {
    let settings = [noise(500.0), vec![key_track(1.0)]].concat();
    let still = note(&settings, &[], 48);
    let moved = [(number::PITCH, Norm::ONE), (number::INTERVAL, Norm::ONE)];
    assert!(
        note(&settings, &moved, 48) == still,
        "only the note moves the cutoff"
    );
}

#[test]
fn a_change_reaches_a_note_that_sounds() {
    let mut stage = Stage::new(&noise(500.0));
    stage.press(&[down(0, 0, 60, 128)]);
    stage.run(BLOCK);
    let (number, value) = key_track(1.0);
    stage.set(number, value);
    stage.run(LENGTH);
    let expected = note(&noise(2000.0), &[], 60);
    let settled = 2048;
    let error = difference(&stage.audio[0][settled..], &expected[settled..]);
    assert!(error < 0.005, "{error}");
}

/// The source has its centre at note 60, so at note 48 it lowers the cutoff by the octave by which
/// the parameter raises it.
#[test]
fn the_source_and_the_parameter_add_up() {
    let mut stage = Stage::new(&[noise(500.0), vec![key_track(1.0)]].concat());
    let patch = stage.modulation.patch();
    let target = patch.parameter(Place::Instrument, number::CUTOFF).unwrap();
    let amount = Amount::new(8220).unwrap();
    let connection = Connection::new(Source::KeyTracking, target, amount);
    let place = ConnectionIndex::new(0).unwrap();
    stage.apply(PatchChange::Connection(place, Some(connection)));
    stage.press(&[down(0, 0, 48, 128)]);
    stage.run(LENGTH);
    let error = difference(&stage.audio[0], &note(&noise(500.0), &[], 48));
    assert!(error < 0.005, "{error}");
}

/// At note 48, the parameter raises the cutoff by up to 2.5 octaves, which is as much as the other
/// connection gives directly.
#[test]
fn a_moved_parameter_has_a_value_for_each_voice() {
    let chord = |parameter: u8, amount: Amount| {
        let mut stage = Stage::new(&noise(500.0));
        let patch = stage.modulation.patch();
        let target = patch.parameter(Place::Instrument, parameter).unwrap();
        let connection = Connection::new(Source::NoteLevel, target, amount);
        let place = ConnectionIndex::new(0).unwrap();
        stage.apply(PatchChange::Connection(place, Some(connection)));
        stage.press(&[down(0, 0, 48, 128), down(0, 1, 48, 64)]);
        stage.run(LENGTH);
        stage.audio[0].clone()
    };
    let tracked = chord(number::KEY_TRACK, Amount::ONE);
    let expected = chord(number::CUTOFF, Amount::new(4110).unwrap());
    let error = difference(&tracked, &expected);
    assert!(error < 0.005, "{error}");
    let still = chord(number::KEY_TRACK, Amount::ZERO);
    assert!(difference(&still, &expected) > 0.1);
}
