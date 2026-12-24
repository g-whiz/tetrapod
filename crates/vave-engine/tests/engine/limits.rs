use vave_engine::voices::{Placement, Previous, Voices};
use vave_mod::{VOICES, VoiceIndex};

use crate::model::{Rule, end, note, started, surplus, voice};

const ALL: u8 = VOICES.to_le_bytes()[0];
const EVEN: [f32; VOICES] = [1.0; VOICES];

/// Returns voices that all sound, with the notes 0 to 3.
fn full(rule: Rule) -> Voices {
    let mut voices = Voices::new();
    for number in 0..ALL {
        rule.start(&mut voices, note(0, number.into(), number), ALL, EVEN);
    }
    voices.finish_tick();
    voices
}

fn remove_surplus(rule: Rule, voices: &mut Voices, limit: u8, loudness: [f32; VOICES]) -> Vec<u8> {
    core::iter::from_fn(|| surplus(rule, voices, limit, loudness))
        .map(VoiceIndex::number)
        .collect()
}

fn sounding(voices: &Voices) -> usize {
    voices.oldest_first().count()
}

#[test]
fn a_line_of_notes_leaves_one_voice_after_the_limit_falls_to_one() {
    let mut voices = full(Rule::Notes);
    for id in 0..u16::from(ALL) {
        voices.note_off(end(0, id));
    }
    voices.finish_tick();
    let mut levels = EVEN;
    let leaving = remove_surplus(Rule::Notes, &mut voices, 1, levels);
    assert_eq!(leaving.len(), VOICES - 1);
    for id in 10..1010 {
        voices.note_off(end(0, id - 1));
        let placement = Rule::Notes.start(&mut voices, note(1, id, 60), 1, levels);
        let Placement::Started { voice, .. } = placement else {
            panic!("the note {id} got {placement:?}");
        };
        assert!(!voices.is_leaving(voice));
        levels[usize::from(voice.number())] = 1.0;
        for _ in 0..100 {
            voices.finish_tick();
        }
        for index in VoiceIndex::all() {
            if !voices.is_leaving(index) {
                continue;
            }
            let level = &mut levels[usize::from(index.number())];
            *level *= 0.5;
            if *level < 0.0001 {
                voices.end_voice(index);
            }
        }
        assert_eq!(remove_surplus(Rule::Notes, &mut voices, 1, levels), []);
        assert!(id < 30 || sounding(&voices) == 1, "after the note {id}");
    }
}

#[test]
fn new_notes_do_not_bring_the_voices_back_that_have_to_leave() {
    let mut voices = full(Rule::Notes);
    voices.note_off(end(0, 0));
    voices.note_off(end(0, 1));
    let leaving = remove_surplus(Rule::Notes, &mut voices, 2, EVEN);
    assert_eq!(leaving, [0, 1]);
    for (id, taken) in [(10, 2), (11, 3)] {
        let placement = Rule::Notes.start(&mut voices, note(5, id, 70), 2, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(placement, started(taken, Previous::Sounding));
    }
    let placement = Rule::Notes.start(&mut voices, note(6, 12, 70), 2, EVEN);
    assert_eq!(placement, Placement::Dropped);
    for number in leaving {
        assert!(voices.is_leaving(voice(number)));
        voices.end_voice(voice(number));
    }
    assert_eq!(sounding(&voices), 2);
}

#[test]
fn a_kit_keeps_one_hit_after_the_limit_falls_to_one() {
    let mut voices = full(Rule::Hits);
    let leaving = remove_surplus(Rule::Hits, &mut voices, 1, [0.5, 1.0, 0.2, 0.7]);
    assert_eq!(leaving, [2, 0, 3]);
    for number in leaving {
        voices.end_voice(voice(number));
    }
    for id in 9..509_u16 {
        let number = id.to_le_bytes()[0] % 8;
        let placement = Rule::Hits.start(&mut voices, note(0, id, number), 1, EVEN);
        assert!(matches!(placement, Placement::Started { .. }));
        assert_eq!(sounding(&voices), 1, "after the hit {id}");
        voices.finish_tick();
    }
}

#[test]
fn a_leaving_voice_takes_a_note_while_too_few_stay() {
    for rule in [Rule::Hits, Rule::Notes] {
        let mut voices = full(rule);
        assert_eq!(remove_surplus(rule, &mut voices, 2, EVEN), [0, 1]);
        voices.end_voice(voice(3));
        let placement = rule.start(&mut voices, note(3, 9, 9), 2, [0.9, 0.3, 0.1, 0.1]);
        assert_eq!(placement, started(1, Previous::Sounding), "{rule:?}");
        assert!(!voices.is_leaving(voice(1)));
        assert_eq!(voices.note_off(end(4, 9)), Some(voice(1)));
    }
}

#[test]
fn the_same_hit_starts_anew_beside_the_one_that_leaves() {
    let mut voices = full(Rule::Hits);
    assert_eq!(remove_surplus(Rule::Hits, &mut voices, 3, EVEN), [0]);
    let placement = Rule::Hits.start(&mut voices, note(0, 9, 0), 3, EVEN);
    assert_eq!(placement, started(1, Previous::Sounding));
    assert!(voices.is_leaving(voice(0)));
}

#[test]
fn a_note_that_starts_in_this_tick_does_not_leave() {
    for rule in [Rule::Hits, Rule::Notes] {
        let mut voices = Voices::new();
        for number in 0..ALL {
            rule.start(&mut voices, note(0, number.into(), number), ALL, EVEN);
        }
        assert_eq!(remove_surplus(rule, &mut voices, 1, EVEN), []);
        voices.finish_tick();
        assert_eq!(remove_surplus(rule, &mut voices, 1, EVEN), [0, 1, 2]);
    }
}

#[test]
fn voices_come_in_the_order_of_their_notes() {
    let mut voices = full(Rule::Hits);
    voices.start_hit(note(0, 9, 1), ALL, |_| 1.0);
    voices.end_voice(voice(2));
    let order: Vec<u8> = voices.oldest_first().map(VoiceIndex::number).collect();
    assert_eq!(order, [0, 3, 1]);
}
