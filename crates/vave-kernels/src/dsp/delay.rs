use core::hint::black_box;

use vave_dsp::delay::{Delay, Feedback, Time};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks("delay", set_up)];

fn set_up(line: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(time), Ok(feedback)) = (Time::new(black_box(300.5)), Feedback::new(black_box(0.6)))
    else {
        return;
    };
    let mut delay = Delay::new(time, feedback);
    drive(&mut |left, right| delay.process(left, right, line));
}
