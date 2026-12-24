use vave_engine::{
    overload::{
        Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
        costs::{RING_DOWN_FIRST, RING_DOWN_FURTHER},
        plan,
    },
    voices::{Placement, Previous, Voices},
};
use vave_mod::{VOICES, VoiceIndex};

use super::{new_note, number, skipped};
use crate::{model::note, random::Random};

/// An instrument that knows what each of its voices costs.
struct Instrument {
    voices: Voices,
    costs: [u32; VOICES],
    limit: u8,
    is_kit: bool,
    next_id: u16,
}

impl Instrument {
    fn new(random: &mut Random) -> Self {
        let is_kit = random.below(2) == 0;
        Self {
            voices: Voices::new(),
            costs: [0; VOICES],
            limit: if is_kit { 4 } else { 1 + random.byte_below(4) },
            is_kit,
            next_id: 0,
        }
    }

    /// Starts a note and returns whether a hit gave way to it.
    fn start(&mut self, hit: u8, cost: u32, random: &mut Random) -> bool {
        let loudness: [f32; VOICES] = core::array::from_fn(|_| f32::from(random.byte_below(9)));
        let loudness = |voice: VoiceIndex| loudness[usize::from(voice.number())];
        let event = note(0, self.next_id, hit);
        self.next_id += 1;
        let placement = if self.is_kit {
            self.voices.start_hit(event, self.limit, loudness)
        } else {
            self.voices.start_note(event, self.limit, loudness)
        };
        let Placement::Started { voice, previous } = placement else {
            return false;
        };
        self.costs[usize::from(voice.number())] = cost;
        self.is_kit && previous != Previous::Nothing
    }

    fn loads(&self) -> [Option<VoiceLoad>; VOICES] {
        let mut loads = [None; VOICES];
        for (age, voice) in (1..).zip(self.voices.oldest_first()) {
            let place = usize::from(voice.number());
            let hit = self.voices.number(voice).unwrap();
            let cost = Cycles::new(self.costs[place]);
            loads[place] = Some(VoiceLoad::new(1000 - age, hit, cost, VoiceState::Held));
        }
        loads
    }

    /// Plays what the plan leaves, and returns what the block costs.
    fn play(&mut self, plan: TrackPlan, notes: &[(u8, u32)], random: &mut Random) -> u32 {
        let (mut ended, mut replaced, mut started) = (0_u32, 0, 0);
        for voice in VoiceIndex::all().filter(|voice| plan.ends(*voice)) {
            self.voices.end_voice(voice);
            self.costs[usize::from(voice.number())] = 0;
            ended += 1;
        }
        for (place, (hit, cost)) in notes.iter().enumerate() {
            if !plan.skips(place) {
                replaced += u32::from(self.start(*hit, *cost, random));
                started += 1;
            }
        }
        let ring_downs = if self.is_kit {
            ended + replaced
        } else {
            ended.saturating_sub(started)
        };
        let ends = match ring_downs {
            0 => 0,
            count => RING_DOWN_FIRST.number() + (count - 1) * RING_DOWN_FURTHER.number(),
        };
        self.costs.iter().sum::<u32>() + ends
    }
}

#[test]
fn an_instrument_never_costs_more_than_the_plan_allows() {
    let mut random = Random::new(77);
    let mut checked = 0;
    for _ in 0..40_000 {
        let mut instrument = Instrument::new(&mut random);
        for _ in 0..random.below(6) {
            let (hit, cost) = (36 + random.byte_below(6), 6000 + random.below(30_000));
            instrument.start(hit, cost, &mut random);
            instrument.voices.finish_tick();
        }
        let notes: Vec<(u8, u32)> = (0..random.below(6))
            .map(|_| (36 + random.byte_below(6), 36_000 + random.below(10_000)))
            .collect();
        let new: Vec<NewNote> = notes
            .iter()
            .map(|(hit, cost)| new_note(0, *hit, Cycles::new(*cost)))
            .collect();
        let sharing = if instrument.is_kit {
            Sharing::Hits
        } else {
            Sharing::Voices(instrument.limit)
        };
        let track = TrackLoad::new(sharing, Cycles::ZERO)
            .with_voices(instrument.loads())
            .with_notes(&new);
        let budget = 45_000 + random.below(150_000);
        let [plan] = plan(&[track], Cycles::new(budget));
        if skipped(plan).len() + 1 == notes.len() {
            continue;
        }
        checked += 1;
        let spent = instrument.play(plan, &notes, &mut random);
        assert!(spent <= budget, "{spent} of {budget}: {track:?} {plan:?}");
    }
    assert!(checked > 20_000, "{checked}");
}

#[test]
fn a_hit_number_matters_only_in_a_kit() {
    let cost = Cycles::new(30_000);
    let voice = VoiceLoad::new(100, number(38), cost, VoiceState::Held);
    let note = [new_note(0, 38, cost)];
    let budget = Cycles::new(40_000);
    let count = |sharing| {
        let track = TrackLoad::new(sharing, Cycles::ZERO)
            .with_voices([Some(voice), None, None, None])
            .with_notes(&note);
        let [plan] = plan(&[track], budget);
        VoiceIndex::all().filter(|voice| plan.ends(*voice)).count()
    };
    assert_eq!(count(Sharing::Hits), 0);
    assert_eq!(count(Sharing::Voices(4)), 1);
}
