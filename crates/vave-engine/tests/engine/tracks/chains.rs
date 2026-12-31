use vave_dsp::TICK_FRAMES;
use vave_engine::{
    COMPRESSOR, DISTORTION, EQ, FILTER, GATE, KIT, RING_MODULATOR, Recording, SAMPLER, SYNTHESIZER,
    TickBuffer, Track, TrackAudio, TrackReport, channel::Channel, chops::Chops,
    context::TickContext, kit::Kit, sampler::Sampler, slot::InsertSlot, synthesizer::Synthesizer,
};
use vave_mod::{
    Access, Amount, Connection, ConnectionIndex, InsertIndex, Modulator, ModulatorKind,
    ModuleDescriptor, Norm, ParameterIndex, Patch, PatchChange, Place, SlotIndex, Source,
    TrackModulation,
};
use vave_seq::{
    ClipIndex, Command, Event, Launch, NoteEnd, NoteStart, TRACKS, TickIndex, TrackIndex,
};

use crate::{
    random::Random,
    song::{Material, Stage, bits, random_song, track},
};

enum Instrument {
    Sampler(Box<Sampler>),
    Kit(Box<Kit>),
    Synthesizer(Box<Synthesizer>),
}

/// The parts of a track, which the test joins by itself.
struct Parts {
    modulation: Box<TrackModulation>,
    instrument: Instrument,
    slots: Vec<InsertSlot>,
    channel: Channel,
    report: TrackReport,
    /// The first tempo that the test measures, because that of the songs is steady.
    tempo: Option<f32>,
    /// Whether every parameter gets its base value again before each tick, so that nothing
    /// can count as unchanged.
    sets_everything: bool,
}

impl Parts {
    fn new(patch: &Patch, chops: &Chops) -> Self {
        let mut modulation = Box::new(TrackModulation::new());
        modulation.load(patch);
        let kind = patch.module(Place::Instrument).map(ModuleDescriptor::kind);
        let instrument = if kind == Some(SAMPLER.kind()) {
            let mut sampler = Sampler::new(patch);
            *sampler.chops_mut() = chops.clone();
            Instrument::Sampler(Box::new(sampler))
        } else if kind == Some(KIT.kind()) {
            Instrument::Kit(Box::new(Kit::new()))
        } else {
            assert_eq!(kind, Some(SYNTHESIZER.kind()));
            Instrument::Synthesizer(Box::new(Synthesizer::new(patch)))
        };
        Self {
            modulation,
            instrument,
            slots: InsertIndex::all().map(InsertSlot::new).collect(),
            channel: Channel::new(patch),
            report: TrackReport::new(),
            tempo: None,
            sets_everything: false,
        }
    }

    fn start(&mut self, start: NoteStart, recordings: &[Recording<'_>]) {
        let modulation = &mut self.modulation;
        match &mut self.instrument {
            Instrument::Sampler(sampler) => sampler.note_on(start, recordings, modulation),
            Instrument::Kit(kit) => kit.note_on(start, modulation),
            Instrument::Synthesizer(synthesizer) => synthesizer.note_on(start, modulation),
        };
    }

    fn end(&mut self, end: NoteEnd) {
        let modulation = &mut self.modulation;
        match &mut self.instrument {
            Instrument::Sampler(sampler) => sampler.note_off(end, modulation),
            Instrument::Kit(kit) => kit.note_off(end, modulation),
            Instrument::Synthesizer(synthesizer) => synthesizer.note_off(end, modulation),
        }
    }

    fn set_everything(&mut self) {
        let patch = self.modulation.patch().clone();
        for parameter in ParameterIndex::all() {
            if patch.descriptor(parameter).is_some() {
                let change = PatchChange::Base(parameter, patch.base(parameter));
                self.modulation.apply(&change).unwrap();
            }
        }
    }

    fn render(&mut self, stage: &Stage<'_>, number: usize) -> TrackAudio {
        let mut audio = TrackAudio::SILENT;
        let tempo = *self.tempo.get_or_insert_with(|| tempo(stage));
        for (tick, mut audio) in audio.ticks_mut() {
            if stage.events.starts_song(tick) {
                self.modulation.start_song();
            }
            for event in stage.events.events(track(number), tick) {
                match event {
                    Event::NoteStart(start) => self.start(start, stage.recordings()),
                    Event::NoteEnd(end) => self.end(end),
                    Event::Patch(change) => self.modulation.apply(&change).unwrap(),
                    Event::Jump(position) => self.modulation.set_position(position),
                    Event::ClipStart(start) => self.modulation.start_clip(start.origin()),
                    Event::Segment(lane, segment) => self.modulation.set_segment(lane, segment),
                }
            }
            if self.sets_everything {
                self.set_everything();
            }
            self.modulation.tick(stage.events.position(tick));
            let context = TickContext::new(&self.modulation, stage.recordings(), tempo)
                .with_loops(stage.loops());
            let [left, right] = audio.channels();
            render_tick(
                &mut self.instrument,
                &context,
                &mut self.report,
                left,
                right,
            );
            for slot in &mut self.slots {
                slot.process(&context, &mut self.report, left, right);
            }
            self.channel.process(&self.modulation, &mut audio);
            let modulation = &mut self.modulation;
            match &mut self.instrument {
                Instrument::Sampler(sampler) => sampler.finish_tick(modulation),
                Instrument::Kit(kit) => kit.finish_tick(modulation),
                Instrument::Synthesizer(synthesizer) => synthesizer.finish_tick(modulation),
            }
        }
        audio
    }
}

fn render_tick(
    instrument: &mut Instrument,
    context: &TickContext<'_>,
    report: &mut TrackReport,
    left: &mut TickBuffer,
    right: &mut TickBuffer,
) {
    match instrument {
        Instrument::Sampler(sampler) => sampler.render(context, report, left, right),
        Instrument::Kit(kit) => kit.render(context, report, left, right),
        Instrument::Synthesizer(synthesizer) => synthesizer.render(context, report, left, right),
    }
}

/// Returns the tempo of a block whose position moves.
fn tempo(stage: &Stage<'_>) -> f32 {
    let mut ticks = TickIndex::all().map(|tick| stage.events.position(tick).fraction());
    let first = ticks.next().unwrap();
    let last = ticks.last().unwrap();
    let frames = f32::from(128 - TICK_FRAMES);
    #[expect(
        clippy::cast_precision_loss,
        reason = "the engine rounds in the same way"
    )]
    let moved = last.wrapping_sub(first) as f32;
    moved * (1.0 / (4_294_967_296.0 * frames))
}

