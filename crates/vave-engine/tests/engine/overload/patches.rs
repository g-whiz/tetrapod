use core::iter;

use vave_engine::{
    COMPRESSOR, DISTORTION, EQ, FILTER, GATE, KIT, RING_MODULATOR, SAMPLER, SYNTHESIZER, added_mix,
    chops::{Chop, ChopSettings, ChopSpeed, Chops},
    overload::{
        Cycles,
        costs::{
            CHANNEL, INSERT_MIX, InsertKind, KIT as EMPTY_KIT, KIT_MODULATION,
            PLAIN_KIT_MODULATION, PLAIN_SAMPLER_MODULATION, PLAIN_SYNTHESIZER_MODULATION,
            SAMPLER_MODULATION, SYNTHESIZER_MODULATION, USUAL_DISTORTION, VoiceKind,
        },
        patch_cost,
    },
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, InsertIndex, Lane, LaneIndex, Modulator, ModulatorKind,
    ModuleDescriptor, Norm, Patch, PatchChange, Place, SlotIndex, Source,
};

use super::cycles;

const INSTRUMENT: Place = Place::Instrument;

fn patch(place: Place, module: &'static ModuleDescriptor) -> Patch {
    let mut patch = Patch::new();
    patch
        .apply(&PatchChange::Module(place, Some(module)))
        .unwrap();
    patch
}

fn set(patch: &mut Patch, place: Place, number: u8, value: Norm) {
    let parameter = patch.parameter(place, number).unwrap();
    patch.apply(&PatchChange::Base(parameter, value)).unwrap();
}

/// Lets a modulator move a parameter.
fn connect(patch: &mut Patch, place: Place, number: u8) {
    let slot = SlotIndex::new(0).unwrap();
    let modulator = Modulator::new(ModulatorKind::Lfo);
    patch
        .apply(&PatchChange::Slot(slot, Some(modulator)))
        .unwrap();
    let target = patch.parameter(place, number).unwrap();
    let connection = Connection::new(Source::Slot(slot), target, Amount::ONE);
    let index = patch.vacant_connection().unwrap();
    assert!(ConnectionIndex::all().any(|known| known == index));
    patch
        .apply(&PatchChange::Connection(index, Some(connection)))
        .unwrap();
}

fn cost(patch: &Patch) -> Cycles {
    patch_cost(patch, &Chops::new())
}

fn voices(count: usize, kind: VoiceKind) -> Cycles {
    cycles(iter::repeat_n(kind.cost().running(), count))
}

#[test]
fn a_synthesizer_counts_all_of_its_voices() {
    let usual = |count| {
        let voices = voices(count, VoiceKind::PlainSynthesizer);
        cycles([CHANNEL, PLAIN_SYNTHESIZER_MODULATION, voices])
    };
    let mut patch = patch(INSTRUMENT, &SYNTHESIZER);
    assert_eq!(cost(&patch), usual(4));
    connect(&mut patch, INSTRUMENT, 3);
    connect(&mut patch, INSTRUMENT, 8);
    assert_eq!(cost(&patch), usual(4));
    for (unison, in_poly) in [(1, 4), (2, 4), (3, 3), (4, 4)] {
        set(&mut patch, INSTRUMENT, 21, Norm::for_choice(unison - 1, 4));
        for (mode, count) in [(0, unison.into()), (1, in_poly)] {
            set(&mut patch, INSTRUMENT, 14, Norm::for_choice(mode, 2));
            assert_eq!(cost(&patch), usual(count));
        }
    }
}

#[test]
fn a_synthesizer_with_more_motion_a_steep_filter_or_a_sine_costs_more() {
    let full = cycles([
        CHANNEL,
        SYNTHESIZER_MODULATION,
        voices(4, VoiceKind::Synthesizer),
    ]);
    for entry in [2, 6] {
        let mut patch = patch(INSTRUMENT, &SYNTHESIZER);
        set(&mut patch, INSTRUMENT, 7, Norm::for_choice(entry, 7));
        assert_eq!(cost(&patch), full);
    }
    for number in [0, 2] {
        let mut patch = patch(INSTRUMENT, &SYNTHESIZER);
        set(&mut patch, INSTRUMENT, number, Norm::for_choice(0, 4));
        assert_eq!(cost(&patch), full);
    }
    let still = cost(&patch(INSTRUMENT, &SYNTHESIZER));
    let mut tracked = patch(INSTRUMENT, &SYNTHESIZER);
    set(&mut tracked, INSTRUMENT, 24, Norm::ONE);
    assert_eq!(cost(&tracked), still, "the cutoff moves in both");
    connect(&mut tracked, INSTRUMENT, 24);
    assert_eq!(cost(&tracked), full);
    let mut patch = patch(INSTRUMENT, &SYNTHESIZER);
    connect(&mut patch, INSTRUMENT, 19);
    assert_eq!(cost(&patch), full);
}

#[test]
fn a_lane_moves_a_parameter_like_a_modulator() {
    let mut patch = patch(INSTRUMENT, &SYNTHESIZER);
    let still = cost(&patch);
    let target = patch.parameter(INSTRUMENT, 19).unwrap();
    let lane = PatchChange::Lane(LaneIndex::new(0).unwrap(), Some(Lane::new(target)));
    patch.apply(&lane).unwrap();
    assert!(cost(&patch) > still);
}

