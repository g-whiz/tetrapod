//! What the decoders of both formats share. They decode the samples for some frames into a
//! straight buffer, and a filter interpolates the frames from there.

use core::hint::black_box;

use crate::{
    TICK_FRAMES,
    decoder::{BLOCK_SAMPLES, CODE_SIZES, DecodeError, LAST_STEP_INDEX, block_of, follow},
};

/// The samples that the filter reads for each frame. Half of them lie before the frame.
const TAPS: usize = 8;
/// The samples that the filter reads before the last one ahead of a frame.
const BEFORE: u8 = 3;

/// The number of bits after the binary point of a position between two samples.
const FRACTION_BITS: u32 = 24;
/// The distance between two samples as a position.
const ONE: u32 = 1 << FRACTION_BITS;
pub(crate) const ONE_AS_F32: f32 = 16_777_216.0;

const PHASE_BITS: u32 = 6;
const PHASES: usize = 1 << PHASE_BITS;
/// What rounds a position to the closest phase before the rest of its bits is cut off.
const HALF_PHASE: u32 = ONE >> (PHASE_BITS + 1);
/// The sum of a filter for a sample of full scale.
const FULL_SCALE: f32 = 536_870_912.0;

/// The filters for the first half of the phases. Each of them has the sum 16,384.
///
/// Each one has the smallest squared error for sounds with the mean spectrum of the breaks,
/// and the first one passes a sample on as it is.
#[rustfmt::skip]
const HALF: [[i16; TAPS]; PHASES / 2 + 1] = [
    [0, 0, 0, 16384, 0, 0, 0, 0],
    [-42, 110, -238, 16370, 265, -127, 79, -33],
    [-83, 217, -469, 16344, 538, -256, 159, -66],
    [-124, 323, -692, 16307, 817, -386, 238, -99],
    [-164, 426, -906, 16256, 1104, -517, 318, -133],
    [-203, 527, -1113, 16193, 1396, -648, 398, -166],
    [-242, 625, -1310, 16117, 1695, -780, 477, -198],
    [-279, 721, -1499, 16027, 2000, -911, 556, -231],
    [-316, 813, -1680, 15928, 2311, -1042, 633, -263],
    [-351, 903, -1851, 15814, 2626, -1173, 710, -294],
    [-385, 988, -2014, 15690, 2947, -1302, 786, -326],
    [-418, 1071, -2167, 15552, 3272, -1431, 861, -356],
    [-449, 1150, -2312, 15403, 3601, -1557, 934, -386],
    [-480, 1225, -2447, 15244, 3934, -1682, 1005, -415],
    [-508, 1296, -2573, 15072, 4270, -1805, 1075, -443],
    [-536, 1363, -2690, 14892, 4609, -1926, 1143, -471],
    [-562, 1427, -2798, 14699, 4951, -2044, 1208, -497],
    [-586, 1486, -2897, 14496, 5294, -2158, 1272, -523],
    [-608, 1540, -2986, 14283, 5640, -2270, 1332, -547],
    [-629, 1591, -3067, 14059, 5987, -2378, 1391, -570],
    [-649, 1637, -3138, 13828, 6334, -2482, 1446, -592],
    [-666, 1679, -3201, 13587, 6682, -2582, 1498, -613],
    [-682, 1716, -3254, 13336, 7030, -2677, 1547, -632],
    [-696, 1749, -3299, 13077, 7378, -2768, 1593, -650],
    [-709, 1777, -3335, 12810, 7725, -2853, 1636, -667],
    [-719, 1801, -3362, 12533, 8071, -2933, 1675, -682],
    [-728, 1820, -3381, 12252, 8414, -3008, 1711, -696],
    [-735, 1835, -3391, 11961, 8756, -3077, 1743, -708],
    [-740, 1845, -3393, 11663, 9095, -3139, 1771, -718],
    [-744, 1851, -3388, 11362, 9431, -3196, 1795, -727],
    [-745, 1852, -3374, 11052, 9764, -3246, 1815, -734],
    [-745, 1849, -3353, 10737, 10093, -3288, 1830, -739],
    [-743, 1842, -3324, 10417, 10417, -3324, 1842, -743],
];

