use core::f64::consts::FRAC_PI_2;
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read as _, Write},
    path::Path,
};

use crate::{BLOCK_SAMPLES, Error, Format, Recording, Treble, encode, resample};

/// How to call the program.
pub const USAGE: &str = "\
usage: vave-samples [OPTION]... INPUT.wav OUTPUT

Turns a part of a WAV file into compressed samples. The channels are summed, and the
loudest sample is set to -1 dBFS. The rate moves a little, so that the samples fill
their last block and a loop needs no silence. The program prints the exact rate.

  --bits 3|4       bits of each sample (default 3)
  --rate HERTZ     sample rate, from 8000 to 48000 (default 22050)
  --start SECONDS  start of the part (default 0)
  --end SECONDS    end of the part (default: the end of the file)
  --fade SECONDS   fade at the end of the part, up to 0.5 (default 0.03)
  --shaping PART   noise moved from high to low frequencies, from 0 to 0.9 (default 0)
  --boost          raise the treble by what the player takes from it
";

const LARGEST_FILE: u64 = 256 << 20;
const SHORTEST_PART: f64 = 0.01;
const LONGEST_PART: f64 = 60.0;
/// The loudest sample that is encoded, -1 dBFS.
const PEAK: f64 = 0.891_250_938;
/// The peak below which a part counts as silent, -80 dBFS.
const SILENCE: f64 = 1e-4;

struct Options {
    format: Format,
    rate: f64,
    start: f64,
    end: Option<f64>,
    fade: f64,
    shaping: f64,
    treble: Treble,
}

/// Runs the program with its arguments and prints the facts about the samples to
/// `output`.
///
/// # Errors
///
/// Returns an error if the arguments, the file, or the wanted part are not usable, and
/// writes no samples then. Returns [`Error::File`] too if it cannot write.
pub fn run(arguments: &[OsString], output: &mut impl Write) -> Result<(), Error> {
    let (options, [input, target]) = parse(arguments).ok_or(Error::Usage)?;
    let recording = read(input)?;
    let old_rate = f64::from(recording.rate());
    let mut part = cut(&recording, &options)?;
    fade(&mut part, options.fade * old_rate);

    let seconds = count(part.len()) / old_rate;
    let samples = blocks(seconds * options.rate) * BLOCK_SAMPLES;
    let mut resampled = resample(&part, samples, options.treble);
    let gain = normalize(&mut resampled)?;
    let data = encode(&resampled, options.format, options.shaping);

    fs::write(target, &data)?;
    writeln!(output, "samples = {samples}")?;
    writeln!(output, "rate = {:.3} Hz", count(samples) / seconds)?;
    writeln!(output, "bytes = {}", data.len())?;
    writeln!(output, "gain = {:.2} dB", 20.0 * gain.log10())?;
    Ok(())
}

fn parse(arguments: &[OsString]) -> Option<(Options, [&Path; 2])> {
    let mut options = Options {
        format: Format::ThreeBit,
        rate: 22_050.0,
        start: 0.0,
        end: None,
        fade: 0.03,
        shaping: 0.0,
        treble: Treble::Plain,
    };
    let mut paths = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        let mut number = |low: f64, high: f64| {
            let number: f64 = arguments.next()?.to_str()?.parse().ok()?;
            (low..=high).contains(&number).then_some(number)
        };
        match argument.to_str() {
            Some("--bits") => {
                options.format = match arguments.next()?.to_str()? {
                    "3" => Format::ThreeBit,
                    "4" => Format::FourBit,
                    _ => return None,
                }
            }
            Some("--rate") => options.rate = number(8_000.0, 48_000.0)?,
            Some("--start") => options.start = number(0.0, 1e6)?,
            Some("--end") => options.end = Some(number(0.0, 1e6)?),
            Some("--fade") => options.fade = number(0.0, 0.5)?,
            Some("--shaping") => options.shaping = number(0.0, 0.9)?,
            Some("--boost") => options.treble = Treble::Boosted,
            Some(name) if name.starts_with('-') => return None,
            _ => paths.push(Path::new(argument)),
        }
    }
    Some((options, paths.try_into().ok()?))
}

fn read(path: &Path) -> Result<Recording, Error> {
    let mut file = Vec::new();
    let mut source = File::open(path)?.take(LARGEST_FILE + 1);
    source.read_to_end(&mut file)?;
    if source.limit() == 0 {
        return Err(Error::Wav("it is larger than 256 MiB"));
    }
    Recording::from_wav(&file)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "both times are between 0 and a million seconds"
)]
fn cut(recording: &Recording, options: &Options) -> Result<Vec<f64>, Error> {
    let rate = f64::from(recording.rate());
    let place = |time: f64| (time * rate).round() as usize;
    let samples = recording.samples();
    let end = options.end.map_or(samples.len(), place);
    let part = samples.get(place(options.start)..end).ok_or(Error::Part)?;
    if !(SHORTEST_PART * rate..=LONGEST_PART * rate).contains(&count(part.len())) {
        return Err(Error::Part);
    }
    Ok(part.to_vec())
}

/// Lowers the last `length` samples to 0 along a squared sine.
fn fade(samples: &mut [f64], length: f64) {
    for (place, sample) in samples.iter_mut().rev().enumerate() {
        let way = (count(place) + 0.5) / length;
        if way >= 1.0 {
            break;
        }
        *sample *= (way * FRAC_PI_2).sin().powi(2);
    }
}

/// Returns the number of blocks whose length comes closest to `samples`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a part lasts at most 60 s, so the number is below 6,000"
)]
fn blocks(samples: f64) -> usize {
    ((samples / count(BLOCK_SAMPLES)).round() as usize).max(1)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a file of 256 MiB has fewer than 2 to the power of 28 samples"
)]
const fn count(samples: usize) -> f64 {
    samples as f64
}

/// Sets the loudest sample to [`PEAK`] and returns the gain.
fn normalize(samples: &mut [f64]) -> Result<f64, Error> {
    let peak = samples
        .iter()
        .fold(0.0_f64, |peak, sample| peak.max(sample.abs()));
    if peak < SILENCE {
        return Err(Error::Silence);
    }
    let gain = PEAK / peak;
    for sample in samples {
        *sample *= gain;
    }
    Ok(gain)
}
