use vave_engine::overload::{
    Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
    costs::{RING_DOWN_FIRST, RING_DOWN_FURTHER, RING_DOWN_LATER, VoiceKind},
    plan,
};
use vave_mod::VoiceIndex;
use vave_seq::{Frame, NOTE_STARTS, NoteNumber};

mod instrument;
mod pressure;
pub(crate) mod reference;

const NO_CYCLES: Cycles = Cycles::ZERO;

fn number(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn new_note(frame: u8, note: u8, cost: Cycles) -> NewNote {
    NewNote::new(Frame::new(frame).unwrap(), number(note), cost)
}

fn held(age: u32, note: u8) -> VoiceLoad {
    in_state(age, note, VoiceState::Held)
}

fn in_state(age: u32, note: u8, state: VoiceState) -> VoiceLoad {
    let cost = VoiceKind::Synthesizer.cost().running();
    VoiceLoad::new(age, number(note), cost, state)
}

fn cycles(numbers: impl IntoIterator<Item = Cycles>) -> Cycles {
    numbers.into_iter().fold(NO_CYCLES, Cycles::plus)
}

fn ended(plan: TrackPlan) -> Vec<u8> {
    let voices = VoiceIndex::all().filter(|voice| plan.ends(*voice));
    voices.map(VoiceIndex::number).collect()
}

fn skipped(plan: TrackPlan) -> Vec<usize> {
    (0..NOTE_STARTS)
        .filter(|place| plan.skips(*place))
        .collect()
}

fn synthesizer<'a>() -> TrackLoad<'a> {
    TrackLoad::new(Sharing::Voices(4), NO_CYCLES)
}

/// The largest budget at which something still goes.
fn just_too_little<const TRACKS: usize>(tracks: &[TrackLoad<'_>; TRACKS]) -> Cycles {
    let (mut low, mut high) = (0, 10_000_000);
    while low < high {
        let middle = u32::midpoint(low, high + 1);
        if plan(tracks, Cycles::new(middle)) == [TrackPlan::NOTHING; TRACKS] {
            high = middle - 1;
        } else {
            low = middle;
        }
    }
    Cycles::new(low)
}

#[test]
fn a_start_costs_at_least_as_much_as_a_later_block() {
    let dearest_end = RING_DOWN_FIRST.max(RING_DOWN_FURTHER);
    for kind in VoiceKind::ALL {
        let cost = kind.cost();
        assert!(cost.start() >= cost.running(), "{kind:?}");
        assert!(cost.running() >= dearest_end, "{kind:?}");
    }
}

#[test]
fn a_new_bass_note_ends_the_one_that_is_still_held() {
    let note = [new_note(0, 38, VoiceKind::Synthesizer.cost().start())];
    let pad = synthesizer().with_voices([
        Some(held(500, 60)),
        Some(held(500, 64)),
        Some(held(500, 67)),
        None,
    ]);
    let bass = synthesizer()
        .with_voices([Some(held(900, 36)), None, None, None])
        .with_notes(&note);
    let tracks = [pad, bass];
    let [pad, bass] = plan(&tracks, just_too_little(&tracks));
    assert_eq!((ended(pad), ended(bass)), (vec![], vec![0]));
}

#[test]
fn the_oldest_note_of_a_chord_ends_before_an_older_bass() {
    let note = [new_note(0, 72, VoiceKind::Synthesizer.cost().start())];
    let pad = synthesizer()
        .with_voices([
            Some(held(500, 60)),
            Some(held(700, 64)),
            Some(held(500, 67)),
            None,
        ])
        .with_notes(&note);
    for state in [VoiceState::Held, VoiceState::Released] {
        let bass = synthesizer().with_voices([Some(in_state(9000, 36, state)), None, None, None]);
        let tracks = [bass, pad];
        let [bass, pad] = plan(&tracks, just_too_little(&tracks));
        assert_eq!((ended(bass), ended(pad)), (vec![], vec![1]));
    }
}

#[test]
fn a_held_note_is_protected_from_a_younger_release_and_from_a_leaving_voice() {
    let voices = [
        Some(in_state(900, 36, VoiceState::Held)),
        Some(in_state(100, 40, VoiceState::Released)),
        Some(in_state(50, 43, VoiceState::Leaving)),
        None,
    ];
    let one_voice = cycles([
        VoiceKind::Synthesizer.cost().running(),
        RING_DOWN_FIRST,
        RING_DOWN_FURTHER,
    ]);
    let [plan] = plan(&[synthesizer().with_voices(voices)], one_voice);
    assert_eq!(ended(plan), [1, 2]);
}

#[test]
fn each_track_starts_its_last_note_even_without_a_budget() {
    let cost = VoiceKind::Kick.cost().start();
    let hits = [36, 38, 40, 42].map(|note| new_note(0, note, cost));
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES).with_notes(&hits);
    let bass = synthesizer().with_voices([Some(held(9000, 36)), None, None, None]);
    let [kit_plan, bass_plan] = plan(&[kit, bass], NO_CYCLES);
    assert_eq!(skipped(kit_plan), [0, 1, 2]);
    assert_eq!(ended(bass_plan), [0]);

    let enough = cycles([cost, VoiceKind::Synthesizer.cost().running()]);
    let [kit_plan, bass_plan] = plan(&[kit, bass], enough);
    assert_eq!(skipped(kit_plan), [0, 1, 2]);
    assert_eq!(bass_plan, TrackPlan::NOTHING);
}

#[test]
fn a_repeated_hit_counts_only_once_more_in_the_ring_down() {
    let cost = VoiceKind::Snare.cost();
    let snare = Some(VoiceLoad::new(
        4000,
        number(38),
        cost.running(),
        VoiceState::Held,
    ));
    let bass = synthesizer().with_voices([Some(held(9000, 36)), None, None, None]);
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES).with_voices([snare, None, None, None]);
    let budget = cycles([
        cost.start(),
        RING_DOWN_FIRST,
        VoiceKind::Synthesizer.cost().running(),
    ]);
    let same = [new_note(0, 38, cost.start())];
    let plans = plan(&[bass, kit.with_notes(&same)], budget);
    assert_eq!(plans, [TrackPlan::NOTHING; 2]);

    let other = [new_note(0, 40, cost.start())];
    let [bass_plan, kit_plan] = plan(&[bass, kit.with_notes(&other)], budget);
    assert_eq!((ended(bass_plan), ended(kit_plan)), (vec![], vec![0]));
}

