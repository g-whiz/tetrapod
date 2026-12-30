//! The insert effects of a track.
//!
//! Each effect is a type with the functions `new`, which starts it at rest with the
//! parameters of a tick, `set`, which moves to those of the next one, and `process`, which
//! changes both channels in place. An effect whose gain follows the signal also has
//! `start_from`, which starts it from the level of a tick. [`InsertValues`] give an effect
//! all that it reads besides the signal, so it can run after the modulation of later ticks.

mod compressor;
mod distortion;
mod eq;
mod filter;
mod gate;
mod ring_modulator;

use vave_dsp::Crossfade;
use vave_mod::{INSERT_PARAMETERS, ModuleDescriptor, ModuleKind, TICK_FRAMES};

use crate::{COMPRESSOR, DISTORTION, EQ, FILTER, GATE, RING_MODULATOR, TickBuffer};
use compressor::CompressorInsert;
use distortion::DistortionInsert;
use eq::EqInsert;
use filter::FilterInsert;
use gate::GateInsert;
use ring_modulator::RingModulatorInsert;

/// The number of the switch that every insert effect has.
pub(crate) const ON: u8 = 0;

/// The modules of all insert effects.
const MODULES: [&ModuleDescriptor; 6] = [
    &FILTER,
    &DISTORTION,
    &EQ,
    &COMPRESSOR,
    &GATE,
    &RING_MODULATOR,
];

const _: () = {
    let mut modules: &[&ModuleDescriptor] = &MODULES;
    while let [module, others @ ..] = modules {
        let mut parameters = module.parameters();
        let mut place = 0;
        while let [parameter, rest @ ..] = parameters {
            assert!(
                parameter.number() == place,
                "each parameter of an insert effect lies at the place of its number"
            );
            place += 1;
            parameters = rest;
        }
        modules = others;
    }
};

/// The values of the parameters of an insert effect in a tick, at the places of their numbers.
///
/// The later groups are absent for an effect with few parameters, because a track copies the
/// values in each tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InsertValues {
    first: [f32; GROUP],
    second: Option<[f32; GROUP]>,
    third: Option<[f32; GROUP]>,
    fourth: Option<[f32; GROUP]>,
}

/// The number of values in a group, which the compiler copies without a call.
const GROUP: usize = INSERT_PARAMETERS / 4;

impl InsertValues {
    /// The values without an effect.
    pub(crate) const NONE: Self = Self {
        first: [0.0; GROUP],
        second: None,
        third: None,
        fourth: None,
    };

    /// Takes the values of a module with this number of parameters.
    #[inline]
    pub(crate) fn read(&mut self, values: &[f32; INSERT_PARAMETERS], count: usize) {
        let ([first, second, third, fourth], []) = values.as_chunks() else {
            return;
        };
        self.first = *first;
        self.second = (count > GROUP).then_some(*second);
        self.third = (count > 2 * GROUP).then_some(*third);
        self.fourth = (count > 3 * GROUP).then_some(*fourth);
    }

    /// Returns the values of the first parameters, in the order of their numbers.
    #[inline]
    pub(crate) fn first_groups(&self) -> ([f32; GROUP], [f32; GROUP]) {
        (self.first, self.second.unwrap_or_default())
    }

    /// Returns the value of the parameter with a number, or 0 if there is none.
    #[inline]
    pub(crate) fn get(&self, number: u8) -> f32 {
        let place = usize::from(number);
        let group = match place / GROUP {
            0 => Some(&self.first),
            1 => self.second.as_ref(),
            2 => self.third.as_ref(),
            3 => self.fourth.as_ref(),
            _ => None,
        };
        let value = group.and_then(|group| group.get(place % GROUP));
        value.copied().unwrap_or_default()
    }
}

/// An insert effect with its state.
#[derive(Clone, Debug)]
pub(crate) enum Insert {
    /// No effect, which leaves the signal as it is.
    Empty,
    Filter(FilterInsert),
    Distortion(DistortionInsert),
    Eq(EqInsert),
    Compressor(CompressorInsert),
    Gate(GateInsert),
    RingModulator(RingModulatorInsert),
}

impl Insert {
    /// Returns whether the engine has an effect of this kind.
    pub(crate) fn is_known(kind: ModuleKind) -> bool {
        MODULES.map(ModuleDescriptor::kind).contains(&kind)
    }

    /// Creates the effect of a kind. An unknown kind gives no effect.
    pub(crate) fn new(kind: Option<ModuleKind>, values: &InsertValues) -> Self {
        if kind == Some(FILTER.kind()) {
            Self::Filter(FilterInsert::new(values))
        } else if kind == Some(DISTORTION.kind()) {
            Self::Distortion(DistortionInsert::new(values))
        } else if kind == Some(EQ.kind()) {
            Self::Eq(EqInsert::new(values))
        } else if kind == Some(COMPRESSOR.kind()) {
            Self::Compressor(CompressorInsert::new(values))
        } else if kind == Some(GATE.kind()) {
            Self::Gate(GateInsert::new(values))
        } else if kind == Some(RING_MODULATOR.kind()) {
            Self::RingModulator(RingModulatorInsert::new(values))
        } else {
            Self::Empty
        }
    }

    /// Returns whether this is the effect of `kind`.
    pub(crate) fn is(&self, kind: Option<ModuleKind>) -> bool {
        match self {
            Self::Empty => kind.is_none(),
            Self::Filter(_) => kind == Some(FILTER.kind()),
            Self::Distortion(_) => kind == Some(DISTORTION.kind()),
            Self::Eq(_) => kind == Some(EQ.kind()),
            Self::Compressor(_) => kind == Some(COMPRESSOR.kind()),
            Self::Gate(_) => kind == Some(GATE.kind()),
            Self::RingModulator(_) => kind == Some(RING_MODULATOR.kind()),
        }
    }

    /// Returns for how many ticks a new effect hears the signal before it is heard itself.
    ///
    /// An equalizer that starts at rest rings at the frequencies that it raises. After the
    /// length of one fade, this has died away enough for the change.
    pub(crate) const fn warm_up_ticks(&self) -> usize {
        match self {
            Self::Eq(_) => Crossfade::FRAMES / TICK_FRAMES as usize,
            _ => 0,
        }
    }

    /// Prepares a new effect for a signal that already sounds, which begins with this tick.
    pub(crate) fn start_from(&mut self, left: &TickBuffer, right: &TickBuffer) {
        match self {
            Self::Compressor(compressor) => compressor.start_from(left, right),
            Self::Gate(gate) => gate.start_from(left, right),
            Self::Empty
            | Self::Filter(_)
            | Self::Distortion(_)
            | Self::Eq(_)
            | Self::RingModulator(_) => {}
        }
    }

    pub(crate) fn set(&mut self, values: &InsertValues) {
        match self {
            Self::Empty => {}
            Self::Filter(filter) => filter.set(values),
            Self::Distortion(distortion) => distortion.set(values),
            Self::Eq(eq) => eq.set(values),
            Self::Compressor(compressor) => compressor.set(values),
            Self::Gate(gate) => gate.set(values),
            Self::RingModulator(modulator) => modulator.set(values),
        }
    }

    pub(crate) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        match self {
            Self::Empty => {}
            Self::Filter(filter) => filter.process(left, right),
            Self::Distortion(distortion) => distortion.process(left, right),
            Self::Eq(eq) => eq.process(left, right),
            Self::Compressor(compressor) => compressor.process(left, right),
            Self::Gate(gate) => gate.process(left, right),
            Self::RingModulator(modulator) => modulator.process(left, right),
        }
    }
}