/// The filter of each phase. The second half mirrors the first one. Factors and samples have
/// words of their own, because the core loads a word while it multiplies or adds, and no
/// shorter value.
static FILTERS: [[i32; TAPS]; PHASES] = {
    let mut filters = [[0; TAPS]; PHASES];
    let mut phase = 0;
    while phase < PHASES {
        let mut tap = 0;
        while tap < TAPS {
            let factor = if phase <= PHASES / 2 {
                HALF[phase][tap]
            } else {
                HALF[PHASES - phase][TAPS - 1 - tap]
            };
            filters[phase][tap] = factor as i32;
            tap += 1;
        }
        phase += 1;
    }
    filters
};

const _: () = {
    let mut phase = 0;
    while phase < HALF.len() {
        let (mut sum, mut tap) = (0, 0);
        while tap < TAPS {
            sum += HALF[phase][tap] as i32;
            tap += 1;
        }
        assert!(sum == 16_384, "each filter keeps a constant level");
        phase += 1;
    }
};

/// A block holds one sample in its header, and then 63 groups of 8 samples.
const GROUP: usize = 8;
const GROUPS: u8 = 63;
const _: () = assert!(1 + GROUP * GROUPS as usize == BLOCK_SAMPLES as usize);

/// The length of a buffer that serves a whole tick up to a speed of 2. A shorter one is filled
/// more often at high speeds, and a filling costs more than the longer buffer.
const LENGTH: usize = 88;
type Buffer = [i32; LENGTH];
/// The most frames that are calculated from one filling of the buffer.
const FRAMES: usize = TICK_FRAMES as usize;
/// How far these frames together may move ahead. The first one lies less than 9 samples after
/// the start of the buffer, a filter reads 8 samples, and the last group can bring 7 more.
#[expect(clippy::cast_possible_truncation, reason = "the length is 88")]
const REACH: u32 = (LENGTH as u32 - 24) << FRACTION_BITS;
/// The samples that are kept for the next frames are fewer than these.
const KEPT: usize = 16;

/// The place of a voice in blocks of `BYTES` bytes, whose codes have `BITS` bits.
#[derive(Clone, Debug)]
pub(crate) struct Playback<const BYTES: usize, const BITS: usize> {
    step: u32,
    /// How far the next frame lies after a sample.
    fraction: u32,
    next_block: u32,
    /// How many samples to skip before the first one that the next frame needs. No sample is
    /// kept then.
    skipped: u16,
    last: i16,
    /// The place in the table of moves of the first entry for the code after the last sample.
    moves: u16,
    /// The decoded groups of the block before `next_block`.
    groups: u8,
    kept: u8,
    /// Decoded samples from the first one that the next frame needs. Those from `kept` on
    /// have no meaning. They are in pairs, whose first one is in the lower half, because the
    /// compiler would call `memcpy` for an array of samples.
    samples: [u32; KEPT / 2],
}

impl<const BYTES: usize, const BITS: usize> Playback<BYTES, BITS> {
    pub(crate) const fn new(step: u32) -> Self {
        Self {
            step,
            fraction: 0,
            next_block: 0,
            skipped: 0,
            last: 0,
            moves: 0,
            groups: GROUPS,
            kept: BEFORE,
            samples: [0; KEPT / 2],
        }
    }

    pub(crate) const fn set_step(&mut self, step: u32) {
        self.step = step;
    }

    /// Moves to `sample`. The filter also reads the samples before it, so one of the first
    /// samples of a block leads to the block before. If that one has a wrong header, silence
    /// takes the place of its samples.
    #[expect(clippy::cast_possible_truncation, reason = "a block has 505 samples")]
    pub(crate) fn start_at(&mut self, sample: u32) {
        self.fraction = 0;
        self.groups = GROUPS;
        self.samples = [0; KEPT / 2];
        if let Some(first) = sample.checked_sub(BEFORE.into()) {
            let (block, place) = block_of(first);
            (self.next_block, self.skipped, self.kept) = (block, place as u16, 0);
        } else {
            (self.next_block, self.skipped) = (0, 0);
            self.kept = BEFORE - sample as u8;
        }
    }

