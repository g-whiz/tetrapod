use core::{array, hint::black_box};

use vave_dsp::{
    TICK_FRAMES,
    drums::{
        clap::Clap,
        kick::Kick,
        metal::{Metal, Oscillators},
        presets::{self, Preset, Sound},
        snare::Snare,
    },
};

use super::{Cores, LoadKernel, SetUp, Stage, StagedProcess};
use crate::Kernel;

/// The kernels that render one drum hit of each model.
pub(crate) const KERNELS: &[Kernel] = &[
    hit("hit-oscillators", |load, _, drive| {
        load.loops.fill();
        let mut oscillators = Oscillators::new(black_box(1));
        let mut pair = [0.0; TICK];
        render(drive, |output| {
            oscillators.render(&load.loops, &mut pair, output);
        });
    }),
    hit("hit-kick", |_, _, drive| play(&presets::KICK_909, drive)),
    hit("hit-snare", |_, _, drive| play(&presets::SNARE_909, drive)),
    hit("hit-hat", |_, _, drive| play(&presets::OPEN_HAT_808, drive)),
    hit("hit-cymbal", |_, _, drive| {
        play(&presets::CYMBAL_808, drive);
    }),
    hit("hit-cowbell", |_, _, drive| {
        play(&presets::COWBELL_808, drive);
    }),
    hit("hit-clap", |_, _, drive| play(&presets::CLAP_808, drive)),
];

const TICK: usize = TICK_FRAMES as usize;

type Drive<'a> = &'a mut dyn FnMut(&mut StagedProcess<'_>);

const fn hit(name: &'static str, set_up: SetUp) -> Kernel {
    Kernel::from_load(name, LoadKernel::new(set_up, Cores::Either))
}

/// Renders the left channel in control ticks.
fn render(drive: Drive<'_>, mut tick: impl FnMut(&mut [f32; TICK])) {
    drive(&mut |left, _, observe| {
        for output in left.as_chunks_mut().0 {
            tick(output);
        }
        observe(Stage::Drums);
    });
}

fn play(preset: &Preset, drive: Drive<'_>) {
    match black_box(preset.sound) {
        Sound::Kick(kind, settings) => {
            let mut kick = Kick::new(kind, 1, settings);
            render(drive, |output| {
                kick.set(settings);
                kick.render(output);
            });
        }
        Sound::Snare(kind, settings) => {
            let mut snare = Snare::new(kind, 1, settings);
            render(drive, |output| {
                snare.set(settings);
                snare.render(output);
            });
        }
        Sound::Metal(kind, settings) => {
            let squares: [f32; TICK] = array::from_fn(|place| if place < 16 { 1.0 } else { 0.0 });
            let mut metal = Metal::new(kind, settings);
            render(drive, |output| {
                metal.set(settings);
                metal.render(black_box(&squares), output);
            });
        }
        Sound::Clap(kind, settings) => {
            let mut clap = Clap::new(kind, 1, settings);
            render(drive, |output| {
                clap.set(settings);
                clap.render(output);
            });
        }
        _ => {}
    }
}
