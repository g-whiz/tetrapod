use vave_dsp::{
    Ramp,
    compressor::Compressor,
    distortion::{Distortion, Drive},
    eq::Eq,
};
use vave_mod::{ParameterIndex, Place, SongPosition, TrackModulation, VoiceIndex};

use super::{
    BLOCKS_PER_START, Stage, TICK_FRAMES,
    busy::Reading,
    chain,
    kit::{Kit, Start},
    patch::{self, FULL, TICK_ADVANCE},
    voices::{Break, Mixed, Synth, Voice, VoiceValues},
};
use crate::BLOCK_FRAMES;

/// What a track plays.
#[derive(Clone, Copy, Debug)]
pub(super) enum Instrument {
    /// 2 voices of the break sampler.
    Breaks(Reading),
    /// 4 hits of the drum kit.
    Drums(Start),
    /// 4 voices of a synthesizer.
    Synthesizer,
}

/// One track of the load: its modulation, its voices, its inserts, and its
/// channel.
///
/// Nothing in it refers to another track.
#[derive(Clone, Debug)]
pub struct Track {
    pub(super) modulation: TrackModulation,
    pub(super) position: SongPosition,
    sound: Option<Sound>,
    blocks: u8,
    left: [f32; BLOCK_FRAMES],
    right: [f32; BLOCK_FRAMES],
}

#[derive(Clone, Debug)]
struct Sound {
    voices: Voices,
    of_voice: [Option<ParameterIndex>; 7],
    of_track: [Option<ParameterIndex>; 13],
    distortion: Distortion,
    compressor: Compressor,
    eq: Eq,
    gains: [Ramp; 2],
}

#[derive(Clone, Debug)]
enum Voices {
    Breaks([Mixed<Break>; 2]),
    Drums(Kit),
    Synthesizer([Mixed<Synth>; 4]),
}

impl Track {
    pub(super) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            position: SongPosition::START,
            sound: None,
            blocks: 0,
            left: [0.0; BLOCK_FRAMES],
            right: [0.0; BLOCK_FRAMES],
        }
    }

    pub(super) fn start(&mut self, instrument: Instrument, number: u8) {
        self.start_modulation(number);
        patch::set_up(&mut self.modulation, FULL);
        self.blocks = 0;
        self.sound = Some(Sound::new(instrument, &self.modulation));
    }

    /// Empties the modulation of the track, whose seed depends on `number`.
    pub(super) fn start_modulation(&mut self, number: u8) {
        const EMPTY: TrackModulation = TrackModulation::new();
        self.modulation = EMPTY;
        self.position = SongPosition::START;
        patch::set_seed(&mut self.modulation, number);
    }

    /// Renders the next block and calls `observe` after each stage of each control
    /// tick.
    ///
    /// The function is for the audio path, whose limit it measures.
    pub fn render(&mut self, observe: &mut dyn FnMut(Stage)) {
        let Some(sound) = &mut self.sound else {
            return;
        };
        self.left.fill(0.0);
        self.right.fill(0.0);
        let starts = self.blocks == 0;
        self.blocks = (self.blocks + 1) % BLOCKS_PER_START;
        let (left, _) = self.left.as_chunks_mut::<TICK_FRAMES>();
        let (right, _) = self.right.as_chunks_mut::<TICK_FRAMES>();
        for (tick, (left, right)) in left.iter_mut().zip(right).enumerate() {
            if starts && tick == 0 {
                patch::start_notes(&mut self.modulation, sound.voices.count(), self.position);
                sound.voices.start();
            }
            self.position = self.position.advanced(TICK_ADVANCE);
            self.modulation.tick(self.position);
            observe(Stage::Modulation);
            sound.render(&self.modulation, left, right, observe);
        }
    }

    /// Returns both channels of the last block.
    #[must_use]
    pub const fn output(&self) -> (&[f32; BLOCK_FRAMES], &[f32; BLOCK_FRAMES]) {
        (&self.left, &self.right)
    }
}

