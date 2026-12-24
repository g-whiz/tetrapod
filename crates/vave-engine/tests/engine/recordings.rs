use core::error::Error;

use vave_dsp::{
    decoder::{self, DecodeError, Speed},
    three_bit,
};
use vave_engine::{Recording, RecordingError, SampleFormat};

/// Both formats with the bytes of one of their blocks.
const FORMATS: [(SampleFormat, usize); 2] =
    [(SampleFormat::ThreeBit, 192), (SampleFormat::FourBit, 256)];

fn refusal(
    format: SampleFormat,
    data: &[u8],
    sample_rate: f32,
    samples: u32,
    bars: u8,
) -> Option<RecordingError> {
    Recording::new(format, data, sample_rate, samples, bars).err()
}

/// Renders `frames` samples from sample `start` on at their original speed.
fn play(recording: &Recording<'_>, start: u32, frames: usize) -> Vec<f32> {
    let speed = Speed::new(1.0).unwrap();
    let mut output = vec![9.0; frames];
    match recording.format() {
        SampleFormat::ThreeBit => {
            let mut decoder = three_bit::Decoder::new(speed);
            decoder.start_at(start);
            recording.render_three_bit(&mut decoder, &mut output)
        }
        SampleFormat::FourBit => {
            let mut decoder = decoder::Decoder::new(speed);
            decoder.start_at(start);
            recording.render_four_bit(&mut decoder, &mut output)
        }
    }
    .unwrap();
    output
}

#[test]
fn a_recording_keeps_what_it_was_given() {
    let data = [7; 1024];
    for (format, block) in FORMATS {
        for bars in 1..=4 {
            let recording =
                Recording::new(format, &data[..4 * block], 22_050.0, 2020, bars).unwrap();
            assert_eq!((recording.format(), recording.samples()), (format, 2020));
            assert_eq!(
                (recording.sample_rate(), recording.bars()),
                (22_050.0, bars)
            );
        }
    }
}

#[test]
fn a_recording_plays_its_samples_and_none_of_the_surplus() {
    for (format, block) in FORMATS {
        let mut data = vec![0; 2 * block];
        data[block..block + 2].copy_from_slice(&i16::MIN.to_le_bytes());
        for samples in [506, 507, 508, 700, 701, 1010] {
            let recording = Recording::new(format, &data, 44_100.0, samples, 1).unwrap();
            let output = play(&recording, 500, 600);
            let end = usize::try_from(samples).unwrap() - 500;
            assert!(output[5..end].iter().all(|sample| *sample < 0.0));
            assert!(
                output[end..].iter().all(|sample| *sample == 0.0),
                "{format:?} {samples}"
            );
        }
    }
}

#[test]
fn the_same_bytes_play_in_the_format_that_the_recording_states() {
    let mut data = [0; 768];
    data[..2].copy_from_slice(&8192_i16.to_le_bytes());
    data[192..194].copy_from_slice(&16_384_i16.to_le_bytes());
    data[256..258].copy_from_slice(&(-8192_i16).to_le_bytes());
    let three = Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 2020, 1).unwrap();
    let four = Recording::new(SampleFormat::FourBit, &data, 44_100.0, 1515, 1).unwrap();
    assert_eq!(play(&three, 505, 1), [0.5]);
    assert_eq!(play(&four, 505, 1), [-0.25]);
}

#[test]
fn a_decoder_of_the_other_format_plays_silence_and_stays_where_it_is() {
    let mut data = [0; 768];
    for block in 0..4 {
        data[192 * block..192 * block + 2].copy_from_slice(&8192_i16.to_le_bytes());
    }
    data[256..258].copy_from_slice(&16_384_i16.to_le_bytes());
    let three = Recording::new(SampleFormat::ThreeBit, &data[..192], 1.0, 505, 1).unwrap();
    let four = Recording::new(SampleFormat::FourBit, &data[..256], 1.0, 505, 1).unwrap();
    let speed = Speed::new(1.0).unwrap();
    let expected = Err(RecordingError::Format);

    let mut decoder = three_bit::Decoder::new(speed);
    let mut output = [9.0; 505];
    assert_eq!(four.render_three_bit(&mut decoder, &mut output), expected);
    assert_eq!(output, [0.0; 505]);
    three.render_three_bit(&mut decoder, &mut output).unwrap();
    assert_eq!(output, [0.25; 505]);

    let mut decoder = decoder::Decoder::new(speed);
    let mut output = [9.0; 505];
    assert_eq!(three.render_four_bit(&mut decoder, &mut output), expected);
    assert_eq!(output, [0.0; 505]);
    four.render_four_bit(&mut decoder, &mut output[..192])
        .unwrap();
    assert_eq!(output[..192], [0.25; 192]);
}

#[test]
fn a_recording_refuses_another_number_of_samples_than_its_blocks_hold() {
    let expected = Some(RecordingError::Samples);
    for (format, block) in FORMATS {
        let data = vec![0; 2 * block];
        for samples in [506, 507, 1010] {
            assert_eq!(refusal(format, &data, 1.0, samples, 1), None);
        }
        for samples in [0, 1, 505, 1011, u32::MAX] {
            let refusal = refusal(format, &data, 1.0, samples, 1);
            assert_eq!(refusal, expected, "{format:?} {samples}");
        }
        let long = vec![0; block * 4000];
        assert_eq!(refusal(format, &long, 1.0, 1, 1), expected);
        assert_eq!(refusal(format, &[], 1.0, 1, 1), expected);
        assert_eq!(refusal(format, &[], 1.0, 0, 1), expected);
    }
}

#[test]
fn a_recording_refuses_damaged_data_in_any_block() {
    for (format, block_bytes) in FORMATS {
        let data = vec![0; 4 * block_bytes];
        for length in (1..data.len()).filter(|length| length % block_bytes != 0) {
            let expected = Some(RecordingError::Data(DecodeError::Truncated));
            let refusal = refusal(format, &data[..length], 1.0, 1, 1);
            assert_eq!(refusal, expected, "{format:?} {length}");
        }
        for block in 0..4 {
            let mut data = data.clone();
            data[block_bytes * block + 2] = 88;
            assert_eq!(refusal(format, &data, 1.0, 2020, 1), None);
            data[block_bytes * block + 2] = 89;
            let error = refusal(format, &data, 1.0, 2020, 1).unwrap();
            assert_eq!(error, RecordingError::Data(DecodeError::StepIndex));
            assert_eq!(error.source().unwrap().to_string(), "step index above 88");
        }
    }
}

#[test]
fn a_recording_refuses_a_rate_that_is_no_rate() {
    for (format, block) in FORMATS {
        let data = vec![0; block];
        for rate in [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let refusal = refusal(format, &data, rate, 1, 1);
            assert_eq!(refusal, Some(RecordingError::SampleRate));
        }
        for rate in [f32::MIN_POSITIVE, f32::MAX] {
            assert_eq!(refusal(format, &data, rate, 1, 1), None);
        }
    }
}

#[test]
fn a_recording_has_one_to_four_bars() {
    for (format, block) in FORMATS {
        let data = vec![0; block];
        for bars in 0..=u8::MAX {
            let expected = (!(1..=4).contains(&bars)).then_some(RecordingError::Bars);
            assert_eq!(refusal(format, &data, 1.0, 1, bars), expected, "{bars}");
        }
    }
}
