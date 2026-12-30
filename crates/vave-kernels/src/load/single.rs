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
        (208, 0x89d1_de5e_6f95_7154),
    ),
    Kernel::from_load(
        "load-track-drums",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Drums(HITS), drive),
            Cores::Either,
        ),
        (208, 0x5a3f_0cbd_ce30_78fb),
    ),
    Kernel::from_load(
        "load-track-synthesizer",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Synthesizer, drive),
            Cores::Either,
        ),
        (208, 0x218a_2f79_24b5_b124),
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
