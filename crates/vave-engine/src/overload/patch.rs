use vave_dsp::{drums::metal, filter::Response};
use vave_mod::{
    Connection, ConnectionIndex, Curve, Descriptor, InsertIndex, Lane, LaneIndex, ModuleDescriptor,
    ModuleKind, Norm, Patch, Place, VOICES,
};

use super::{
    Cycles,
    costs::{self, InsertKind, VoiceKind},
};
use crate::{
    COMPRESSOR, DISTORTION, EQ, FILTER, GATE, KIT, RING_MODULATOR, SAMPLER, SAMPLER_LEVEL,
    SAMPLER_PAN, SYNTHESIZER, added_mix,
    chops::Chops,
    insert::{ON, is_steep},
    kit::{has_noise, number as hit_number},
    synthesizer::number as synthesizer_number,
    tables::{inserts, kit, models::Model},
};

/// Returns what a track with `patch` costs in a block in which all of its voices sound and none
/// starts, by the table of [`costs`].
///
/// `chops` belongs to a sampler, which counts one chop, or two at their dearest if two can sound at
/// once. A kit counts its 4 dearest hits. A patch counts as a usual one
/// only if nothing else moves than what [`VoiceKind`] names for it. The result says how the tracks
/// compare and is no limit: ring-downs, tails, and new notes come on top.
///
/// The function has a bounded cost and is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::{KIT, chops::Chops, overload::{costs, patch_cost}};
/// use vave_mod::{Patch, PatchChange, Place};
///
/// let mut patch = Patch::new();
/// assert_eq!(patch_cost(&patch, &Chops::new()), costs::CHANNEL);
/// patch.apply(&PatchChange::Module(Place::Instrument, Some(&KIT)))?;
/// assert!(patch_cost(&patch, &Chops::new()) > costs::CHANNEL.plus(costs::KIT));
/// # Ok::<(), vave_mod::PatchError>(())
/// ```
#[must_use]
pub fn patch_cost(patch: &Patch, chops: &Chops) -> Cycles {
    let reader = Reader(patch);
    let kind = patch.module(Place::Instrument).map(ModuleDescriptor::kind);
    let instrument = if kind == Some(KIT.kind()) {
        reader.kit()
    } else if kind == Some(SAMPLER.kind()) {
        reader.sampler(chops)
    } else if kind == Some(SYNTHESIZER.kind()) {
        reader.synthesizer()
    } else {
        Cycles::ZERO
    };
    let inserts = InsertIndex::all().map(|slot| reader.insert(Place::Insert(slot)));
    inserts.fold(costs::CHANNEL.plus(instrument), Cycles::plus)
}

/// The voices that a kit and a synthesizer have at most.
#[expect(clippy::cast_possible_truncation, reason = "a track has 4 voices")]
const ALL_VOICES: u8 = VOICES as u8;
#[expect(clippy::cast_possible_truncation, reason = "a kit has 8 hits")]
const HITS: u8 = kit::HITS as u8;
/// The distance between the numbers of the same parameter of two hits.
const HIT_STEP: u8 = 16;
/// The number of the pitch that moves every hit.
const KIT_PITCH: u8 = 15;
/// What moves in a hit of a usual patch.
const PLAIN_HIT: [u8; 2] = [hit_number::SAMPLE_PITCH, hit_number::DECAY];

/// Reads what the costs of a track depend on.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a Patch);