#[test]
fn a_new_chop_replaces_the_old_one_without_a_further_cost() {
    let cost = VoiceKind::ReplacingChop.cost();
    let chop = VoiceLoad::new(4000, number(3), cost.running(), VoiceState::Held);
    let note = [new_note(0, 4, cost.start())];
    let sampler = TrackLoad::new(Sharing::Single, NO_CYCLES)
        .with_voices([Some(chop), None, None, None])
        .with_notes(&note);
    assert_eq!(plan(&[sampler], cost.start()), [TrackPlan::NOTHING]);
}

#[test]
fn a_ring_down_that_sounds_makes_the_next_end_cheaper() {
    let running = VoiceKind::Synthesizer.cost().running();
    let voices = [
        Some(held(900, 60)),
        Some(held(500, 64)),
        Some(held(300, 67)),
        None,
    ];
    let track = synthesizer().with_voices(voices);
    let budget = cycles([running, running, RING_DOWN_FIRST.minus(RING_DOWN_LATER)]);
    let [without] = plan(&[track], budget);
    let [with] = plan(&[track.with_ring_down()], budget);
    assert_eq!((ended(without), ended(with)), (vec![0, 1], vec![0]));
}

#[test]
fn an_empty_core_and_too_many_notes_are_fine() {
    assert_eq!(plan(&[], NO_CYCLES), []);
    let cost = VoiceKind::Kick.cost().start();
    let hits = [new_note(0, 36, cost); NOTE_STARTS + 4];
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES).with_notes(&hits);
    let [plan] = plan(&[kit], NO_CYCLES);
    assert_eq!(skipped(plan), (0..NOTE_STARTS - 1).collect::<Vec<_>>());
    assert!(!plan.skips(NOTE_STARTS));
}
