use audio_codec_algorithms::decode_adpcm_ima_ms;
use vave_dsp::decoder::{DecodeError, Speed};

use crate::support::range::assert_range;

#[test]
fn a_speed_keeps_its_range() {
    assert_range(Speed::new, Speed::value, 0.015_625, 4.0);
}

/// Decodes blocks of 256 bytes with a decoder that this project did not write.
fn reference(data: &[u8]) -> Vec<i16> {
    let mut samples = vec![0; data.len() / 256 * 505];
    for (block, decoded) in data
        .as_chunks::<256>()
        .0
        .iter()
        .zip(samples.as_chunks_mut::<505>().0)
    {
        decode_adpcm_ima_ms(block, false, decoded).unwrap();
    }
    samples
}

#[test]
fn the_reference_decoder_reads_the_block_format() {
    let mut data = [0; 512];
    data[..5].copy_from_slice(&[0xe8, 0x03, 0, 0, 0xf7]);
    data[256..260].copy_from_slice(&[0x18, 0xfc, 16, 0]);
    let samples = reference(&data);
    assert_eq!(samples.len(), 1010);
    assert_eq!(samples[..5], [1000, 1011, 981, 985, 988]);
    assert_eq!(samples[505..508], [-1000, -996, -993]);
}

#[test]
fn a_decoding_error_says_what_is_wrong() {
    let text = [DecodeError::Truncated, DecodeError::StepIndex].map(|error| error.to_string());
    assert_eq!(text, ["data ends inside a block", "step index above 88"]);
}