    /// Replaces `output` with the next frames of `data`.
    pub(crate) fn render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError> {
        let mut buffer = cleared();
        let mut result = Ok(());
        let mut rest = output;
        while !rest.is_empty() {
            let count = if self.step <= ONE {
                FRAMES
            } else {
                (REACH / self.step) as usize
            };
            let (frames, others) = rest.split_at_mut(rest.len().min(count));
            result = result.and(self.render_part(data, &mut buffer, frames));
            rest = others;
        }
        result
    }

    /// Replaces `frames`, which one filling of the buffer serves.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "all numbers of samples are at most the length of the buffer, and each half of a pair is a sample"
    )]
    fn render_part(
        &mut self,
        data: &[u8],
        buffer: &mut Buffer,
        frames: &mut [f32],
    ) -> Result<(), DecodeError> {
        for ([first, second], pair) in buffer.as_chunks_mut().0.iter_mut().zip(self.samples) {
            (*first, *second) = ((pair as i16).into(), pair.cast_signed() >> 16);
        }
        let mut result = Ok(());
        if self.skipped > 0 {
            result = self.skip(data);
        }
        let skipped = self.skipped.min(GROUP as u16);
        let first = (u32::from(skipped) << FRACTION_BITS) | self.fraction;
        let next = first + self.step * frames.len() as u32;
        let mut filled = usize::from(self.kept);
        if result.is_ok() {
            let last = next.wrapping_sub(self.step).wrapping_add(HALF_PHASE);
            let needed = (last >> FRACTION_BITS) as usize + TAPS;
            result = self.fill(data, buffer, &mut filled, needed);
        }
        if result.is_err() {
            buffer.get_mut(filled..).unwrap_or_default().fill(0);
        }
        interpolate(buffer, first + HALF_PHASE, self.step, frames);
        if result.is_err() {
            let place = i64::from(next) + (i64::from(BEFORE + 1) << FRACTION_BITS);
            let good = i64::from(filled as u32) << FRACTION_BITS;
            silence_surplus(place - good, self.step, frames);
        }
        let place = (next >> FRACTION_BITS) as usize;
        self.fraction = next & (ONE - 1);
        self.kept = filled.saturating_sub(place) as u8;
        self.skipped = place.saturating_sub(filled) as u16;
        if let Some(rest) = buffer.get(place..).and_then(<[i32]>::first_chunk::<KEPT>) {
            for (pair, [first, second]) in self.samples.iter_mut().zip(rest.as_chunks().0) {
                *pair = u32::from((*first as i16).cast_unsigned()) | (second.cast_unsigned() << 16);
            }
        }
        result
    }

    /// Decodes the skipped samples up to the group with the last one. A block with a wrong
    /// header is passed over if only samples before the start are needed from it.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a block has 505 samples, and a group 8"
    )]
    #[inline(never)]
    fn skip(&mut self, data: &[u8]) -> Result<(), DecodeError> {
        while self.skipped > 0 {
            if self.groups == GROUPS {
                if let Err(error) = self.open(data) {
                    let left = BLOCK_SAMPLES as u16 - self.skipped;
                    if left > BEFORE.into() {
                        return Err(error);
                    }
                    self.next_block += 1;
                    (self.skipped, self.kept) = (0, left as u8);
                    break;
                }
                self.skipped -= 1;
                continue;
            }
            let groups = usize::from(self.skipped) / GROUP;
            if groups == 0 {
                break;
            }
            let mut unused = [0; GROUP];
            let (mut sample, mut moves) = (self.last.into(), self.moves.into());
            let mut count = 0;
            for codes in self.groups_of(data).iter().take(groups) {
                decode(*codes, &mut sample, &mut moves, &mut unused);
                count += 1;
            }
            self.close(sample, moves, count);
            self.skipped -= u16::from(count) * GROUP as u16;
        }
        Ok(())
    }

    /// Decodes samples into `buffer` from `filled` on, up to at least `needed`.
    #[inline]
    fn fill(
        &mut self,
        data: &[u8],
        buffer: &mut Buffer,
        filled: &mut usize,
        needed: usize,
    ) -> Result<(), DecodeError> {
        while *filled < needed {
            if self.groups == GROUPS {
                self.open(data)?;
                if let Some(sample) = buffer.get_mut(*filled) {
                    *sample = self.last.into();
                }
                *filled += 1;
                continue;
            }
            let wanted = (needed - *filled).div_ceil(GROUP);
            let groups = self.groups_of(data);
            let free = buffer.get_mut(*filled..).unwrap_or_default();
            let (free, _) = free.as_chunks_mut::<GROUP>();
            let (mut sample, mut moves) = (self.last.into(), self.moves.into());
            let mut count = 0;
            for (codes, samples) in groups.iter().zip(free).take(wanted) {
                decode(*codes, &mut sample, &mut moves, samples);
                count += 1;
            }
            self.close(sample, moves, count);
            *filled += GROUP * usize::from(count);
        }
        Ok(())
    }

    /// Notes where the decoder stands after `count` more groups.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "samples are limited to 16 bits, and places are below 1024"
    )]
    const fn close(&mut self, sample: i32, moves: u32, count: u8) {
        self.last = sample as i16;
        self.moves = moves as u16;
        self.groups += count;
    }

    /// Returns the groups of the present block that are not decoded yet. They are counted from
    /// the end, because the header of a block can be as long as a group.
    fn groups_of<'a>(&self, data: &'a [u8]) -> &'a [[u8; BITS]] {
        let block = block_at::<BYTES>(data, self.next_block.wrapping_sub(1));
        let (_, groups) = block.as_rchunks();
        let present = groups.len().saturating_sub((GROUPS - self.groups).into());
        groups.get(present..).unwrap_or_default()
    }

    /// Reads the header of the next block, whose sample is the last one then.
    #[expect(clippy::cast_possible_truncation, reason = "the place is below 1024")]
    fn open(&mut self, data: &[u8]) -> Result<(), DecodeError> {
        let block = block_at::<BYTES>(data, self.next_block);
        let [low, high, step_index] = block.first_chunk().copied().unwrap_or_default();
        if u32::from(step_index) > LAST_STEP_INDEX {
            return Err(DecodeError::StepIndex);
        }
        self.last = i16::from_le_bytes([low, high]);
        self.moves = u16::from(step_index) * CODE_SIZES as u16;
        self.groups = 0;
        self.next_block = self.next_block.saturating_add(1);
        Ok(())
    }

    /// Decodes a whole block. Returns `None` if its header is wrong.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a sample is limited to 16 bits"
    )]
    pub(crate) fn decode_block(
        data: &[u8],
        block: u32,
        output: &mut [i16; BLOCK_SAMPLES as usize],
    ) -> Option<()> {
        let mut playback = Self::new(0);
        playback.next_block = block;
        playback.open(data).ok()?;
        let [first, others @ ..] = output;
        *first = playback.last;
        let (mut sample, mut moves) = (playback.last.into(), playback.moves.into());
        let (groups, _) = others.as_chunks_mut::<GROUP>();
        for (codes, samples) in playback.groups_of(data).iter().zip(groups) {
            let mut decoded = [0; GROUP];
            decode(*codes, &mut sample, &mut moves, &mut decoded);
            *samples = decoded.map(|sample| sample as i16);
        }
        Some(())
    }

    /// Returns how many whole samples the next frame lies behind the last one of a recording
    /// with `blocks` blocks, which is the sample `last` of the last block. The number is
    /// negative before it, and not exact at a distance of more than 4,000,000 blocks.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "a recording has fewer blocks than an i32 counts"
    )]
    pub(crate) fn whole_samples_behind(&self, blocks: usize, last: u16) -> i32 {
        const FAR: i32 = 4_000_000;
        let blocks = self.next_block.wrapping_sub(blocks as u32) as i32;
        let blocks = blocks.clamp(-FAR, FAR) * BLOCK_SAMPLES.cast_signed();
        let decoded = 1 + GROUP as i32 * i32::from(self.groups);
        let ahead = i32::from(BEFORE) + i32::from(self.skipped) - i32::from(self.kept);
        blocks + decoded + ahead - i32::from(last)
    }

    /// Returns whether the next frame lies behind the last sample. The arguments are those of
    /// [`whole_samples_behind`](Self::whole_samples_behind).
    pub(crate) fn is_behind(&self, blocks: usize, last: u16) -> bool {
        let whole = self.whole_samples_behind(blocks, last);
        whole > 0 || whole == 0 && self.fraction > 0
    }

    /// Returns how far the next frame lies after a sample, as a position.
    pub(crate) const fn fraction(&self) -> u32 {
        self.fraction
    }

    /// Silences the frames of `output` after the last sample, which are the last ones that
    /// [`render`](Self::render) has written. The other arguments are those of
    /// [`whole_samples_behind`](Self::whole_samples_behind).
    pub(crate) fn silence_after_last(&self, blocks: usize, last: u16, output: &mut [f32]) {
        let whole = self.whole_samples_behind(blocks, last);
        if whole >= 0 {
            let distance = (i64::from(whole) << FRACTION_BITS) + i64::from(self.fraction);
            silence_surplus(distance, self.step, output);
        }
    }
}