impl Reader<'_> {
    /// Returns whether a connection or a lane moves a parameter of the module in `place` whose
    /// number `is_meant`.
    fn moves(self, place: Place, is_meant: impl Fn(u8) -> bool) -> bool {
        let connections = ConnectionIndex::all().filter_map(|index| self.0.connection(index));
        let lanes = LaneIndex::all().filter_map(|index| self.0.lane(index));
        let targets = connections.map(Connection::target);
        targets
            .chain(lanes.map(Lane::parameter))
            .filter(|target| place.contains(*target))
            .filter_map(|target| self.0.descriptor(target))
            .any(|descriptor| is_meant(descriptor.number()))
    }

    fn base(self, place: Place, number: u8) -> Norm {
        let parameter = self.0.parameter(place, number);
        parameter.map_or(Norm::ZERO, |parameter| self.0.base(parameter))
    }

    /// Returns the entry of a list that the user has chosen.
    fn choice(self, place: Place, number: u8) -> u8 {
        let parameter = self.0.parameter(place, number);
        let descriptor = parameter.and_then(|parameter| self.0.descriptor(parameter));
        let Some(Curve::Choices(names)) = descriptor.map(Descriptor::curve) else {
            return 0;
        };
        let count = u8::try_from(names.len()).unwrap_or(u8::MAX);
        self.base(place, number).choice(count)
    }

    fn synthesizer(self) -> Cycles {
        const PLAIN: [u8; 3] = [
            synthesizer_number::WIDTHS[0],
            synthesizer_number::WIDTHS[1],
            synthesizer_number::CUTOFF,
        ];
        let place = Place::Instrument;
        let filter = synthesizer_number::FILTER;
        let response = Response::ALL.get(usize::from(self.choice(place, filter)));
        let is_steep = matches!(response, Some(Response::Low24 | Response::High24));
        let has_sine = synthesizer_number::SHAPES
            .iter()
            .any(|number| self.choice(place, *number) == 0);
        let is_plain =
            !is_steep && !has_sine && !self.moves(place, |number| !PLAIN.contains(&number));
        let (kind, modulation) = if is_plain {
            (
                VoiceKind::PlainSynthesizer,
                costs::PLAIN_SYNTHESIZER_MODULATION,
            )
        } else {
            (VoiceKind::Synthesizer, costs::SYNTHESIZER_MODULATION)
        };
        let counts = [synthesizer_number::MODE, synthesizer_number::UNISON];
        let unison = self.choice(place, synthesizer_number::UNISON) + 1;
        let voices = if self.moves(place, |number| counts.contains(&number)) {
            ALL_VOICES
        } else if self.choice(place, synthesizer_number::MODE) == 0 {
            unison
        } else {
            ALL_VOICES.checked_div(unison).unwrap_or(0) * unison
        };
        modulation.plus(kind.cost().running().times(voices))
    }

    fn sampler(self, chops: &Chops) -> Cycles {
        const PLAIN: [u8; 2] = [SAMPLER_LEVEL, SAMPLER_PAN];
        let is_plain = !self.moves(Place::Instrument, |number| !PLAIN.contains(&number));
        let (kind, modulation) = if is_plain {
            (VoiceKind::PlainChop, costs::PLAIN_SAMPLER_MODULATION)
        } else {
            (VoiceKind::Chop, costs::SAMPLER_MODULATION)
        };
        let kind = if chops.has_stretched() {
            VoiceKind::StretchedChop
        } else {
            kind
        };
        let voices = if chops.can_overlap() { 2 } else { 1 };
        modulation.plus(kind.cost().running().times(voices))
    }

    fn kit(self) -> Cycles {
        let is_plain = !self.moves(Place::Instrument, |number| {
            !PLAIN_HIT.contains(&(number % HIT_STEP)) || number / HIT_STEP >= HITS
        });
        let modulation = if is_plain {
            costs::PLAIN_KIT_MODULATION
        } else {
            costs::KIT_MODULATION
        };
        let mut dearest = [Cycles::ZERO; ALL_VOICES as usize];
        for hit in 0..HITS {
            let mut cost = self.hit(hit).cost().running();
            for place in &mut dearest {
                if cost > *place {
                    cost = core::mem::replace(place, cost);
                }
            }
        }
        let empty = costs::KIT.plus(modulation);
        dearest.into_iter().fold(empty, Cycles::plus)
    }

    fn hit(self, hit: u8) -> VoiceKind {
        let first = HIT_STEP * hit;
        let entry = self.choice(Place::Instrument, first + hit_number::SAMPLE);
        let is_plain = !self.moves(Place::Instrument, |number| {
            number == KIT_PITCH
                || number / HIT_STEP == hit && !PLAIN_HIT.contains(&(number % HIT_STEP))
        });
        match Model::of(entry) {
            Some(Model::Kick(_)) => VoiceKind::Kick,
            Some(Model::Snare(_)) if is_plain => VoiceKind::PlainSnare,
            Some(Model::Snare(_)) => VoiceKind::Snare,
            Some(Model::Metal(metal::Kind::Cymbal)) if is_plain => VoiceKind::PlainCymbal,
            Some(Model::Metal(metal::Kind::Cymbal)) => VoiceKind::Cymbal,
            Some(Model::Metal(metal::Kind::Cowbell)) => VoiceKind::Cowbell,
            Some(Model::Metal(_)) => VoiceKind::Hat,
            Some(Model::Clap(_)) => VoiceKind::Clap,
            Some(Model::Parts) => VoiceKind::Noise,
            None if has_noise(entry) => VoiceKind::Noise,
            None if entry == 0 => VoiceKind::Tone,
            None => VoiceKind::Recording,
        }
    }

    fn insert(self, place: Place) -> Cycles {
        let kind = self.0.module(place).map(ModuleDescriptor::kind);
        let Some(kind) = kind else {
            return Cycles::ZERO;
        };
        if self.choice(place, ON) != 0 && !self.moves(place, |number| number == ON) {
            return Cycles::ZERO;
        }
        let cost = if kind == DISTORTION.kind() && !self.has_distortion_options(place) {
            costs::USUAL_DISTORTION
        } else {
            self.insert_kind(place, kind)
                .map_or(Cycles::ZERO, InsertKind::cost)
        };
        let is_mixed = added_mix(kind).is_some_and(|mix| {
            self.base(place, mix) != Norm::ONE || self.moves(place, |number| number == mix)
        });
        if is_mixed {
            cost.plus(costs::INSERT_MIX)
        } else {
            cost
        }
    }

    fn insert_kind(self, place: Place, kind: ModuleKind) -> Option<InsertKind> {
        if kind == FILTER.kind() {
            let is_steep = self.choice(place, inserts::SLOPE) == inserts::STEEP
                || self.moves(place, |number| number == inserts::SLOPE);
            Some(if is_steep {
                InsertKind::SteepFilter
            } else {
                InsertKind::Filter
            })
        } else if kind == DISTORTION.kind() {
            Some(InsertKind::DistortionWithOptions)
        } else if kind == EQ.kind() {
            let is_moving = self.moves(place, |number| {
                number != ON && Some(number) != added_mix(kind)
            });
            let types = inserts::EQ_TYPES;
            let is_steep = is_steep(types.map(|number| self.choice(place, number)))
                || self.moves(place, |number| types.contains(&number));
            Some(match (is_steep, is_moving) {
                (false, false) => InsertKind::EqAtRest,
                (false, true) => InsertKind::Eq,
                (true, false) => InsertKind::SteepEqAtRest,
                (true, true) => InsertKind::SteepEq,
            })
        } else if kind == COMPRESSOR.kind() {
            Some(InsertKind::Compressor)
        } else if kind == GATE.kind() {
            Some(InsertKind::Gate)
        } else {
            (kind == RING_MODULATOR.kind()).then_some(InsertKind::RingModulator)
        }
    }

    fn has_distortion_options(self, place: Place) -> bool {
        let options = inserts::DISTORTION_OPTIONS;
        let parameters = self.0.parameters(place);
        let has_other_value = parameters
            .filter(|(descriptor, _)| options.contains(&descriptor.number()))
            .any(|(descriptor, parameter)| {
                let is_type = matches!(descriptor.curve(), Curve::Choices(_));
                let base = self.0.base(parameter);
                if is_type {
                    self.choice(place, descriptor.number()) != 0
                } else {
                    base != descriptor.default_value()
                }
            });
        has_other_value || self.moves(place, |number| options.contains(&number))
    }
}
