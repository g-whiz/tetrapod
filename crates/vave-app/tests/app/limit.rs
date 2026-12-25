use vave_app::{BLOCK_FRAMES, limit};

const FULL_SCALE: i32 = 1 << 23;

#[test]
fn every_sample_is_a_quarter_and_never_above_a_quarter_of_full_scale() {
    for (sample, limited) in [
        (0, 0),
        (4, 1),
        (-4, -1),
        (FULL_SCALE / 2, FULL_SCALE / 8),
        (FULL_SCALE, FULL_SCALE / 4),
        (-FULL_SCALE, -FULL_SCALE / 4),
        (FULL_SCALE + 4, FULL_SCALE / 4),
        (-FULL_SCALE - 4, -FULL_SCALE / 4),
        (i32::MAX, FULL_SCALE / 4),
        (i32::MIN, -FULL_SCALE / 4),
    ] {
        let mut block = [[sample, 0]; BLOCK_FRAMES];
        block[BLOCK_FRAMES - 1] = [0, sample];
        limit(&mut block);
        assert_eq!(block[0], [limited, 0], "{sample}");
        assert_eq!(block[BLOCK_FRAMES - 1], [0, limited], "{sample}");
    }
}