/// Returns a buffer of silence. The compiler would write a constant with a call of `memset`,
/// which takes longer.
#[inline]
fn cleared() -> Buffer {
    [black_box(0); LENGTH]
}

/// Returns a block, or one of silence after the last one. It decodes to 0 at the same cost.
/// The number is limited first, because a checked multiplication would take a product of
/// 64 bits, which can fail on the chip.
fn block_at<const BYTES: usize>(data: &[u8], block: u32) -> &[u8; BYTES] {
    usize::try_from(block)
        .ok()
        .filter(|block| *block <= const { usize::MAX / BYTES })
        .and_then(|block| data.get(block * BYTES..)?.first_chunk())
        .unwrap_or(const { &[0; BYTES] })
}

/// Decodes a group into `samples`. A code of 3 bits is one of 4 bits without the lowest one.
#[inline]
fn decode<const BITS: usize>(
    group: [u8; BITS],
    sample: &mut i32,
    moves: &mut u32,
    samples: &mut [i32; GROUP],
) {
    let mut bytes = [0; 4];
    for (byte, code) in bytes.iter_mut().zip(group) {
        *byte = code;
    }
    let mut codes = u32::from_le_bytes(bytes);
    for decoded in samples {
        let code = if BITS == 3 {
            codes << 1 & 0xe
        } else {
            codes & 0xf
        };
        (*sample, *moves) = follow(*sample, *moves, code);
        *decoded = *sample;
        codes >>= BITS;
    }
}

