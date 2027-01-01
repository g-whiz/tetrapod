use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Norm, PatchChange, Place,
    SlotIndex, Source,
};

use crate::clicks::{WINDOW, click, to_f64};

use super::stage::{NOISE, PULSE, SINE, Stage, TICK, down, number, plain};

/// The number of the rate of an LFO.
const RATE: u8 = 1;

const SAW: Norm = Norm::for_choice(1, 4);

/// The steps of an [`Amount`] that lead from the middle through the whole range.
const FULL: i16 = 8192;

/// The frames of one cycle of the LFO at 1 Hz, where it starts.
const FRAMES: u32 = 44_160;

/// Plays a note whose width an LFO moves by up to `amount` to both sides of the middle, at its
/// fastest or as it starts.
fn play(shape: Norm, key: u8, is_fast: bool, amount: i16) -> Vec<f32> {
    let mut settings = plain();
    settings.extend([
        (number::FIRST_SHAPE, shape),
        (number::FIRST_WIDTH, Norm::HALF),
    ]);
    let mut stage = Stage::new(&settings);
    let slot = SlotIndex::new(0).unwrap();
    let modulator = Modulator::new(ModulatorKind::Lfo);
    stage.apply(PatchChange::Slot(slot, Some(modulator)));
    let patch = stage.modulation.patch();
    let rate = patch.parameter(Place::Slot(slot), RATE).unwrap();
    let width = patch
        .parameter(Place::Instrument, number::FIRST_WIDTH)
        .unwrap();
    let connection = Connection::new(Source::Slot(slot), width, Amount::new(amount).unwrap());
    let first = ConnectionIndex::new(0).unwrap();
    stage.apply(PatchChange::Connection(first, Some(connection)));
    if is_fast {
        stage.apply(PatchChange::Base(rate, Norm::ONE));
    }
    stage.press(&[down(0, 0, key, 128)]);
    stage.run(4096 + FRAMES);
    let [mut left, _] = stage.audio;
    left.split_off(4096)
}

/// The notes lie above 3 kHz and so does all of their sound, so all energy between 500 Hz and
/// 2 kHz belongs to clicks, aliases, and the steps of the width. The limit is the level at which a
/// fade counts as free of clicks, and it holds for the worst moment.
///
/// The LFO moves the width through the whole range at its usual 1 Hz and at its fastest 40 Hz. The
/// fast one has the limit from key 115 on. At key 103, its energy is up to 3 dB higher, partly
/// because the many tones that it puts around the note reach down to 2 kHz, and partly because
/// the width follows the curve of the LFO in straight lines.
#[test]
fn an_lfo_on_the_width_of_a_high_note_adds_no_low_sound() {
    for shape in [SINE, SAW, PULSE] {
        for (key, is_fast) in [(103, false), (108, false), (115, true), (121, true)]
            .into_iter()
            .chain([(127, false), (127, true)])
        {
            let sound = play(shape, key, is_fast, FULL);
            let still = play(shape, key, is_fast, 0);
            assert_ne!(sound, still, "the LFO is silent");
            for window in sound.as_chunks::<WINDOW>().0 {
                let window: Vec<f64> = window.iter().map(|sample| f64::from(*sample)).collect();
                let level = click(&[0.0; WINDOW], &window);
                assert!(
                    level < -60.0,
                    "{level} dB for {shape:?} at key {key}, fast: {is_fast}"
                );
            }
        }
    }
}

/// The first step of a tick is as large as the others. A second has 1,380 ticks, which give its
/// size to within 0.2 dB.
#[test]
fn an_lfo_on_the_width_of_a_noise_does_not_click() {
    let sound = play(NOISE, 69, true, FULL);
    let steps: Vec<f64> = sound
        .windows(2)
        .map(|pair| f64::from(pair[1] - pair[0]).powi(2))
        .collect();
    let first: f64 = steps.iter().step_by(TICK).sum();
    let all: f64 = steps.iter().sum();
    let size = 10.0 * (first / all * to_f64(TICK)).log10();
    assert!(size < 1.0, "the steps between two ticks have {size} dB");
}
