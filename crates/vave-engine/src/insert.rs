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

/// The numbers of `Mix` in the effects whose kernels do not mix by themselves.
mod mix {
    pub(super) const FILTER: u8 = 5;
    pub(super) const EQ: u8 = 11;
    pub(super) const COMPRESSOR: u8 = 7;
    pub(super) const GATE: u8 = 6;
}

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
    let mixed = [
        (&FILTER, mix::FILTER),
        (&EQ, mix::EQ),
        (&COMPRESSOR, mix::COMPRESSOR),
        (&GATE, mix::GATE),
    ];
    let mut place = 0;
    while place < mixed.len() {
        let (module, number) = mixed[place];
        assert!(
            module.parameters().len() == number as usize + 1,
            "the mix is the last parameter of the effect"
        );
        place += 1;
    }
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
}

/// The number of values in a group, which the compiler copies without a call.
const GROUP: usize = INSERT_PARAMETERS / 3;

impl InsertValues {
    /// The values without an effect.
    pub(crate) const NONE: Self = Self {
        first: [0.0; GROUP],
        second: None,
        third: None,
    };

    /// Takes the values of a module with this number of parameters.
    #[inline]
    pub(crate) fn read(&mut self, values: &[f32; INSERT_PARAMETERS], count: usize) {
        let ([first, second, third], []) = values.as_chunks() else {
            return;
        };
        self.first = *first;
        self.second = (count > GROUP).then_some(*second);
        self.third = (count > 2 * GROUP).then_some(*third);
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
            _ => None,
        };
        let value = group.and_then(|group| group.get(place % GROUP));
        value.copied().unwrap_or_default()
    }
}

/// An insert effect with its state, and the share of its sound in the output.
#[derive(Clone, Debug)]
pub(crate) struct Insert {
    kernel: Kernel,
    /// The share at the end of the last tick, and that at the end of the next one. Between them
    /// it moves in a straight line.
    mix: [f32; 2],
    /// The number of the parameter with the share, unless the kernel has none or mixes by itself.
    /// One read for all kinds keeps the code of a slot short.
    number: Option<u8>,
}

/// The part of an effect that changes the whole signal, or for a distortion and a ring modulator
/// the share that their own `Mix` sets.
#[derive(Clone, Debug)]
enum Kernel {
    /// No effect, which leaves the signal as it is.
    Empty,
    Filter(FilterInsert),
    Distortion(DistortionInsert),
    Eq(EqInsert),
    Compressor(CompressorInsert),
    Gate(GateInsert),
    RingModulator(RingModulatorInsert),
}

/// The mix of an effect that is heard alone.
const WET: f32 = 1.0;

impl Insert {
    pub(crate) const EMPTY: Self = Self {
        kernel: Kernel::Empty,
        mix: [WET; 2],
        number: None,
    };

    /// Returns whether the engine has an effect of this kind.
    pub(crate) fn is_known(kind: ModuleKind) -> bool {
        MODULES.map(ModuleDescriptor::kind).contains(&kind)
    }

    /// Creates the effect of a kind. An unknown kind gives no effect.
    pub(crate) fn new(kind: Option<ModuleKind>, values: &InsertValues) -> Self {
        let (kernel, number) = if kind == Some(FILTER.kind()) {
            (Kernel::Filter(FilterInsert::new(values)), Some(mix::FILTER))
        } else if kind == Some(DISTORTION.kind()) {
            (Kernel::Distortion(DistortionInsert::new(values)), None)
        } else if kind == Some(EQ.kind()) {
            (Kernel::Eq(EqInsert::new(values)), Some(mix::EQ))
        } else if kind == Some(COMPRESSOR.kind()) {
            (
                Kernel::Compressor(CompressorInsert::new(values)),
                Some(mix::COMPRESSOR),
            )
        } else if kind == Some(GATE.kind()) {
            (Kernel::Gate(GateInsert::new(values)), Some(mix::GATE))
        } else if kind == Some(RING_MODULATOR.kind()) {
            (
                Kernel::RingModulator(RingModulatorInsert::new(values)),
                None,
            )
        } else {
            (Kernel::Empty, None)
        };
        Self {
            kernel,
            mix: [number.map_or(WET, |number| values.get(number)); 2],
            number,
        }
    }

