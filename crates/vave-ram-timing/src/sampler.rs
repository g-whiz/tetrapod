use vave_ram_timing::{MOST_SAMPLES, Measurement, Spread};

use crate::{
    clock::{self, Clock},
    registers::synchronize,
};

/// Collects the times of the samples of one case.
#[derive(Clone)]
pub(crate) struct Sampler {
    is_timer_free: bool,
    cycles: [u32; MOST_SAMPLES],
    ticks: [u32; MOST_SAMPLES],
    count: usize,
    first_tick: u32,
    first_cycle: u32,
    last_tick: u32,
    last_cycle: u32,
}

impl Sampler {
    pub(crate) const fn new(is_timer_free: bool) -> Self {
        Self {
            is_timer_free,
            cycles: [0; MOST_SAMPLES],
            ticks: [0; MOST_SAMPLES],
            count: 0,
            first_tick: 0,
            first_cycle: 0,
            last_tick: 0,
            last_cycle: 0,
        }
    }

    /// Goes on with the clocks of another command. The ticks count only if the timer
    /// was free in each command.
    pub(crate) const fn use_clock(&mut self, clock: &Clock) {
        self.is_timer_free = self.is_timer_free && clock.is_timer_free();
    }

    /// Starts a sample. Neither this function nor [`stop`](Self::stop) is inlined,
    /// so they cost each sample the same.
    #[inline(never)]
    pub(crate) fn start(&mut self) {
        self.first_tick = clock::ticks();
        synchronize();
        self.first_cycle = clock::cycles();
        self.last_cycle = self.first_cycle;
    }

    /// Ends a part of the sample, and returns the cycles since the part before it or
    /// since the start.
    #[inline(never)]
    pub(crate) fn mark(&mut self) -> u32 {
        synchronize();
        let cycle = clock::cycles();
        self.last_tick = clock::ticks();
        cycle.wrapping_sub(core::mem::replace(&mut self.last_cycle, cycle))
    }

    /// Ends the sample where its last part ended.
    pub(crate) fn stop_at_mark(&mut self) {
        self.keep(self.last_cycle, self.last_tick);
    }

    #[inline(never)]
    pub(crate) fn stop(&mut self) {
        synchronize();
        let (cycle, tick) = (clock::cycles(), clock::ticks());
        self.keep(cycle, tick);
    }

    fn keep(&mut self, cycle: u32, tick: u32) {
        if let (Some(cycles), Some(ticks)) = (
            self.cycles.get_mut(self.count),
            self.ticks.get_mut(self.count),
        ) {
            *cycles = cycle.wrapping_sub(self.first_cycle);
            if self.is_timer_free {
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
            is_timer_free: self.is_timer_free,
        }
    }
}
