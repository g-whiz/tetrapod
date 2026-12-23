use core::hint::black_box;

use vave_dsp::{decoder::Speed, three_bit::Decoder};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks("decoder-3-bit", set_up)];

const START: u32 = 1000;

/// The number of calls with 128 frames that play the data from the start to its
/// end.
const CALLS: u8 = 6;

/// Eight blocks of random codes, each with a step index from 0 to 63.
static DATA: [u8; 1536] = {
    let mut data = [0; 1536];
    let mut word = 0x6c07_8965_u32;
    let mut place = 0;
    while place < data.len() {
        word ^= word << 13;
        word ^= word >> 17;
        word ^= word << 5;
        let byte = word.to_le_bytes()[3];
        data[place] = if place % 192 == 2 { byte >> 2 } else { byte };
        place += 1;
    }
    data
};

/// Hands on a decoder near its highest speed, which starts again before the data
/// ends. An error gives NaN, so that it changes the results.
fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(speed) = Speed::new(black_box(3.9)) else {
        return;
    };
    let data = black_box(&DATA);
    let mut decoder = Decoder::new(speed);
    let mut calls = 0;
    drive(&mut |left, _| {
        if calls == 0 {
            decoder.start_at(black_box(START));
            calls = CALLS;
        }
        calls -= 1;
        if decoder.render(data, left).is_err() {
            left.fill(f32::NAN);
        }
    });
}
