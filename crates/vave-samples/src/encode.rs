use vave_dsp::decoder::STEP_SIZES;

/// The samples of each block, in both formats.
pub const BLOCK_SAMPLES: usize = 505;

/// A format of compressed samples.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 3 bits for each sample, in blocks of 192 bytes, for
    /// [`three_bit::Decoder`](vave_dsp::three_bit::Decoder).
    ThreeBit,
    /// 4 bits for each sample, in blocks of 256 bytes, for
    /// [`decoder::Decoder`](vave_dsp::decoder::Decoder).
    FourBit,
}

/// The number of ways to encode a block that the search follows at the same time.
const PATHS: usize = 32;
const LAST_STEP: usize = STEP_SIZES.len() - 1;

/// One way to encode a block up to a sample.
#[derive(Clone, Copy)]
struct Path {
    sample: i32,
    /// The index of the step size.
    step: usize,
    /// The difference between the decoded sample and the wanted one.
    error: f64,
    /// The sum of all squared errors.
    cost: f64,
}

/// The way from the path at `from` in the list before, by one more code.
#[derive(Clone, Copy)]
struct Move {
    from: usize,
    code: u8,
}

/// Encodes `samples`, from -1 to 1, into whole blocks.
///
/// The encoder follows 32 ways through each block and keeps the one with the smallest
/// error. `shaping`, from 0 to below 1, moves the error from the high to the low
/// frequencies, and 0 keeps it even. Values above full scale are clipped. Silence fills
/// the last block.
#[must_use]
pub fn encode(samples: &[f64], format: Format, shaping: f64) -> Vec<u8> {
    let mut data = Vec::new();
    for block in samples.chunks(BLOCK_SAMPLES) {
        let mut wanted = [0; BLOCK_SAMPLES];
        for (wanted, sample) in wanted.iter_mut().zip(block) {
            *wanted = to_16_bits(*sample);
        }
        let [first, others @ ..] = wanted;
        let (step, codes) = search(first, &others, format, shaping);
        pack(first, step, &codes, format, &mut data);
    }
    data
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the value is limited to 16 bits"
)]
fn to_16_bits(sample: f64) -> i32 {
    (sample * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i32
}

/// Returns the first step index and the codes of a block that starts with `first`.
fn search(first: i32, wanted: &[i32], format: Format, shaping: f64) -> (usize, Vec<u8>) {
    let mut paths: Vec<Path> = (0..=LAST_STEP)
        .map(|step| Path {
            sample: first,
            step,
            error: 0.0,
            cost: 0.0,
        })
        .collect();
    let mut trail: Vec<Vec<Move>> = Vec::with_capacity(wanted.len());
    for wanted in wanted {
        let mut nexts: Vec<(Path, Move)> = paths
            .iter()
            .enumerate()
            .flat_map(|(from, path)| {
                codes(path, *wanted, format).map(move |code| {
                    let next = path.follow(code, *wanted, shaping);
                    (next, Move { from, code })
                })
            })
            .collect();
        nexts.sort_by(|(a, _), (b, _)| a.cost.total_cmp(&b.cost));
        let mut moves = Vec::with_capacity(PATHS);
        paths.clear();
        for (next, taken) in nexts {
            let place = (next.sample, next.step);
            if paths.iter().any(|path| (path.sample, path.step) == place) {
                continue;
            }
            paths.push(next);
            moves.push(taken);
            if paths.len() == PATHS {
                break;
            }
        }
        trail.push(moves);
    }
    let mut place = 0;
    let mut codes: Vec<u8> = Vec::with_capacity(trail.len());
    for moves in trail.iter().rev() {
        let taken = moves[place];
        place = taken.from;
        codes.push(taken.code);
    }
    codes.reverse();
    (place, codes)
}

/// Returns the codes of 4 bits that are worth a try: the one that leads close to
/// `wanted`, those beside it, and the smallest step to the other side.
fn codes(path: &Path, wanted: i32, format: Format) -> impl Iterator<Item = u8> + use<> {
    let spacing = match format {
        Format::ThreeBit => 2,
        Format::FourBit => 1,
    };
    let distance = (wanted - path.sample).abs();
    let quarters = distance * 4 / i32::from(STEP_SIZES[path.step]);
    let size = u8::try_from(quarters).map_or(7, |size| size.min(7)) / spacing * spacing;
    let sign = if wanted < path.sample { 8 } else { 0 };
    let below = size.checked_sub(spacing);
    let above = Some(size + spacing).filter(|size| *size < 8);
    [Some(size), below, above]
        .into_iter()
        .flatten()
        .map(move |size| size | sign)
        .chain([sign ^ 8])
}

impl Path {
    /// Returns the path after a code of 4 bits, as the decoders compute it.
    fn follow(&self, code: u8, wanted: i32, shaping: f64) -> Self {
        let step = i32::from(STEP_SIZES[self.step]);
        let distance = [(4, step), (2, step >> 1), (1, step >> 2)]
            .into_iter()
            .filter(|(bit, _)| code & bit != 0)
            .fold(step >> 3, |sum, (_, part)| sum + part);
        let signed = if code & 8 == 0 { distance } else { -distance };
        let sample = (self.sample + signed).clamp(i16::MIN.into(), i16::MAX.into());
        let step = match usize::from(code & 7) {
            0..=3 => self.step.saturating_sub(1),
            size => (self.step + 2 * (size - 3)).min(LAST_STEP),
        };
        let error = f64::from(sample - wanted);
        Self {
            sample,
            step,
            error,
            cost: self.cost + (error - shaping * self.error).powi(2),
        }
    }
}

fn pack(first: i32, step: usize, codes: &[u8], format: Format, data: &mut Vec<u8>) {
    let [low, high, ..] = first.to_le_bytes();
    let [step, ..] = step.to_le_bytes();
    data.extend([low, high, step]);
    match format {
        Format::ThreeBit => {
            for codes in codes.chunks(8) {
                let codes = codes.iter().rev();
                let group = codes.fold(0, |group, code| (group << 3) | u32::from(code >> 1));
                let [low, middle, high, _] = group.to_le_bytes();
                data.extend([low, middle, high]);
            }
        }
        Format::FourBit => {
            data.push(0);
            let (pairs, _) = codes.as_chunks();
            data.extend(pairs.iter().map(|[first, second]| first | (second << 4)));
        }
    }
}
