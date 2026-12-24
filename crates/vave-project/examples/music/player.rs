use core::error::Error;

use vave_dsp::{
    SAMPLE_RATE,
    drums::metal::{LOOP_SAMPLES, Loops},
    reverb::Reverb,
};
use vave_engine::{
    Engine, Fault, StereoBlock, Track, TrackInput, check_instruments,
    mixer::{DELAY_SAMPLES, Lines, MixerChange, Performance},
};
use vave_mod::{ModuleDescriptor, Place};
use vave_project::Project;
use vave_seq::{BlockOutput, Command, Sequencer, TRACKS, TrackIndex};

const BLOCK: usize = 128;

/// The sound of a song, with what the tracks reported.
pub(crate) struct Recording {
    pub(crate) sound: Vec<[f32; 2]>,
    /// The largest sample of each track ahead of the mixer.
    pub(crate) peaks: [f32; TRACKS],
    /// Every fault of a track, and every note that the sequencer refused or stole.
    pub(crate) faults: u32,
}

/// Plays `project` and gives each command of `script` when its number of quarter notes has
/// passed. The song lasts for `quarters` quarter notes.
pub(crate) fn play(
    project: &Project,
    script: &[(u32, Command)],
    quarters: u32,
) -> Result<Recording, Box<dyn Error>> {
    let kinds = project
        .patches()
        .each_ref()
        .map(|patch| patch.module(Place::Instrument).map(ModuleDescriptor::kind));
    check_instruments(kinds)?;

    let mut oscillators = [0; LOOP_SAMPLES];
    let loops = Loops::new(&mut oscillators);
    let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
    let mut lines = Lines::new(
        delay.as_mut_slice().try_into()?,
        reverb.as_mut_slice().try_into()?,
    );
    let mut engine = Box::new(Engine::new());
    let (tracks, mixer) = engine.split();
    let shared = &project.shared()[0];
    for descriptor in vave_engine::MIXER.parameters() {
        let number = descriptor.number();
        let value = shared.value(number).unwrap_or(descriptor.default_value());
        mixer.apply(MixerChange::new(number, value))?;
    }

    let (mut sequencer, mut events) = (Sequencer::new(), BlockOutput::new());
    let settings = project.settings();
    for command in [
        Command::Tempo(settings.tempo()),
        Command::Swing(settings.swing()),
        Command::Mode(settings.key(), settings.mode()),
        Command::Quantization(settings.quantization()),
    ] {
        sequencer.command(command);
    }

    let frames_per_quarter = 6000.0 * SAMPLE_RATE / f32::from(settings.tempo().hundredths());
    let mut script = script.iter().peekable();
    let (mut output, mut sound) = (StereoBlock::SILENT, Vec::new());
    let mut peaks = [0.0_f32; TRACKS];
    loop {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a song has far fewer samples than an f32 counts exactly"
        )]
        let position = sound.len() as f32 / frames_per_quarter;
        #[expect(clippy::cast_precision_loss, reason = "a song has few quarter notes")]
        let is_due = |quarter: u32| quarter as f32 <= position;
        if is_due(quarters) {
            break;
        }
        while let Some((_, command)) = script.next_if(|(quarter, _)| is_due(*quarter)) {
            sequencer.command(*command);
        }
        sequencer.next_block(project.song(), project.patches(), &mut events);
        for (((index, track), patch), chops) in TrackIndex::all()
            .zip(&mut *tracks)
            .zip(project.patches())
            .zip(project.chops())
        {
            let mut input = TrackInput::new(index, &events, &[])
                .with_chops(chops)
                .with_loops(loops);
            if sound.is_empty() {
                input = input.with_patch(patch);
            }
            track.render(&input);
        }
        for (peak, track) in peaks.iter_mut().zip(&*tracks) {
            let [left, right] = track.report().peaks();
            *peak = peak.max(left).max(right);
        }
        let audio = tracks.each_ref().map(Track::audio);
        mixer.mix(audio, &Performance::NONE, &events, &mut lines, &mut output);
        let frames = output.left().iter().zip(output.right());
        sound.extend(frames.map(|(left, right)| [*left, *right]));
        debug_assert_eq!(sound.len() % BLOCK, 0);
    }
    let count = |track: &Track| -> u32 {
        [
            Fault::DroppedNote,
            Fault::RefusedChange,
            Fault::UnknownModule,
            Fault::SilentRecording,
            Fault::BrokenBlock,
        ]
        .map(|fault| track.report().count(fault))
        .iter()
        .sum()
    };
    let refused = TrackIndex::all()
        .map(|track| sequencer.refused_starts(track) + sequencer.stolen_notes(track));
    Ok(Recording {
        sound,
        peaks,
        faults: tracks.iter().map(count).sum::<u32>() + refused.sum::<u32>(),
    })
}