/// Lets an LFO and the steps restart with a clip, and the random values never.
fn follow_the_clips(stage: &mut Stage<'_>) {
    for track in 0..TRACKS {
        for (slot, number, restart) in [(0, 5, 1), (2, 4, 1), (3, 5, 2)] {
            let slot = Place::Slot(SlotIndex::new(slot).unwrap());
            stage.set(track, slot, number, Norm::for_choice(restart, 3));
        }
    }
}

#[test]
fn a_track_plays_its_parts_in_their_order() {
    let mut material = Material::new();
    let material = material.lend();
    for seed in 1..=6 {
        let mut stage = random_song(&material, seed);
        follow_the_clips(&mut stage);
        let mut tracks = [const { None::<Box<Track>> }; TRACKS].map(|_| Box::new(Track::new()));
        let mut parts: Vec<_> = (0..TRACKS)
            .map(|number| Parts::new(&stage.patches[number], &stage.chops[number]))
            .collect();
        let mut loudest = [0.0_f32; TRACKS];
        for block in 0..1500 {
            if block == 300 {
                let launch = Launch::Start(ClipIndex::new(1).unwrap());
                for track in TrackIndex::all() {
                    stage.sequencer.command(Command::Launch(track, launch));
                }
            }
            if block == 1100 {
                stage.sequencer.command(Command::Start);
            }
            stage.next_block();
            for number in 0..TRACKS {
                tracks[number].render(&stage.input(number));
                let expected = parts[number].render(&stage, number);
                let audio = tracks[number].audio();
                for (sound, expected) in audio.channels().into_iter().zip(expected.channels()) {
                    assert!(
                        bits(sound) == bits(expected),
                        "track {number} in block {block} with the seed {seed}"
                    );
                }
                if block % 50 == 0 {
                    let text = |audio: &TrackAudio| format!("{audio:?}");
                    assert!(text(audio) == text(&expected), "sends of track {number}");
                }
                let peaks = tracks[number].report().peaks();
                loudest[number] = loudest[number].max(peaks[0]).max(peaks[1]);
            }
            stage.finish_block();
        }
        let audible = loudest.iter().filter(|peak| **peak > 0.001);
        assert!(audible.count() > 2, "{loudest:?}");
        let new = format!("{:?}", Track::new());
        for mut track in tracks {
            assert_ne!(format!("{track:?}"), new);
            track.start_anew();
            assert_eq!(format!("{track:?}"), new);
        }
    }
}

/// Returns a random change of the inserts, the channel, or the sound of a patch.
fn random_change(patch: &Patch, random: &mut Random) -> PatchChange {
    let insert = InsertIndex::new(random.byte_below(3)).unwrap();
    let place = [Place::Instrument, Place::Channel, Place::Insert(insert)];
    let place = place[usize::from(random.byte_below(3))];
    if let Place::Insert(_) = place
        && random.below(2) == 0
    {
        let modules = [
            None,
            Some(&FILTER),
            Some(&DISTORTION),
            Some(&EQ),
            Some(&COMPRESSOR),
            Some(&GATE),
            Some(&RING_MODULATOR),
        ];
        return PatchChange::Module(place, modules[usize::from(random.byte_below(7))]);
    }
    let parameters: Vec<_> = patch.parameters(place).collect();
    if parameters.is_empty() {
        return PatchChange::Module(place, Some(&GATE));
    }
    let count = u32::try_from(parameters.len()).unwrap();
    let (_, parameter) = parameters[random.below(count) as usize];
    let value = u16::try_from(random.below(32_769)).unwrap();
    PatchChange::Base(parameter, Norm::saturating(value))
}