/// Replaces `frames`, of which the first one lies at `position` in `buffer` and each other one
/// `step` further.
#[inline(never)]
#[expect(
    clippy::cast_precision_loss,
    reason = "the lost bits are far below the lowest bit of a sample"
)]
fn interpolate(buffer: &Buffer, mut position: u32, step: u32, frames: &mut [f32]) {
    for frame in frames {
        let place = (position >> FRACTION_BITS) as usize;
        let phase = (position >> (FRACTION_BITS - PHASE_BITS)) as usize % PHASES;
        if let Some(samples) = buffer.get(place..).and_then(<[i32]>::first_chunk::<TAPS>) {
            let mut sum = 0;
            for (sample, factor) in samples.iter().zip(&FILTERS[phase]) {
                sum += sample * factor;
            }
            *frame = sum as f32 * (1.0 / FULL_SCALE);
        }
        position = position.wrapping_add(step);
    }
}

/// Silences the last frames of `output`. The frame after them lies `distance` behind the last
/// one that is not silent.
#[inline(never)]
fn silence_surplus(distance: i64, step: u32, output: &mut [f32]) {
    let mut distance = distance;
    for frame in output.iter_mut().rev() {
        distance -= i64::from(step);
        if distance <= 0 {
            return;
        }
        *frame = 0.0;
    }
}
