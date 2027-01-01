use core::fmt;

use static_cell::ConstStaticCell;
use vave_dsp::spectrum::{Ring, Spectrum};
use vave_mod::InsertIndex;
use vave_seq::TrackIndex;
use vave_ui::Session;

/// The memory of the spectrum on the page of an equalizer.
///
/// A program that shows it holds the memory in a static beside [`Memory`](crate::Memory) and lends
/// it with [`Sound::show_spectrum`](crate::Sound::show_spectrum). All of its bytes are zero at
/// first.
pub struct SpectrumMemory(ConstStaticCell<(Ring, Spectrum)>);

impl fmt::Debug for SpectrumMemory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SpectrumMemory")
            .finish_non_exhaustive()
    }
}

impl Default for SpectrumMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl SpectrumMemory {
    /// Creates the memory, which a static holds without a temporary copy on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self(ConstStaticCell::new((Ring::new(), Spectrum::new())))
    }
}

/// The spectrum of the sound behind the insert slot that the screen asks for.
#[derive(Debug)]
pub(crate) struct Analysis {
    ring: &'static Ring,
    spectrum: &'static mut Spectrum,
    tapped: Option<(TrackIndex, InsertIndex)>,
    is_copying: bool,
}

impl Analysis {
    /// Returns nothing if another value has already used `memory`.
    pub(crate) fn new(memory: &'static SpectrumMemory) -> Option<Self> {
        let (ring, spectrum) = memory.0.try_take()?;
        Some(Self {
            ring,
            spectrum,
            tapped: None,
            is_copying: false,
        })
    }

    /// Follows the sound that the screen of `session` asks for from now on. Nothing stays of the
    /// one before.
    pub(crate) fn follow(&mut self, session: &Session) {
        let tapped = session.tapped_slot();
        self.is_copying = session.needs_sound();
        if self.tapped != tapped {
            self.tapped = tapped;
            self.ring.clear();
            self.spectrum.restart();
        }
    }

    /// Makes the sound silent, as it is once the track has been lost.
    pub(crate) fn silence(&self) {
        self.ring.clear();
    }

    /// Returns the slot whose sound a track copies, with the place for the copy, if it does.
    pub(crate) fn tap(&self) -> Option<(TrackIndex, InsertIndex, &'static Ring)> {
        let tapped = self.tapped.filter(|_| self.is_copying);
        tapped.map(|(track, slot)| (track, slot, self.ring))
    }

    pub(crate) fn step(&mut self, session: &mut Session) -> bool {
        if self.tapped.is_none() || session.tapped_slot() != self.tapped {
            return false;
        }
        if !session.needs_spectrum() {
            self.spectrum.restart();
            return false;
        }
        if let Some(levels) = self.spectrum.step(self.ring) {
            session.set_spectrum(levels);
        }
        true
    }
}