#[test]
fn a_track_plays_its_parts_while_its_patch_changes_and_returns() {
    let mut material = Material::new();
    let material = material.lend();
    for seed in 1..=2 {
        let mut stage = random_song(&material, seed);
        let mut random = Random::new(seed ^ 0x0dd5);
        let first: Vec<_> = stage.patches.to_vec();
        let mut tracks = [const { None::<Box<Track>> }; TRACKS].map(|_| Box::new(Track::new()));
        let mut parts: Vec<_> = (0..TRACKS)
            .map(|number| Parts::new(&stage.patches[number], &stage.chops[number]))
            .collect();
        for parts in &mut parts {
            parts.sets_everything = true;
        }
        for block in 0..400 {
            for number in 0..TRACKS {
                if block % 5 != 1 {
                    continue;
                }
                let patch = &stage.patches[number];
                let change = match random_change(patch, &mut random) {
                    PatchChange::Base(parameter, _) if block % 10 == 1 => {
                        PatchChange::Base(parameter, first[number].base(parameter))
                    }
                    change => change,
                };
                stage.change(number, change);
                parts[number].modulation.apply(&change).unwrap();
                if let PatchChange::Module(Place::Insert(insert), _) = change {
                    parts[number].slots[usize::from(insert.number())].renew();
                }
            }
            stage.next_block();
            for number in 0..TRACKS {
                tracks[number].render(&stage.input(number));
                let expected = parts[number].render(&stage, number);
                let sounds = tracks[number].audio().channels().into_iter();
                for (sound, expected) in sounds.zip(expected.channels()) {
                    assert!(
                        bits(sound) == bits(expected),
                        "track {number} in block {block} with the seed {seed}"
                    );
                }
                if block % 5 == 1 {
                    assert_eq!(
                        format!("{:?}", tracks[number].audio()),
                        format!("{expected:?}"),
                        "track {number} in block {block} with the seed {seed}"
                    );
                }
            }
            stage.finish_block();
        }
    }
}

/// Moves up to 8 parameters of an insert with an LFO that takes only a few ticks for a period.
fn shake(stage: &mut Stage<'_>, insert: Place, effect: &'static ModuleDescriptor) {
    stage.change(0, PatchChange::Module(insert, Some(effect)));
    let slot = SlotIndex::new(0).unwrap();
    let lfo = Modulator::new(ModulatorKind::Lfo);
    stage.change(0, PatchChange::Slot(slot, Some(lfo)));
    stage.set(0, Place::Slot(slot), 1, Norm::ONE);
    for place in ConnectionIndex::all() {
        if stage.patches[0].connection(place).is_some() {
            stage.change(0, PatchChange::Connection(place, None));
        }
    }
    let targets: Vec<_> = stage.patches[0]
        .parameters(insert)
        .filter(|(descriptor, _)| descriptor.access() == Access::Modulated)
        .map(|(_, parameter)| parameter)
        .collect();
    assert!(targets.len() > 1, "{targets:?}");
    for (place, target) in ConnectionIndex::all().zip(targets).take(8) {
        let connection = Connection::new(Source::Slot(slot), target, Amount::new(16_000).unwrap());
        stage.change(0, PatchChange::Connection(place, Some(connection)));
    }
}

#[test]
fn every_insert_gets_the_values_of_its_own_tick() {
    let mut material = Material::new();
    let material = material.lend();
    let effects = [
        &FILTER,
        &DISTORTION,
        &EQ,
        &COMPRESSOR,
        &GATE,
        &RING_MODULATOR,
    ];
    let mut wrong = Vec::new();
    for (number, effect) in effects.into_iter().enumerate() {
        for insert in InsertIndex::all() {
            let mut stage = random_song(&material, 3);
            for other in InsertIndex::all() {
                stage.change(0, PatchChange::Module(Place::Insert(other), None));
            }
            shake(&mut stage, Place::Insert(insert), effect);
            let mut track = Box::new(Track::new());
            let mut parts = Parts::new(&stage.patches[0], &stage.chops[0]);
            let is_right = (0..200).all(|_| {
                stage.next_block();
                track.render(&stage.input(0));
                let expected = parts.render(&stage, 0);
                stage.finish_block();
                let sounds = track.audio().channels().into_iter();
                sounds
                    .zip(expected.channels())
                    .all(|(sound, expected)| bits(sound) == bits(expected))
            });
            if !is_right {
                wrong.push((number, insert));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "effects with values of another tick: {wrong:?}"
    );
}
