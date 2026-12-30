use crate::Block;

/// Limits every sample to full scale and divides it by 4, so whatever the instrument
/// renders, no sample is louder than -12 dB relative to full scale.
///
/// It is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_app::{BLOCK_FRAMES, limit};
///
/// let mut block = [[1 << 23, i32::MIN]; BLOCK_FRAMES];
/// limit(&mut block);
/// assert_eq!(block, [[1 << 21, -(1 << 21)]; BLOCK_FRAMES]);
/// ```
pub fn limit(block: &mut Block) {
    const FULL_SCALE: i32 = 1 << 23;
    for [left, right] in block {
        *left = quarter((*left).clamp(-FULL_SCALE, FULL_SCALE));
        *right = quarter((*right).clamp(-FULL_SCALE, FULL_SCALE));
    }
}

/// Divides `sample` by 4 and rounds toward 0. The compiler would choose the instruction for a
/// division, which takes as long as many shifts.
#[inline]
const fn quarter(sample: i32) -> i32 {
    (sample + (sample >> 31 & 3)) >> 2
}

#[cfg(test)]
mod tests {
    use super::quarter;

    #[test]
    fn a_quarter_is_the_result_of_the_division() {
        for sample in (-20..=20).chain([-(1 << 23), 1 - (1 << 23), (1 << 23) - 1, 1 << 23]) {
            assert_eq!(quarter(sample), sample / 4, "{sample}");
        }
    }
}
