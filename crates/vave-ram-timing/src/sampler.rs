use vave_ram_timing::{MOST_SAMPLES, Measurement, Spread};

use crate::{
    clock::{self, Clock},
    registers::synchronize,
};

/// Collects the times of the samples of one case.
pub(crate) struct Sampler<'a> {
    clock: &'a Clock,
    cycles: [u32; MOST_SAMPLES],
    ticks: [u32; MOST_SAMPLES],
    count: usize,
    first_tick: u32,
    first_cycle: u32,
}

impl<'a> Sampler<'a> {
    pub(crate) const fn new(clock: &'a Clock) -> Self {
        Self {
            clock,
            cycles: [0; MOST_SAMPLES],
            ticks: [0; MOST_SAMPLES],
            count: 0,
            first_tick: 0,
            first_cycle: 0,
        }
    }

    /// Starts a sample. Neither this function nor [`stop`](Self::stop) is inlined,
    /// so they cost each sample the same.
    #[inline(never)]
    pub(crate) fn start(&mut self) {
        self.first_tick = clock::ticks();
        synchronize();
        self.first_cycle = clock::cycles();
    }

    #[inline(never)]
    pub(crate) fn stop(&mut self) {
        synchronize();
        let (cycle, tick) = (clock::cycles(), clock::ticks());
        if let (Some(cycles), Some(ticks)) = (
            self.cycles.get_mut(self.count),
            self.ticks.get_mut(self.count),
        ) {
            *cycles = cycle.wrapping_sub(self.first_cycle);
            if self.clock.is_timer_free() {
                *ticks = tick.wrapping_sub(self.first_tick);
            }
            self.count += 1;
        }
    }

    pub(crate) fn time(&mut self, work: impl FnOnce()) {
        self.start();
        work();
        self.stop();
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "there are at most 32 samples"
    )]
    pub(crate) fn finish(mut self) -> Measurement {
        Measurement {
            samples: self.count as u32,
            cycles: Spread::of(&mut self.cycles[..self.count]),
            ticks: Spread::of(&mut self.ticks[..self.count]),
            digest: 0,
            is_timer_free: self.clock.is_timer_free(),
        }
    }
}