#[test]
fn a_sampler_counts_one_chop_of_the_dearest_kind() {
    let mut patch = patch(INSTRUMENT, &SAMPLER);
    let plain = voices(1, VoiceKind::PlainChop);
    let plain = cycles([CHANNEL, PLAIN_SAMPLER_MODULATION, plain]);
    assert_eq!(cost(&patch), plain);
    connect(&mut patch, INSTRUMENT, 0);
    assert_eq!(cost(&patch), plain);
    connect(&mut patch, INSTRUMENT, 1);
    let moving = voices(1, VoiceKind::Chop);
    assert_eq!(cost(&patch), cycles([CHANNEL, SAMPLER_MODULATION, moving]));

    let mut chops = Chops::new();
    let chop = Chop::new(0, 0, 1000).unwrap();
    let stretched = chop.with_settings(chop.settings().with_speed(ChopSpeed::Stretch));
    let last = u8::try_from(Chops::COUNT - 1).unwrap();
    chops.set(last, Some(stretched)).unwrap();
    let voice = voices(1, VoiceKind::StretchedChop);
    let expected = cycles([CHANNEL, SAMPLER_MODULATION, voice]);
    assert_eq!(patch_cost(&patch, &chops), expected);
}

#[test]
fn a_sampler_counts_a_second_chop_if_two_can_sound_at_once() {
    let patch = patch(INSTRUMENT, &SAMPLER);
    let cost = |groups: &[u8]| {
        let mut chops = Chops::new();
        for (number, group) in (0..).zip(groups) {
            let chop = Chop::new(0, 0, 1000).unwrap();
            let settings = chop.settings();
            let settings = settings.with(ChopSettings::CHOKE, Norm::for_choice(*group, 5));
            chops
                .set(number, Some(chop.with_settings(settings)))
                .unwrap();
        }
        patch_cost(&patch, &chops)
    };
    let of = |count| {
        let voices = voices(count, VoiceKind::PlainChop);
        cycles([CHANNEL, PLAIN_SAMPLER_MODULATION, voices])
    };
    for groups in [&[][..], &[0], &[1], &[1, 1, 1], &[4, 4]] {
        assert_eq!(cost(groups), of(1), "{groups:?}");
    }
    for groups in [&[0, 0][..], &[0, 1], &[1, 0], &[1, 1, 2]] {
        assert_eq!(cost(groups), of(2), "{groups:?}");
    }
}

#[test]
fn a_kit_counts_its_four_dearest_hits() {
    let mut patch = patch(INSTRUMENT, &KIT);
    let empty = cycles([CHANNEL, EMPTY_KIT, PLAIN_KIT_MODULATION]);
    assert_eq!(cost(&patch), empty.plus(voices(4, VoiceKind::Tone)));
    let [cymbal, clap, cowbell, snare, bass_drum] = [77, 79, 78, 70, 66];
    for (hit, entry) in (0..).zip([cymbal, clap, cowbell, snare, bass_drum]) {
        set(
            &mut patch,
            INSTRUMENT,
            16 * hit,
            Norm::for_choice(entry, 95),
        );
    }
    let tones = voices(2, VoiceKind::Tone);
    let [cymbal, cowbell] =
        [VoiceKind::PlainCymbal, VoiceKind::Cowbell].map(|kind| kind.cost().running());
    assert_eq!(cost(&patch), cycles([empty, cymbal, cowbell, tones]));

    connect(&mut patch, INSTRUMENT, 3);
    let empty = cycles([CHANNEL, EMPTY_KIT, KIT_MODULATION]);
    let cymbal = VoiceKind::Cymbal.cost().running();
    assert_eq!(cost(&patch), cycles([empty, cymbal, cowbell, tones]));
}

/// The other kinds of hits are too cheap to show in a kit with a cymbal.
#[test]
fn each_sound_of_a_hit_has_its_own_cost() {
    let kit = |entry, moved: Option<u8>| {
        let mut patch = patch(INSTRUMENT, &KIT);
        for hit in 0..8 {
            set(
                &mut patch,
                INSTRUMENT,
                16 * hit,
                Norm::for_choice(entry, 95),
            );
        }
        if let Some(number) = moved {
            connect(&mut patch, INSTRUMENT, number);
        }
        cost(&patch)
    };
    for (entry, kind) in [
        (0, VoiceKind::Tone),
        (1, VoiceKind::Recording),
        (65, VoiceKind::Noise),
        (66, VoiceKind::Kick),
        (70, VoiceKind::PlainSnare),
        (75, VoiceKind::Hat),
        (77, VoiceKind::PlainCymbal),
        (78, VoiceKind::Cowbell),
        (79, VoiceKind::Clap),
        (90, VoiceKind::Noise),
    ] {
        let empty = cycles([CHANNEL, EMPTY_KIT, PLAIN_KIT_MODULATION]);
        assert_eq!(
            kit(entry, None),
            empty.plus(voices(4, kind)),
            "entry {entry}"
        );
    }
    let empty = cycles([CHANNEL, EMPTY_KIT, KIT_MODULATION]);
    for (entry, kind) in [(70, VoiceKind::Snare), (77, VoiceKind::Cymbal)] {
        let moved = empty.plus(voices(4, kind));
        assert_eq!(kit(entry, Some(15)), moved, "the pitch moves every hit");
    }
}

