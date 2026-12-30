use vave_dsp::{TICK_FRAMES, decoder::Speed, three_bit::Decoder};
use vave_engine::{Recording, SampleFormat, voices::Reader};

const TICK: usize = TICK_FRAMES as usize;

/// A note can start inside a tick, and its first render is then shorter than the others.
#[test]
fn a_crossfade_that_starts_inside_a_tick_rises_evenly_and_stops_at_the_new_place() {
    let mut data = vec![0; 192 * 8];
    for block in data[192 * 4..].as_chunks_mut::<192>().0 {
        block[..2].copy_from_slice(&16_384_i16.to_le_bytes());
    }
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 505 * 8, 1).unwrap();
    for frames in [32_u16, 64, 96, 128] {
        for first in 1..=TICK {
            let mut reader = Reader::from(Decoder::new(Speed::new(1.0).unwrap()));
            reader.move_to(505 * 5, frames);
            let mut output = vec![0.0; first];
            reader.render(&recording, &mut output).unwrap();
            for _ in 0..5 {
                let mut tick = [0.0; TICK];
                reader.render(&recording, &mut tick).unwrap();
                output.extend(tick);
            }
            assert!(!reader.is_moving());
            let step = 0.5 / f32::from(frames);
            for (frame, pair) in output.windows(2).enumerate() {
                let rise = pair[1] - pair[0];
                let expected = if frame + 1 < usize::from(frames) {
                    step
                } else {
                    0.0
                };
                assert!(
                    (rise - expected).abs() < 1e-5,
                    "{frames} {first} {frame}: {rise} is not {expected}"
                );
            }
        }
    }
}
