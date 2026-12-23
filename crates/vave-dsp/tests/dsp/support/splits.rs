use super::random::Random;

const BLOCK: usize = 128;
const BLOCKS: usize = 64;

/// Checks that a kernel gives the same bits however its caller splits a block.
///
/// `new` returns a kernel in its first state each time, as a closure that
/// processes one slice. The first block arrives frame by frame, and all others in
/// random pieces.
pub(crate) fn assert_splits_change_nothing<K>(new: impl Fn() -> K)
where
    K: FnMut(&mut [f32], &mut [f32]),
{
    assert_splits_change_nothing_for(BLOCKS, new);
}

/// Checks the same as [`assert_splits_change_nothing`] for a number of blocks of 128
/// frames, for a kernel whose state takes longer to reach the output.
pub(crate) fn assert_splits_change_nothing_for<K>(blocks: usize, new: impl Fn() -> K)
where
    K: FnMut(&mut [f32], &mut [f32]),
{
    let mut random = Random::new(0x5eed);
    let (mut whole, mut split) = (new(), new());
    for block in 0..blocks {
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        random.fill(&mut left);
        random.fill(&mut right);
        let (mut left_rest, mut right_rest) = (left, right);
        let (mut left_rest, mut right_rest) = (&mut left_rest[..], &mut right_rest[..]);
        let (mut left_pieces, mut right_pieces) = (Vec::new(), Vec::new());
        while !left_rest.is_empty() {
            let wanted = if block == 0 {
                1
            } else {
                1 + usize::try_from(random.word() >> 26).unwrap()
            };
            let length = wanted.min(left_rest.len());
            let (left_piece, left_after) = left_rest.split_at_mut(length);
            let (right_piece, right_after) = right_rest.split_at_mut(length);
            split(left_piece, right_piece);
            left_pieces.extend(left_piece.iter().map(|sample| sample.to_bits()));
            right_pieces.extend(right_piece.iter().map(|sample| sample.to_bits()));
            (left_rest, right_rest) = (left_after, right_after);
        }
        whole(&mut left, &mut right);
        assert_eq!(
            left.map(f32::to_bits)[..],
            left_pieces,
            "left, block {block}"
        );
        assert_eq!(
            right.map(f32::to_bits)[..],
            right_pieces,
            "right, block {block}"
        );
    }
}

#[test]
fn a_kernel_that_counts_frames_passes() {
    assert_splits_change_nothing(|| {
        let mut state = 0.0;
        move |left: &mut [f32], right: &mut [f32]| {
            for sample in left.iter_mut().chain(right) {
                *sample *= 0.5;
            }
            for sample in left {
                state += 0.1 * (*sample - state);
                *sample = state;
            }
        }
    });
}

#[test]
#[should_panic(expected = "right, block 0")]
fn a_kernel_that_works_once_for_each_slice_is_detected() {
    assert_splits_change_nothing(|| {
        let mut gain = 1.0;
        move |_: &mut [f32], right: &mut [f32]| {
            gain *= 0.99;
            for sample in right {
                *sample *= gain;
            }
        }
    });
}

#[test]
#[should_panic(expected = "left, block 1")]
fn a_kernel_that_treats_the_first_frame_of_a_longer_slice_differently_is_detected() {
    assert_splits_change_nothing(|| {
        |left: &mut [f32], _: &mut [f32]| {
            if left.len() > 1 && left.len() < BLOCK {
                left[0] = 0.0;
            }
        }
    });
}
