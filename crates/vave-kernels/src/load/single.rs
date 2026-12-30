use super::{
    Cores, FullLoad, LoadKernel, StagedProcess, TRACKS, busy::FASTEST, kit::HITS, render_first,
    track::Instrument,
};
use crate::Kernel;

/// The kernels that render one track of each kind in its slowest form.
pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_load(
        "load-track-breaks",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Breaks(FASTEST), drive),
            Cores::Either,
        ),
        (208, 0x436d_b11c_41c2_d0a8),
    ),
    Kernel::from_load(
        "load-track-drums",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Drums(HITS), drive),
            Cores::Either,
        ),
        (208, 0x02e9_49f1_e2b2_40ef),
    ),
    Kernel::from_load(
        "load-track-synthesizer",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Synthesizer, drive),
            Cores::Either,
        ),
        (208, 0x4f9f_84c1_ca61_d565),
    ),
];

fn render(
    load: &mut FullLoad,
    instrument: Instrument,
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
) {
    load.set_up([instrument; TRACKS]);
    render_first(1, load, drive);
}