    /// Returns whether this is the effect of `kind`.
    pub(crate) fn is(&self, kind: Option<ModuleKind>) -> bool {
        match self.kernel {
            Kernel::Empty => kind.is_none(),
            Kernel::Filter(_) => kind == Some(FILTER.kind()),
            Kernel::Distortion(_) => kind == Some(DISTORTION.kind()),
            Kernel::Eq(_) => kind == Some(EQ.kind()),
            Kernel::Compressor(_) => kind == Some(COMPRESSOR.kind()),
            Kernel::Gate(_) => kind == Some(GATE.kind()),
            Kernel::RingModulator(_) => kind == Some(RING_MODULATOR.kind()),
        }
    }

    /// Returns for how many ticks a new effect hears the signal before it is heard itself.
    ///
    /// An equalizer that starts at rest rings at the frequencies that it raises. After the
    /// length of one fade, this has died away enough for the change.
    pub(crate) const fn warm_up_ticks(&self) -> usize {
        match self.kernel {
            Kernel::Eq(_) => Crossfade::FRAMES / TICK_FRAMES as usize,
            _ => 0,
        }
    }

    /// Prepares a new effect for a signal that already sounds, which begins with this tick.
    pub(crate) fn start_from(&mut self, left: &TickBuffer, right: &TickBuffer) {
        match &mut self.kernel {
            Kernel::Compressor(compressor) => compressor.start_from(left, right),
            Kernel::Gate(gate) => gate.start_from(left, right),
            Kernel::Empty
            | Kernel::Filter(_)
            | Kernel::Distortion(_)
            | Kernel::Eq(_)
            | Kernel::RingModulator(_) => {}
        }
    }

    pub(crate) fn set(&mut self, values: &InsertValues) {
        if let Some(number) = self.number {
            self.mix[1] = values.get(number);
        }
        match &mut self.kernel {
            Kernel::Empty => {}
            Kernel::Filter(filter) => filter.set(values),
            Kernel::Distortion(distortion) => distortion.set(values),
            Kernel::Eq(eq) => eq.set(values),
            Kernel::Compressor(compressor) => compressor.set(values),
            Kernel::Gate(gate) => gate.set(values),
            Kernel::RingModulator(modulator) => modulator.set(values),
        }
    }

    pub(crate) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        if self.mix.map(f32::to_bits) == [WET.to_bits(); 2] {
            self.kernel.process(left, right);
        } else {
            self.process_mixed(left, right);
        }
    }

    /// Adds the unchanged signal. The kernel also runs at a mix of 0, so that its filters and
    /// levels follow the signal and no mix that rises brings back an old sound.
    ///
    /// The copy moves several words at once, which takes a third of the time of `memcpy`. A
    /// function that returns it would copy it twice.
    #[inline(never)]
    fn process_mixed(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        const STEP: f32 = 1.0 / TICK_FRAMES as f32;
        let mut dry = [[[0.0; PASS]; PASSES]; 2];
        for (dry, signal) in dry.iter_mut().zip([&*left, &*right]) {
            for (dry, signal) in dry.iter_mut().zip(signal.as_chunks().0) {
                *dry = *signal;
            }
        }
        self.kernel.process(left, right);
        let [last, next] = self.mix;
        let step = (next - last) * STEP;
        for (dry, signal) in dry.iter().zip([left, right]) {
            add_dry(dry, signal.as_chunks_mut().0, last, step);
        }
        self.mix[0] = next;
    }
}

/// Mixes a channel with the dry one, with a share that rises by `step` in each frame. As it gets
/// slices, it stays a short loop, and the missing lines of a long one would cost more.
#[inline(never)]
fn add_dry(dry: &[[f32; PASS]], wet: &mut [[f32; PASS]], mut mix: f32, step: f32) {
    for (dry, wet) in dry.iter().zip(wet) {
        *wet = mixed(dry, wet, &mut mix, step);
    }
}

/// The frames that a pass of a loop takes, because each jump back costs as much as three
/// additions. The compiler copies this many values without a call.
const PASS: usize = 4;
const PASSES: usize = TICK_FRAMES as usize / PASS;

/// Returns the next frames of a mix whose share rises by `step` in each frame.
#[inline]
fn mixed(dry: &[f32; PASS], wet: &[f32; PASS], mix: &mut f32, step: f32) -> [f32; PASS] {
    let [dry_0, dry_1, dry_2, dry_3] = *dry;
    let [wet_0, wet_1, wet_2, wet_3] = *wet;
    let mut next = |dry: f32, wet: f32| {
        *mix += step;
        dry + *mix * (wet - dry)
    };
    [
        next(dry_0, wet_0),
        next(dry_1, wet_1),
        next(dry_2, wet_2),
        next(dry_3, wet_3),
    ]
}

impl Kernel {
    #[inline]
    fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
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