impl Sound {
    fn new(instrument: Instrument, modulation: &TrackModulation) -> Self {
        let find = |number| modulation.patch().parameter(Place::Instrument, number);
        Self {
            voices: match instrument {
                Instrument::Breaks(reading) => {
                    Voices::Breaks([(); 2].map(|()| Mixed::new(Break::new(reading))))
                }
                Instrument::Drums(start) => Voices::Drums(Kit::new(start)),
                Instrument::Synthesizer => {
                    Voices::Synthesizer([(); 4].map(|()| Mixed::new(Synth::new())))
                }
            },
            of_voice: [64, 68, 72, 65, 69, 73, 66].map(find),
            of_track: [0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3].map(find),
            distortion: Distortion::new(Drive::MIN),
            compressor: chain::compressor(0.0, 1.0),
            eq: chain::equalizer([1000.0; 4], [0.0; 4]),
            gains: [Ramp::new(0.0); 2],
        }
    }

    /// Renders one control tick over silence.
    fn render(
        &mut self,
        modulation: &TrackModulation,
        left: &mut [f32; TICK_FRAMES],
        right: &mut [f32; TICK_FRAMES],
        observe: &mut dyn FnMut(Stage),
    ) {
        let numbers = &self.of_voice;
        let values = |voice| voice_values(modulation, numbers, voice);
        observe(match &mut self.voices {
            Voices::Breaks(voices) => {
                add_voices(voices, values, left, right);
                Stage::Breaks
            }
            Voices::Drums(kit) => {
                kit.add_to(values, left, right);
                Stage::Drums
            }
            Voices::Synthesizer(voices) => {
                add_voices(voices, values, left, right);
                Stage::Synthesizer
            }
        });

        let value = |place: usize| {
            self.of_track[place].map_or(0.0, |parameter| modulation.track_value(parameter))
        };
        let drive = Drive::new(18.0 + 18.0 * value(4)).unwrap_or(Drive::MIN);
        self.distortion.set(drive);
        self.distortion.process(left, right);
        observe(Stage::Distortion);

        let (threshold, ratio) = (-30.0 + 30.0 * value(5), 4.0 + 3.0 * value(6));
        chain::set_compressor(&mut self.compressor, threshold, ratio);
        self.compressor.process(left, right);
        observe(Stage::Compressor);

        let frequencies = [value(0), value(1), value(2), value(3)];
        let gains = [
            12.0 * value(5),
            12.0 * value(6),
            12.0 * value(8) - 6.0,
            12.0 * value(9) - 6.0,
        ];
        chain::set_equalizer(&mut self.eq, frequencies, gains);
        self.eq.process(left, right);
        observe(Stage::Eq);

        let (level, pan) = (value(10), value(7));
        for ((samples, ramp), share) in [left, right]
            .into_iter()
            .zip(&mut self.gains)
            .zip([1.0 - pan, 1.0 + pan])
        {
            ramp.set_target(0.5 * level * share, 32);
            for sample in samples {
                *sample *= ramp.advance();
            }
        }
        observe(Stage::Channel);
    }
}

impl Voices {
    const fn count(&self) -> usize {
        match self {
            Self::Breaks(voices) => voices.len(),
            Self::Drums(kit) => kit.count(),
            Self::Synthesizer(voices) => voices.len(),
        }
    }

    fn start(&mut self) {
        match self {
            Self::Breaks(voices) => voices.iter_mut().for_each(Mixed::start),
            Self::Drums(kit) => kit.start(),
            Self::Synthesizer(voices) => voices.iter_mut().for_each(Mixed::start),
        }
    }
}

pub(super) fn add_voices<V: Voice>(
    voices: &mut [Mixed<V>],
    values: impl Fn(VoiceIndex) -> VoiceValues,
    left: &mut [f32],
    right: &mut [f32],
) {
    for (voice, index) in voices.iter_mut().zip(VoiceIndex::all()) {
        voice.add_to(&values(index), left, right);
    }
}

fn voice_values(
    modulation: &TrackModulation,
    parameters: &[Option<ParameterIndex>; 7],
    voice: VoiceIndex,
) -> VoiceValues {
    let [cutoff, first, second, width, resonance, pan, level] = parameters.map(|parameter| {
        parameter.map_or(0.0, |parameter| modulation.voice_value(parameter, voice))
    });
    VoiceValues {
        frequencies: [cutoff, first, second],
        positions: [width, resonance, pan],
        level,
    }
}
