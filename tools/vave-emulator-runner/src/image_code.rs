//! Small programs for the tests of the board and of the second processor.

use crate::{
    chip_model::{ChipModel, ChipTime, InterruptModel, MissCycles},
    clock::{BUS_DIVIDERS, START_CPU1},
    cpu1::{CPU1_CONTROL, CPU1_HOLD, CPU1_RUN, ENTRY_WORD},
};

/// `1: goto 1b`
pub(crate) const ENDLESS_LOOP: [u8; 2] = [0xf7, 0x9f];
pub(crate) const DIVIDERS: u32 = 0x0001_0200;
pub(crate) const RELEASED: u32 = 1 << 24;
pub(crate) const HELD: u32 = RELEASED | CPU1_HOLD;

/// `r<register> = value`
pub(crate) fn constant(register: u8, value: u32) -> Vec<u8> {
    [&[0xc0 | register, 0xff][..], &value.to_le_bytes()].concat()
}

/// `r0 = address; r1 = value; [r0+0] = r1`
pub(crate) fn store(address: u32, value: u32) -> Vec<u8> {
    [
        &constant(0, address)[..],
        &constant(1, value),
        &[0x81, 0x60],
    ]
    .concat()
}

/// The writes with which an image starts the second processor at `entry`.
pub(crate) const fn start_writes(entry: u32) -> [(u32, u32); 5] {
    [
        (ENTRY_WORD, entry),
        (BUS_DIVIDERS, DIVIDERS | START_CPU1),
        (CPU1_CONTROL, HELD | CPU1_RUN),
        (CPU1_CONTROL, RELEASED),
        (BUS_DIVIDERS, DIVIDERS),
    ]
}

/// Returns the time of a chip with the cache `shape`, in which each missing line takes some
/// hundred cycles.
pub(crate) fn chip_time(shape: &str) -> ChipTime {
    let miss = MissCycles {
        apart: 746,
        in_order: 484,
    };
    ChipTime::new(ChipModel {
        code: shape.parse().unwrap(),
        data: None,
        code_miss: miss,
        data_miss: miss,
        interrupt: InterruptModel {
            tenths: 10,
            lines: 0,
        },
    })
}
