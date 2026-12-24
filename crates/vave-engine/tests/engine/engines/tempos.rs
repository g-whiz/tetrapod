use vave_dsp::SAMPLE_RATE;
use vave_engine::{Recording, SAMPLER, SampleFormat, Track, TrackInput, chops::Chop};
use vave_mod::{Norm, Place};
use vave_seq::{BlockOutput, Command, Tempo};

use crate::song::{BLOCK, Material, Stage, bits, track};

const SAMPLES: u32 = 50 * 505;

fn data() -> Vec<u8> {
    let mut data = vec![0; 50 * 192];
    for block in data.chunks_mut(192) {
        block[..2].copy_from_slice(&16_384_i16.to_le_bytes());
    }
    data
}

/// Returns a stage whose sampler plays a bar of a constant in time with the song.
fn stage<'a>(material: &(Vec<Recording<'a>>, vave_dsp::drums::metal::Loops<'a>)) -> Stage<'a> {
    let mut stage = Stage::new(material);
    stage.chops[0]
        .set(0, Some(Chop::new(0, 0, SAMPLES).unwrap()))
        .unwrap();
    stage.equip(0, &SAMPLER);
    stage.set(0, Place::Instrument, 0, Norm::ONE);
    stage.set(0, Place::Instrument, 2, Norm::ZERO);
    stage.load(0);
    stage
}

#[test]
fn a_break_lasts_its_bar_at_the_tempo_of_the_song() {
    let (data, mut material) = (data(), Material::new());
    let (_, loops) = material.lend();
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, SAMPLES, 1).unwrap();
    for beats in [60_u16, 120, 180] {
        let mut stage = stage(&(vec![recording], loops));
        let tempo = Tempo::new(100 * beats).unwrap();
        stage.sequencer.command(Command::Tempo(tempo));
        stage.press(0, 0, 0, (0, 128));
        let mut track = Track::new();
        let mut blocks = 0_u16;
        let mut is_sounding = false;
        loop {
            stage.next_block();
            track.render(&stage.input(0));
            stage.finish_block();
            let sounding = track.audio().channels()[0]
                .iter()
                .filter(|sample| **sample != 0.0);
            let count = u16::try_from(sounding.count()).unwrap();
            if is_sounding && count == 0 {
                break;
            }
            is_sounding |= count > 0;
            blocks += u16::from(count > 0);
        }
        let bar = 4.0 * 60.0 / f32::from(beats) * SAMPLE_RATE;
        let expected = bar / 128.0;
        let error = (f32::from(blocks) - expected).abs();
        assert!(error <= 2.0, "{beats} BPM: {blocks} blocks for {expected}");
    }
}

#[test]
fn a_track_keeps_the_last_tempo_while_the_position_rests() {
    let (data, mut material) = (data(), Material::new());
    let (_, loops) = material.lend();
    let recordings =
        vec![Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, SAMPLES, 1).unwrap()];
    let play = |rests: bool| {
        let mut stage = stage(&(recordings.clone(), loops));
        stage
            .sequencer
            .command(Command::Tempo(Tempo::new(9000).unwrap()));
        stage.press(0, 0, 0, (0, 128));
        let resting = BlockOutput::new();
        let mut track_of_song = Track::new();
        let mut sound = Vec::new();
        for block in 0..1000 {
            stage.next_block();
            if rests && block > 5 {
                track_of_song.render(&TrackInput::new(track(0), &resting, &recordings));
            } else {
                track_of_song.render(&stage.input(0));
            }
            stage.finish_block();
            sound.extend(bits(track_of_song.audio().channels()[0]));
        }
        sound
    };
    let expected = play(false);
    assert!(expected[800 * BLOCK] != 0 && expected[999 * BLOCK] == 0);
    assert_eq!(play(true), expected);
}
