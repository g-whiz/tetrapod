use core::error::Error;

use vave_dsp::decoder::DecodeError;
use vave_engine::{Recording, RecordingError};

fn refusal(data: &[u8], sample_rate: f32, samples: u32, beats: f32) -> Option<RecordingError> {
    Recording::new(data, sample_rate, samples, beats).err()
}

#[test]
fn a_recording_keeps_what_it_was_given() {
    let data = [7; 1024];
    let recording = Recording::new(&data, 22_050.0, 2020, 0.5).unwrap();
    assert_eq!(recording.data(), data);
    assert_eq!(recording.samples(), 2020);
    assert_eq!(
        (recording.sample_rate(), recording.beats()),
        (22_050.0, 0.5)
    );
}

#[test]
fn a_recording_refuses_more_samples_than_its_data_holds() {
    let data = [0; 512];
    for samples in [1, 505, 506, 1010] {
        assert_eq!(refusal(&data, 1.0, samples, 1.0), None);
    }
    for samples in [0, 1011, u32::MAX] {
        assert_eq!(
            refusal(&data, 1.0, samples, 1.0),
            Some(RecordingError::Samples)
        );
    }
    assert_eq!(refusal(&[], 1.0, 1, 1.0), Some(RecordingError::Samples));
    assert_eq!(refusal(&[], 1.0, 0, 1.0), Some(RecordingError::Samples));
}

#[test]
fn a_recording_refuses_damaged_data_in_any_block() {
    let data = [0; 1024];
    for length in 1..1024 {
        let expected = (length % 256 != 0).then_some(RecordingError::Data(DecodeError::Truncated));
        assert_eq!(refusal(&data[..length], 1.0, 1, 1.0), expected, "{length}");
    }
    for block in 0..4 {
        let mut data = data;
        data[256 * block + 2] = 88;
        assert_eq!(refusal(&data, 1.0, 1, 1.0), None);
        data[256 * block + 2] = 89;
        let error = refusal(&data, 1.0, 1, 1.0).unwrap();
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
