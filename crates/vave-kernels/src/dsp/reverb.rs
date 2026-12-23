use core::hint::black_box;

use vave_dsp::reverb::{Decay, Reverb};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks("reverb", set_up)];

fn set_up(line: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(decay) = Decay::new(black_box(2.0)) else {
        return;
    };
    let mut reverb = Reverb::new(decay);
    drive(&mut |left, right| reverb.process(left, right, line));
}
