use core::error::Error;

use vave_dsp::decoder::{DecodeError, Decoder, Speed};
use vave_engine::{Recording, RecordingError};

fn refusal(data: &[u8], sample_rate: f32, samples: u32, beats: f32) -> Option<RecordingError> {
    Recording::new(data, sample_rate, samples, beats).err()
}

#[test]
fn a_recording_keeps_what_it_was_given() {
    let data = [7; 1024];
    let recording = Recording::new(&data, 22_050.0, 2020, 0.5).unwrap();
    assert_eq!(recording.samples(), 2020);
    assert_eq!(
        (recording.sample_rate(), recording.beats()),
        (22_050.0, 0.5)
    );
}

#[test]
fn a_recording_plays_its_samples_and_none_of_the_surplus() {
    let mut data = [0; 512];
    data[256..258].copy_from_slice(&i16::MIN.to_le_bytes());
    data[260..].fill(0x77);
    for samples in [506, 507, 508, 700, 701, 1010] {
        let recording = Recording::new(&data, 44_100.0, samples, 1.0).unwrap();
        let mut decoder = Decoder::new(Speed::new(1.0).unwrap());
        decoder.start_at(500);
        let mut output = [9.0; 600];
        recording.render(&mut decoder, &mut output).unwrap();
        let end = usize::try_from(samples).unwrap() - 500;
        assert!(output[5..end].iter().all(|sample| *sample != 0.0));
        assert!(
            output[end..].iter().all(|sample| *sample == 0.0),
            "{samples}"
        );
    }
}

#[test]
fn a_recording_refuses_another_number_of_samples_than_its_blocks_hold() {
    let data = [0; 512];
    for samples in [506, 507, 1010] {
        assert_eq!(refusal(&data, 1.0, samples, 1.0), None);
    }
    for samples in [0, 1, 505, 1011, u32::MAX] {
        let refusal = refusal(&data, 1.0, samples, 1.0);
        assert_eq!(refusal, Some(RecordingError::Samples), "{samples}");
    }
    let long = vec![0; 256 * 4000];
    assert_eq!(refusal(&long, 1.0, 1, 1.0), Some(RecordingError::Samples));
    assert_eq!(refusal(&[], 1.0, 1, 1.0), Some(RecordingError::Samples));
    assert_eq!(refusal(&[], 1.0, 0, 1.0), Some(RecordingError::Samples));
}

#[test]
fn a_recording_refuses_damaged_data_in_any_block() {
    let data = [0; 1024];
    for length in (1..1024).filter(|length| length % 256 != 0) {
        let expected = Some(RecordingError::Data(DecodeError::Truncated));
        assert_eq!(refusal(&data[..length], 1.0, 1, 1.0), expected, "{length}");
    }
    for block in 0..4 {
        let mut data = data;
        data[256 * block + 2] = 88;
        assert_eq!(refusal(&data, 1.0, 2020, 1.0), None);
        data[256 * block + 2] = 89;
        let error = refusal(&data, 1.0, 2020, 1.0).unwrap();
        assert_eq!(error, RecordingError::Data(DecodeError::StepIndex));
        assert_eq!(error.source().unwrap().to_string(), "step index above 88");
    }
}

#[test]
fn a_recording_refuses_a_rate_and_beats_that_are_no_lengths() {
    let data = [0; 256];
    for number in [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            refusal(&data, number, 1, 1.0),
            Some(RecordingError::SampleRate)
        );
        assert_eq!(refusal(&data, 1.0, 1, number), Some(RecordingError::Beats));
    }
    for number in [f32::MIN_POSITIVE, f32::MAX] {
        assert_eq!(refusal(&data, number, 1, number), None);
    }
}
