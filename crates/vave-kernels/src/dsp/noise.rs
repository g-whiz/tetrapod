use core::hint::black_box;

use vave_dsp::noise::{Brightness, Noise};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "noise",
    set_up,
    (2560, 0x9fa3_8edc_e1a6_700e),
)];

/// Hands on a noise that is still moving to its brightness.
fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(brightness) = Brightness::new(black_box(5.0)) else {
        return;
    };
    let mut noise = Noise::new(black_box(1), black_box(Brightness::MIN));
    noise.set(brightness);
    drive(&mut |left, _| noise.render(left));
}
