use core::f64::consts::TAU;

/// Returns a sine with a frequency given as a part of the sample rate.
pub(crate) fn sine(frequency: f64, level: f64, length: u32) -> Vec<f64> {
    (0..length)
        .map(|place| level * (TAU * frequency * f64::from(place)).sin())
        .collect()
}

/// Returns noise from a linear congruential generator, between `-level` and `level`.
pub(crate) fn noise(level: f64, length: u32) -> Vec<f64> {
    let mut state = 1_u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state.cast_signed()) / f64::from(1_u32 << 31)
    };
    (0..length).map(|_| level * next()).collect()
}

/// Returns the level of a sine of `frequency` in `samples`, by its correlation.
pub(crate) fn level(samples: &[f64], frequency: f64) -> f64 {
    let (mut sine, mut cosine, mut count) = (0.0, 0.0, 0.0);
    for sample in samples {
        let turn = TAU * frequency * count;
        sine += sample * turn.sin();
        cosine += sample * turn.cos();
        count += 1.0;
    }
    2.0 * f64::hypot(sine, cosine) / count
}

pub(crate) fn power(samples: impl Iterator<Item = f64>) -> f64 {
    samples.map(|sample| sample * sample).sum()
}

/// Returns a WAV file with the samples of all channels in turns.
pub(crate) fn wav(rate: u32, channels: u16, bits: u16, samples: &[f64]) -> Vec<u8> {
    let bytes = usize::from(bits / 8);
    let full_scale = f64::from(1_u32 << (bits - 1));
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| {
            #[expect(clippy::cast_possible_truncation, reason = "samples are at most 1")]
            let value = (sample * full_scale).round().min(full_scale - 1.0) as i32;
            value.to_le_bytes().into_iter().take(bytes)
        })
        .collect();
    let frame = channels * (bits / 8);
    let mut format = Vec::new();
    format.extend(1_u16.to_le_bytes());
    format.extend(channels.to_le_bytes());
    format.extend(rate.to_le_bytes());
    format.extend((rate * u32::from(frame)).to_le_bytes());
    format.extend(frame.to_le_bytes());
    format.extend(bits.to_le_bytes());
    riff(&[(b"fmt ", &format), (b"data", &data)])
}

pub(crate) fn riff(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut file = b"RIFF\0\0\0\0WAVE".to_vec();
    for (name, chunk) in chunks {
        file.extend(*name);
        file.extend(u32::try_from(chunk.len()).unwrap().to_le_bytes());
        file.extend(*chunk);
        if chunk.len() % 2 == 1 {
            file.push(0);
        }
    }
    let length = u32::try_from(file.len() - 8).unwrap();
    file[4..8].copy_from_slice(&length.to_le_bytes());
    file
}
