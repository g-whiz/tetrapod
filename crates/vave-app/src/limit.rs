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
    for sample in block.iter_mut().flatten() {
        *sample = (*sample).clamp(-FULL_SCALE, FULL_SCALE) / 4;
    }
}
