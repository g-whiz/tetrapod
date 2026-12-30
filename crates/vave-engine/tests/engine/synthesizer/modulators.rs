use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place,
    SlotIndex, Source, VoiceIndex,
};

use super::{
    pitches::{cents_above, hertz},
    stage::{BLOCK, Press, Stage, cutoff, down, number, plain, seconds, up},
};

const ATTACK: u8 = 0;
const DECAY: u8 = 2;
const SUSTAIN: u8 = 3;
const RELEASE: u8 = 4;

/// Returns how far a voice lies to the right from 0 to 1 in each part of 256 frames, or
/// `None` in silence. An envelope with these times moves it there from the middle. No voice
/// may sound any more from the frame `limit_at` on.
fn places(
    settings: &[(u8, Norm)],
    [attack, release]: [Norm; 2],
    presses: &[Press],
    limit_at: Option<u32>,
) -> Vec<Option<f32>> {
    let mut stage = Stage::new(settings);
    let slot = SlotIndex::new(0).unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope);
    stage.apply(PatchChange::Slot(slot, Some(envelope)));
    let patch = stage.modulation.patch();
    let base = |number, value| {
        let parameter = patch.parameter(Place::Slot(slot), number).unwrap();
        PatchChange::Base(parameter, value)
    };
    let target = patch.parameter(Place::Instrument, number::PAN).unwrap();
    let amount = Amount::new(8192).unwrap();
    let connection = Connection::new(Source::Slot(slot), target, amount);
    let changes = [
        base(ATTACK, attack),
        base(SUSTAIN, Norm::ONE),
        base(RELEASE, release),
        PatchChange::Connection(ConnectionIndex::new(0).unwrap(), Some(connection)),
    ];
    for change in changes {
        stage.apply(change);
    }
    stage.press(presses);
    if let Some(frame) = limit_at {
        stage.run(frame);
        stage.synthesizer.limit_voices(0, &mut stage.modulation);
    }
    stage.run(16_384);
    let [left, right] = &stage.audio;
    let energy = |samples: &[f32]| samples.iter().map(|sample| sample * sample).sum::<f32>();
    left.chunks(256)
        .zip(right.chunks(256))
        .map(|(left, right)| {
            let (left, right) = (energy(left), energy(right));
            (left + right > 1e-6).then_some((right - left) / (left + right))
        })
        .collect()
}

#[test]
fn the_end_of_a_note_releases_its_modulators() {
    let mut settings = plain();
    settings.push((number::RELEASE, seconds(5.0, 10.0)));
    let presses = [down(0, 0, 60, 128), up(8192, 0)];
    let places = places(&settings, [Norm::ZERO; 2], &presses, None);
    assert!(places[20].unwrap() > 0.99);
    assert!(places[40].unwrap().abs() < 0.01);
}

#[test]
fn a_voice_that_is_too_many_releases_its_modulators() {
    let presses = [down(0, 0, 60, 128)];
    let places = places(&plain(), [Norm::ZERO; 2], &presses, Some(8192));
    assert!(places[31].unwrap() > 0.99);
    assert!(places[33].unwrap().abs() < 0.01);
}

#[test]
fn a_note_after_a_release_starts_an_envelope_from_zero() {
    let times = [seconds(1.0, 10.0), Norm::ZERO];
    let presses = [down(0, 0, 60, 128), up(4096, 0), down(8192, 1, 60, 128)];
    let places = places(&plain(), times, &presses, None);
    assert!(places[14].unwrap() > 0.1);
    assert_eq!(places[31], None);
    assert!(places[32].unwrap().abs() < 0.02);
}

#[test]
fn an_envelope_on_the_cutoff_moves_all_notes_of_a_chord_alike() {
    const RELEASED_AT: u32 = 24_576;
    let mut settings = plain();
    settings.extend([
        (number::CUTOFF, cutoff(200.0)),
        (number::RELEASE, seconds(5.0, 10.0)),
    ]);
    let mut stage = Stage::new(&settings);
    let slot = SlotIndex::new(0).unwrap();
    let envelope = Modulator::new(ModulatorKind::Envelope);
    stage.apply(PatchChange::Slot(slot, Some(envelope)));
    let patch = stage.modulation.patch();
    let target = patch.parameter(Place::Instrument, number::CUTOFF).unwrap();
    let bases = [(ATTACK, 0.5), (DECAY, 0.5), (RELEASE, 0.1)].map(|(number, time)| {
        let parameter = patch.parameter(Place::Slot(slot), number).unwrap();
        PatchChange::Base(parameter, seconds(time, 10.0))
    });
    let opening = Connection::new(Source::Slot(slot), target, Amount::new(8192).unwrap());
    let by_key = Connection::new(Source::NoteLevel, target, Amount::ZERO);
    for change in bases {
        stage.apply(change);
    }
    for (number, connection) in (0..).zip([opening, by_key]) {
        let index = ConnectionIndex::new(number).unwrap();
        stage.apply(PatchChange::Connection(index, Some(connection)));
    }
    stage.press(&[
        down(0, 0, 48, 128),
        down(4096, 1, 55, 64),
        down(8192, 2, 64, 100),
        up(16_384, 2),
        up(20_480, 0),
        up(RELEASED_AT, 1),
    ]);
    let mut heard = Vec::new();
    for block in 1..=256 {
        stage.run(block * BLOCK);
        let sounding = 1
            + usize::from(block * BLOCK > 4096 + BLOCK)
            + usize::from(block * BLOCK > 8192 + BLOCK);
        let values = VoiceIndex::all().map(|voice| stage.modulation.voice_value(target, voice));
        let values: Vec<f32> = values.take(sounding).collect();
        assert!(
            values
                .iter()
                .all(|value| value.to_bits() == values[0].to_bits()),
            "{values:?}"
        );
        heard.push(values[0]);
    }
    let [before, after] = [RELEASED_AT / BLOCK, 256].map(|block| heard[block as usize - 1]);
    assert!(
        before > 1000.0,
        "the last held key keeps the filter open: {before}"
    );
    assert!(
        (after - 200.0).abs() < 1.0,
        "the filter is closed again: {after}"
    );
}

#[test]
fn a_new_mix_leads_to_the_other_oscillator() {
    let mut settings = plain();
    settings.push((number::INTERVAL, Norm::saturating(16_384 + 8192)));
    let mut stage = Stage::new(&settings);
    stage.press(&[down(0, 0, 57, 128)]);
    stage.run(4096);
    stage.set(number::MIX, Norm::ONE);
    stage.run(44_100);
    let cents = cents_above(&stage.audio[0][5000..], hertz(69.0));
    assert!(cents.abs() < 0.1, "{cents}");
    let settings = [settings, vec![(number::MIX, Norm::ONE)]].concat();
    let alone = Stage::play(&settings, &[down(0, 0, 57, 128)], 44_100);
    for (sample, expected) in stage.audio[0][8000..].iter().zip(&alone[8000..]) {
        assert!((sample - expected).abs() < 1e-3);
    }
}
