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
    ),
    Kernel::from_load(
        "load-track-drums",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Drums(HITS), drive),
            Cores::Either,
        ),
    ),
    Kernel::from_load(
        "load-track-synthesizer",
        LoadKernel::new(
            |load, _, drive| render(load, Instrument::Synthesizer, drive),
            Cores::Either,
        ),
    ),
];

fn render(
    load: &mut FullLoad,
    instrument: Instrument,
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
) {
    load.start_with([instrument; TRACKS]);
    render_first(1, load, drive);
}