#[test]
fn a_lane_moves_the_switch_and_the_slope_of_an_insert() {
    let place = Place::Insert(InsertIndex::new(0).unwrap());
    let with_lane = |number, is_on: bool| {
        let mut patch = patch(place, &FILTER);
        set(&mut patch, place, 0, Norm::for_choice(u8::from(!is_on), 2));
        let target = patch.parameter(place, number).unwrap();
        let lane = PatchChange::Lane(LaneIndex::new(0).unwrap(), Some(Lane::new(target)));
        patch.apply(&lane).unwrap();
        cost(&patch)
    };
    let steep = InsertKind::SteepFilter.cost();
    assert_eq!(with_lane(4, true), CHANNEL.plus(steep));
    assert_eq!(with_lane(4, false), CHANNEL);
    let usual = InsertKind::Filter.cost();
    assert_eq!(with_lane(0, false), CHANNEL.plus(usual));
}

#[test]
fn each_insert_counts_only_while_it_is_on() {
    for (module, still, moved) in [
        (&FILTER, InsertKind::Filter.cost(), (2, InsertKind::Filter)),
        (
            &DISTORTION,
            USUAL_DISTORTION,
            (3, InsertKind::DistortionWithOptions),
        ),
        (&EQ, InsertKind::EqAtRest.cost(), (4, InsertKind::Eq)),
        (
            &COMPRESSOR,
            InsertKind::Compressor.cost(),
            (2, InsertKind::Compressor),
        ),
        (&GATE, InsertKind::Gate.cost(), (3, InsertKind::Gate)),
        (
            &RING_MODULATOR,
            InsertKind::RingModulator.cost(),
            (1, InsertKind::RingModulator),
        ),
    ] {
        for slot in InsertIndex::all() {
            let place = Place::Insert(slot);
            let mut patch = patch(place, module);
            assert_eq!(cost(&patch), CHANNEL.plus(still));
            set(&mut patch, place, 0, Norm::ONE);
            assert_eq!(cost(&patch), CHANNEL, "the second choice is off");
            set(&mut patch, place, 0, Norm::ZERO);
            if let Some(mix) = added_mix(module.kind()) {
                set(&mut patch, place, mix, Norm::HALF);
                let mixed = cycles([CHANNEL, still, INSERT_MIX]);
                assert_eq!(cost(&patch), mixed);
                set(&mut patch, place, mix, Norm::ONE);
            }
            let (number, kind) = moved;
            connect(&mut patch, place, number);
            assert_eq!(cost(&patch), CHANNEL.plus(kind.cost()));
        }
    }
}

#[test]
fn an_equalizer_with_a_steep_band_costs_more() {
    let place = Place::Insert(InsertIndex::new(0).unwrap());
    for (number, steep) in [(12, [3, 3]), (13, [1, 3]), (14, [1, 3]), (15, [3, 3])] {
        for entry in 0..4 {
            let mut patch = patch(place, &EQ);
            set(&mut patch, place, number, Norm::for_choice(entry, 4));
            let (rests, moves) = if steep.contains(&entry) {
                (InsertKind::SteepEqAtRest, InsertKind::SteepEq)
            } else {
                (InsertKind::EqAtRest, InsertKind::Eq)
            };
            assert_eq!(cost(&patch), CHANNEL.plus(rests.cost()), "{number} {entry}");
            connect(&mut patch, place, 4);
            assert_eq!(cost(&patch), CHANNEL.plus(moves.cost()), "{number} {entry}");
        }
        let mut patch = patch(place, &EQ);
        let target = patch.parameter(place, number).unwrap();
        let lane = PatchChange::Lane(LaneIndex::new(0).unwrap(), Some(Lane::new(target)));
        patch.apply(&lane).unwrap();
        let moves = InsertKind::SteepEq.cost();
        assert_eq!(cost(&patch), CHANNEL.plus(moves), "a lane on {number}");
    }
}

#[test]
fn a_steep_filter_and_a_distortion_with_options_cost_more() {
    let place = Place::Insert(InsertIndex::new(0).unwrap());
    let mut filter = patch(place, &FILTER);
    set(&mut filter, place, 4, Norm::ONE);
    assert_eq!(cost(&filter), CHANNEL.plus(InsertKind::SteepFilter.cost()));
    for (number, value) in [
        (1, Norm::ONE),
        (3, Norm::ZERO),
        (4, Norm::ONE),
        (5, Norm::HALF),
    ] {
        let mut distortion = patch(place, &DISTORTION);
        set(&mut distortion, place, number, value);
        let kind = InsertKind::DistortionWithOptions;
        assert_eq!(cost(&distortion), CHANNEL.plus(kind.cost()));
    }
}
