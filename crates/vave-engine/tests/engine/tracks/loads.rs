use vave_dsp::{FadeOut, StereoGain, TICK_FRAMES, drums::metal::Loops};
use vave_engine::{
    CHANNEL, DISTORTION, Engine, FILTER, Fault, KIT, Recording, SAMPLER, SYNTHESIZER, Track,
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Curve, Descriptor, InsertIndex, Interpolation, LaneIndex,
    MACRO_PARAMETERS, Modulator, ModulatorKind, ModuleDescriptor, Norm, ParameterIndex,
    PatchChange, Place, Scope, SlotIndex, Source, Unit,
};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Command, Edit, Event, Frames, LaneSettings, Launch,
    LaunchQuantization, Note, NoteLength, NoteNumber, NoteSource, PhantomStep, Pitch, TRACKS,
    TickIndex,
};

use crate::{
    clicks::{WINDOW, click},
    song::{BLOCK, Material, Stage, bits, track},
};

const TICK: usize = TICK_FRAMES as usize;

/// The blocks in which an old instrument fades out.
const FADE: usize = FadeOut::FRAMES / BLOCK;

const SHAPE: u8 = 0;
const CUTOFF: u8 = 8;
const LEVEL: u8 = 4;
const PAN: u8 = 5;
const SEND: u8 = 6;

type Sound = [Vec<f32>; 2];
type Lent<'a> = (Vec<Recording<'a>>, Loops<'a>);

/// A stage and its first track.
#[derive(Clone)]
struct Player<'a> {
    stage: Stage<'a>,
    track: Box<Track>,
    /// The number of blocks that have been played.
    blocks: usize,
}

impl<'a> Player<'a> {
    fn new(material: &Lent<'a>, instrument: &'static ModuleDescriptor) -> Self {
        let mut stage = Stage::new(material);
        stage.equip(0, instrument);
        stage.load(0);
        Self {
            stage,
            track: Box::new(Track::new()),
            blocks: 0,
        }
    }

    /// Creates a player whose instrument has sounded for some blocks.
    fn sounding(material: &Lent<'a>, instrument: &'static ModuleDescriptor) -> Self {
        let mut player = Self::new(material, instrument);
        player.press(9, 0, if is_melodic(instrument) { 40 } else { 0 });
        assert!(!is_silent(&player.render(9)));
        player
    }

    /// Presses a key so that its note starts at a frame of the next block.
    fn press(&mut self, key: u8, frame: usize, note: u8) {
        let arrival = self.arrival(frame);
        self.stage.press(0, arrival, key, (note, 128));
    }

    fn release(&mut self, key: u8, frame: usize) {
        let arrival = Frames::new(self.arrival(frame).try_into().unwrap());
        let source = NoteSource::Key(key);
        self.stage.sequencer.note_off(source, arrival).unwrap();
    }

    /// Returns when a message arrives whose note starts at a frame of the next block.
    fn arrival(&self, frame: usize) -> usize {
        (self.blocks * BLOCK + frame).saturating_sub(BLOCK)
    }

    fn render(&mut self, blocks: usize) -> Sound {
        let mut sound = [Vec::new(), Vec::new()];
        for _ in 0..blocks {
            self.render_shown(&[]);
            for (sound, channel) in sound.iter_mut().zip(self.track.audio().channels()) {
                sound.extend(channel);
            }
        }
        sound
    }

    /// Plays a block and returns the values of parameters at its end.
    fn render_shown(&mut self, parameters: &[ParameterIndex]) -> Vec<f32> {
        self.stage.next_block();
        self.track
            .render(&self.stage.input(0).with_shown(parameters));
        self.stage.finish_block();
        self.blocks += 1;
        self.track.report().shown().to_vec()
    }

    fn count(&self, fault: Fault) -> u32 {
        self.track.report().count(fault)
    }

    fn change(&mut self, change: PatchChange) {
        self.stage.change(0, change);
    }

    fn set(&mut self, place: Place, number: u8, value: Norm) {
        self.stage.set(0, place, number, value);
    }

    fn parameter(&self, place: Place, number: u8) -> ParameterIndex {
        self.stage.patches[0].parameter(place, number).unwrap()
    }

    fn launch(&mut self, clip: u8) {
        let launch = Launch::Start(ClipIndex::new(clip).unwrap());
        let command = Command::Launch(track(0), launch);
        self.stage.sequencer.command(command);
    }

    fn edit(&mut self, edit: &Edit) {
        self.stage.song.apply(edit).unwrap();
    }

    fn add_lane(
        &mut self,
        lane: u8,
        parameter: ParameterIndex,
        interpolation: Interpolation,
        values: &[(u8, u16)],
    ) {
        let lane = LaneIndex::new(lane).unwrap();
        let settings = LaneSettings::new(parameter, interpolation, PhantomStep::Wrap);
        self.edit(&Edit::Lane(clip(), lane, Some(settings)));
        for (step, value) in values {
            let step = ClipStep::new(*step).unwrap();
            let value = Norm::saturating(*value);
            self.edit(&Edit::Value(clip(), lane, step, Some(value)));
        }
    }
}

fn clip() -> ClipId {
    ClipId::new(track(0), ClipIndex::new(0).unwrap())
}

fn is_melodic(instrument: &ModuleDescriptor) -> bool {
    instrument == &SYNTHESIZER
}

fn is_silent(sound: &Sound) -> bool {
    sound.iter().flatten().all(|sample| *sample == 0.0)
}

fn sound_bits(sound: &Sound) -> Vec<u32> {
    bits(sound.iter().flatten())
}

fn module(place: Place, module: &'static ModuleDescriptor) -> PatchChange {
    PatchChange::Module(place, Some(module))
}

fn insert(number: u8) -> Place {
    Place::Insert(InsertIndex::new(number).unwrap())
}

/// Returns what [`FADE`] blocks of a sound become if they fade out.
fn faded(sound: &Sound) -> Sound {
    sound.each_ref().map(|channel| {
        let mut fade = StereoGain::new(1.0, 1.0).fade_out();
        let (ticks, _) = channel.as_chunks::<TICK>();
        let ticks = ticks.iter().flat_map(|tick| {
            let mut output = [0.0; TICK];
            fade.add(tick, &mut output, &mut [0.0; TICK]);
            output
        });
        ticks.collect()
    })
}

#[test]
fn a_sounding_instrument_fades_out_after_a_load_and_after_a_change_of_its_kind() {
    let mut material = Material::new();
    let material = material.lend();
    let instruments = [&SYNTHESIZER, &KIT, &SAMPLER];
    for old in instruments {
        for new in instruments.map(Some).into_iter().chain([None]) {
            let mut player = Player::new(&material, old);
            let first = if is_melodic(old) { 40 } else { 0 };
            for round in 0..2 {
                for key in 0..4 {
                    player.press(key, 5, first + key + 2 * round);
                }
                assert!(!is_silent(&player.render(4)));
            }
            let goes_on = player.clone().render(FADE);
            player.change(PatchChange::Module(Place::Instrument, new));
            if new == Some(old) {
                player.stage.load(0);
            }
            let sound = player.render(FADE);
            assert!(
                sound == faded(&goes_on),
                "{} to {new:?}",
                old.kind().number()
            );
            assert!(is_silent(&player.render(100)));
            assert_eq!(player.count(Fault::RefusedChange), 0);
        }
    }
}

/// The limit of the lower note is that of the fade for a sine. A saw has harmonics in the
/// measured band, which end with it. At the higher note they add up to 3 dB.
#[test]
fn a_load_and_a_new_instrument_click_no_more_than_the_fade() {
    const HALF: usize = WINDOW / BLOCK / 2;
    let mut material = Material::new();
    let material = material.lend();
    for (note, limit) in [(28, -54.5), (33, -51.7)] {
        for shift in 0..16 {
            let mut player = Player::new(&material, &SYNTHESIZER);
            player.set(Place::Instrument, CUTOFF, Norm::ZERO);
            player.press(0, 0, note);
            player.render(400 + shift);
            let before = player.render(HALF);
            let goes_on = player.clone().render(HALF);
            if shift % 2 == 0 {
                player.stage.load(0);
            } else {
                player.change(module(Place::Instrument, &KIT));
            }
            let ends = player.render(HALF);
            let [goes_on, ends] = [goes_on, ends].map(|after| -> Vec<f64> {
                let samples = before[0].iter().chain(&after[0]);
                samples.map(|sample| f64::from(*sample)).collect()
            });
            let click = click(&goes_on, &ends);
            assert!(click < limit, "note {note}, {shift}: {click:.1} dB");
        }
    }
}

/// Plays notes, whose frames count from the start of a load, and returns the sound of 100
/// blocks from the end of the fade.
///
/// With `waits`, the notes arrive during the fade of the old instrument. Otherwise they
/// arrive after it at a new track, which takes the patch at that time.
fn play_after_the_fade(
    material: &Lent<'_>,
    [old, new]: [&'static ModuleDescriptor; 2],
    notes: &[(usize, u8)],
    waits: bool,
) -> (Vec<u32>, u32) {
    let mut player = Player::sounding(material, old);
    player.stage.equip(0, new);
    player.stage.load(0);
    for block in 0..FADE {
        for (key, (frame, note)) in (0..).zip(notes) {
            if waits && frame / BLOCK == block {
                player.press(key, frame % BLOCK, *note);
            }
        }
        player.render(1);
    }
    if !waits {
        *player.track = Track::new();
        player.stage.load(0);
        for (key, (_, note)) in (0..).zip(notes) {
            player.press(key, 0, *note);
        }
    }
    let first = player.render(1);
    assert!(!is_silent(&first));
    let mut sound = sound_bits(&first);
    sound.extend(sound_bits(&player.render(100)));
    (sound, player.count(Fault::DroppedNote))
}

#[test]
fn notes_that_come_during_a_fade_start_together_after_it() {
    let mut material = Material::new();
    let material = material.lend();
    let chord = [(0, 50), (31, 57), (130, 62), (255, 66)];
    for (instruments, notes) in [
        ([&KIT, &SYNTHESIZER], &chord[..]),
        ([&SYNTHESIZER, &SYNTHESIZER], &[(255, 40)]),
        ([&SYNTHESIZER, &KIT], &[(77, 0), (140, 1), (200, 2)]),
        ([&KIT, &KIT], &[(9, 1), (120, 5)]),
        ([&KIT, &SAMPLER], &[(5, 3)]),
        ([&SAMPLER, &KIT], &[(200, 4)]),
    ] {
        let waiting = play_after_the_fade(&material, instruments, notes, true);
        let expected = play_after_the_fade(&material, instruments, notes, false);
        assert_eq!((waiting.1, expected.1), (0, 0));
        assert!(waiting.0 == expected.0, "{notes:?}");
    }
}

#[test]
fn a_note_that_finds_no_place_to_wait_is_counted() {
    let mut material = Material::new();
    let material = material.lend();
    let kinds = [&KIT, &SYNTHESIZER];
    let notes = [
        (0, 50),
        (31, 57),
        (130, 62),
        (140, 66),
        (230, 70),
        (251, 71),
    ];
    let (all, dropped) = play_after_the_fade(&material, kinds, &notes, true);
    assert_eq!(dropped, 2);
    let (first_ones, _) = play_after_the_fade(&material, kinds, &notes[..4], true);
    assert!(all == first_ones, "the first notes play");
}

#[test]
fn a_note_that_ends_during_the_fade_starts_and_ends_after_it() {
    let mut material = Material::new();
    let material = material.lend();
    for (instrument, note) in [(&KIT, 1), (&SYNTHESIZER, 50)] {
        for ends in [false, true] {
            let mut player = Player::sounding(&material, &KIT);
            player.stage.equip(0, instrument);
            player.stage.load(0);
            player.press(0, 10, note);
            player.render(1);
            if ends {
                player.release(0, 60);
            }
            player.render(1);
            let is_heard = !is_silent(&player.render(2));
            player.render(2000);
            let is_held = !is_silent(&player.render(1));
            assert_eq!(is_held, !ends && is_melodic(instrument));
            assert!(is_heard || is_melodic(instrument));
        }
    }
}

#[test]
fn the_end_of_an_old_note_does_not_end_a_waiting_one() {
    let mut material = Material::new();
    let material = material.lend();
    let play = |ends_old_note: bool| {
        let mut player = Player::sounding(&material, &SYNTHESIZER);
        player.stage.load(0);
        player.press(1, 0, 52);
        if ends_old_note {
            player.release(9, 40);
        }
        player.render(FADE);
        sound_bits(&player.render(200))
    };
    let (one, other) = (play(true), play(false));
    assert!(one == other, "the sounds differ");
}

#[test]
fn a_silent_track_takes_a_patch_at_once() {
    let mut material = Material::new();
    let material = material.lend();
    for (instrument, note) in [(&KIT, 1), (&SYNTHESIZER, 60), (&SAMPLER, 1)] {
        for has_played in [false, true] {
            let mut player = if has_played {
                Player::sounding(&material, &KIT)
            } else {
                Player::new(&material, &KIT)
            };
            while !is_silent(&player.render(1)) {}
            player.stage.equip(0, instrument);
            if instrument == &KIT {
                player.stage.load(0);
            }
            player.press(1, 0, note);
            assert!(!is_silent(&player.render(1)));
        }
    }
}

#[test]
fn a_load_is_pending_until_the_old_instrument_has_faded_out() {
    let mut material = Material::new();
    let material = material.lend();
    let pending = |player: &mut Player<'_>| {
        [(); FADE + 1].map(|()| {
            player.render(1);
            player.track.is_load_pending()
        })
    };
    let mut player = Player::new(&material, &SYNTHESIZER);
    assert_eq!(pending(&mut player), [false; FADE + 1]);

    let sounding = Player::sounding(&material, &SYNTHESIZER);
    assert!(!sounding.track.is_load_pending());
    let mut player = sounding.clone();
    player.stage.load(0);
    assert_eq!(pending(&mut player), [true, true, false]);
    let mut player = sounding;
    player.stage.equip(0, &KIT);
    assert_eq!(pending(&mut player), [true, true, false]);
}

/// Loads all four tracks, of which the first two sound, and returns how many load in
/// each block. `may_load` gets the tracks and says whether the caller asks for the next load.
fn loads_in_each_block(may_load: impl Fn(&[Track; TRACKS]) -> bool) -> Vec<usize> {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    let mut engine = Box::new(Engine::new());
    let tracks = engine.split().0;
    for number in 0..TRACKS {
        stage.equip(number, &SYNTHESIZER);
        stage.load(number);
    }
    let pans: Vec<_> = stage
        .patches
        .iter()
        .map(|patch| patch.parameter(Place::Channel, PAN).unwrap())
        .collect();
    let render = |stage: &mut Stage<'_>, tracks: &mut [Track; TRACKS]| {
        stage.next_block();
        for (number, track) in tracks.iter_mut().enumerate() {
            track.render(&stage.input(number).with_shown(&pans[number..=number]));
        }
        stage.finish_block();
        tracks
            .each_ref()
            .map(|track| track.report().shown()[0].to_bits())
    };
    for number in [0, 1] {
        stage.press(number, 0, 0, (40, 128));
    }
    let mut old = [0; TRACKS];
    for _ in 0..9 {
        old = render(&mut stage, tracks);
    }
    let mut waiting = 0..TRACKS;
    let loads = (0..20).map(|_| {
        if may_load(tracks)
            && let Some(number) = waiting.next()
        {
            stage.load(number);
            stage.set(number, Place::Channel, PAN, Norm::ONE);
        }
        let new = render(&mut stage, tracks);
        let count = new.iter().zip(&old).filter(|(new, old)| new != old).count();
        old = new;
        count
    });
    loads.collect()
}

#[test]
fn only_one_track_loads_in_a_block_if_the_caller_waits_for_pending_loads() {
    let is_calm = |tracks: &[Track; TRACKS]| !tracks.iter().any(Track::is_load_pending);
    let loads = loads_in_each_block(is_calm);
    assert_eq!(loads.iter().sum::<usize>(), TRACKS);
    assert_eq!(loads.iter().max(), Some(&1));

    let loads = loads_in_each_block(|_| true);
    assert_eq!(loads.iter().sum::<usize>(), TRACKS);
    assert_eq!(loads.iter().max(), Some(&2));
}

/// Plays a note over a load and another one during the fade. `change` runs before each block
/// and gets its number, counted from that of the load. Returns the sound from the load on.
fn play_over_a_load(change: impl Fn(usize, &mut Player<'_>)) -> Sound {
    let mut material = Material::new();
    let material = material.lend();
    let mut player = Player::sounding(&material, &SYNTHESIZER);
    player.stage.load(0);
    player.press(1, 9, 52);
    let mut sound = [Vec::new(), Vec::new()];
    for block in 0..60 {
        change(block, &mut player);
        for (sound, block) in sound.iter_mut().zip(player.render(1)) {
            sound.extend(block);
        }
    }
    assert_eq!(player.count(Fault::RefusedChange), 0);
    sound
}

fn turn(player: &mut Player<'_>) {
    player.set(Place::Instrument, CUTOFF, Norm::saturating(9_000));
    player.set(Place::Instrument, SHAPE, Norm::ONE);
}

/// Plays over a load whose patch has the changes of [`turn`] from the start.
fn play_turned() -> Sound {
    play_over_a_load(|block, player| {
        if block == 0 {
            turn(player);
        }
    })
}

#[test]
fn a_knob_turned_during_the_fade_is_heard_after_it() {
    let (plain, expected) = (play_over_a_load(|_, _| {}), play_turned());
    assert_eq!(plain[0][..FADE * BLOCK], expected[0][..FADE * BLOCK]);
    assert_ne!(plain[0][FADE * BLOCK..], expected[0][FADE * BLOCK..]);
    for turned in 1..=FADE {
        for earlier_changes in [0, 40] {
            let sound = play_over_a_load(|block, player| {
                if block == turned {
                    for _ in 0..earlier_changes {
                        player.set(Place::Instrument, CUTOFF, Norm::ONE);
                    }
                    turn(player);
                }
            });
            assert!(sound == expected, "block {turned}");
        }
    }
}

#[test]
fn a_change_that_nobody_names_is_heard_after_the_fade() {
    let expected = play_turned();
    for turned in 1..=FADE {
        let sound = play_over_a_load(|block, player| {
            if block == turned {
                let mut other = player.clone();
                turn(&mut other);
                player.stage.patches = other.stage.patches;
            }
        });
        assert!(sound == expected, "block {turned}");
    }
}

#[test]
fn a_second_load_during_the_fade_brings_its_patch_at_the_same_time() {
    let expected = play_turned();
    for second in 0..=FADE {
        let sound = play_over_a_load(|block, player| {
            if block == second {
                turn(player);
                player.stage.load(0);
            }
        });
        assert!(sound == expected, "block {second}");
    }
}

#[test]
fn an_instrument_that_changes_and_returns_during_the_fade_starts_anew() {
    let mut material = Material::new();
    let material = material.lend();
    let play = |changes: bool| {
        let mut player = Player::sounding(&material, &KIT);
        if changes {
            let patch = player.stage.patches[0].clone();
            player.change(module(Place::Instrument, &SYNTHESIZER));
            player.render(1);
            player.stage.patches[0] = patch;
        } else {
            player.stage.load(0);
            player.render(1);
        }
        player.press(0, 3, 1);
        player.render(FADE - 1);
        sound_bits(&player.render(50))
    };
    let (one, other) = (play(true), play(false));
    assert!(one == other, "the sounds differ");
}

#[test]
fn a_change_of_the_kind_that_the_lent_patch_lacks_is_refused() {
    let mut material = Material::new();
    let material = material.lend();
    let mut player = Player::sounding(&material, &SYNTHESIZER);
    let changes = [module(Place::Instrument, &KIT)];
    player.stage.next_block();
    let input = player.stage.input(0).with_changes(&changes);
    player.track.render(&input);
    assert_eq!(player.count(Fault::RefusedChange), 1);
    assert!(!is_silent(&player.render(FADE + 1)));
}

#[test]
fn an_insert_goes_on_when_the_instrument_stops() {
    let mut material = Material::new();
    let material = material.lend();
    let mut player = Player::new(&material, &SYNTHESIZER);
    player.change(module(insert(0), &FILTER));
    player.set(insert(0), 2, Norm::HALF);
    player.set(insert(0), 3, Norm::ONE);
    player.press(0, 0, 40);
    player.render(20);
    player.stage.load(0);
    player.render(FADE);
    let [tail, _] = player.render(1);
    assert!(tail.iter().any(|sample| sample.abs() > 1e-4));
}

#[test]
fn lanes_go_on_at_the_right_time_after_a_fade() {
    let mut material = Material::new();
    let material = material.lend();
    let play = |loads: bool| {
        let mut player = Player::new(&material, &SYNTHESIZER);
        let cutoff = player.parameter(Place::Instrument, CUTOFF);
        let send = player.parameter(Place::Channel, SEND);
        let line = Interpolation::Linear;
        player.add_lane(0, cutoff, line, &[(0, 0), (4, 32_768), (9, 3_000)]);
        player.add_lane(1, send, line, &[(1, 30_000), (2, 100), (3, 20_000)]);
        player.launch(0);
        player.stage.sequencer.command(Command::Start);
        let mut values = Vec::new();
        for block in 0..600 {
            if loads && block % 50 == 20 {
                player.press(1, 0, 40);
            }
            if loads && block % 50 == 24 {
                player.stage.load(0);
                player.stage.sequencer.resend_lanes(track(0));
            }
            values.push(player.render_shown(&[cutoff, send]));
        }
        values
    };
    let (steady, loaded) = (play(false), play(true));
    let mut largest = [0.0_f32; 2];
    for (block, (steady, loaded)) in steady.iter().zip(&loaded).enumerate() {
        if (24..24 + FADE).contains(&(block % 50)) {
            continue;
        }
        let pairs = steady.iter().zip(loaded).zip(&mut largest);
        for ((steady, loaded), largest) in pairs {
            let error = (steady - loaded).abs();
            assert!(error <= 1e-3 * steady + 1e-4, "{block}: {steady} {loaded}");
            *largest = largest.max(*loaded);
        }
    }
    assert!(largest[0] > 10_000.0 && largest[1] > 0.5, "{largest:?}");
}

#[test]
fn a_clip_that_starts_during_a_fade_takes_no_lane_from_the_old_sound() {
    let mut material = Material::new();
    let material = material.lend();
    let mut player = Player::new(&material, &SYNTHESIZER);
    let pan = player.parameter(Place::Channel, PAN);
    player.set(Place::Channel, PAN, Norm::ZERO);
    player.add_lane(0, pan, Interpolation::Linear, &[(0, 32_768)]);
    let quantization = Command::Quantization(LaunchQuantization::Off);
    player.stage.sequencer.command(quantization);
    player.launch(0);
    player.stage.sequencer.command(Command::Start);
    player.press(9, 0, 40);
    player.render(9);
    assert_eq!(player.render_shown(&[pan]), [1.0]);
    player.stage.load(0);

    let play = |launch: Option<usize>| {
        let mut player = player.clone();
        let mut sound = Vec::new();
        for block in 0..FADE {
            if launch == Some(block) {
                player.launch(1);
            }
            sound.push(sound_bits(&player.render(1)));
            let mut changes = player.stage.events.patch_changes(track(0));
            let has_removal = changes.any(|change| matches!(change, PatchChange::Lane(_, None)));
            assert_eq!(has_removal, launch == Some(block));
        }
        assert!(player.track.is_load_pending());
        sound
    };
    let expected = play(None);
    for block in 0..FADE {
        assert!(play(Some(block)) == expected, "launch in block {block}");
    }
}

#[test]
fn a_clip_that_starts_during_a_fade_sets_the_phase_of_the_modulators() {
    const LOAD: usize = 20;
    let mut material = Material::new();
    let material = material.lend();
    let play = |is_sounding: bool, launch: usize| {
        let mut player = Player::new(&material, &SYNTHESIZER);
        let slot = SlotIndex::new(0).unwrap();
        let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
        player.change(PatchChange::Slot(slot, Some(lfo)));
        let place = Place::Slot(slot);
        let number = |name: &str| {
            let mut parameters = player.stage.patches[0].parameters(place);
            let found = parameters.find(|(descriptor, _)| descriptor.name() == name);
            found.unwrap().0.number()
        };
        let (division, restart) = (number("Division"), number("Restart"));
        player.set(place, division, Norm::for_choice(8, 13));
        player.set(place, restart, Norm::for_choice(1, 3));
        let pan = player.parameter(Place::Channel, PAN);
        let connection = Connection::new(Source::Slot(slot), pan, Amount::new(9_000).unwrap());
        let index = ConnectionIndex::new(0).unwrap();
        player.change(PatchChange::Connection(index, Some(connection)));
        if is_sounding {
            player.press(0, 0, 40);
        }
        for command in [
            Command::Quantization(LaunchQuantization::Off),
            Command::Start,
        ] {
            player.stage.sequencer.command(command);
        }
        let mut values = Vec::new();
        for block in 0..200 {
            if block == launch {
                player.launch(0);
            }
            if block == LOAD {
                player.stage.load(0);
            }
            values.push(player.render_shown(&[pan]));
        }
        values.split_off(LOAD + FADE)
    };
    let expected = play(false, LOAD + 1);
    assert_ne!(expected, play(false, 5), "the clip sets the phase");
    assert_eq!(play(true, LOAD + 1), expected);
}

/// A channel whose level can be far too high, so that a loud sound exceeds the largest number.
static BROKEN: ModuleDescriptor = ModuleDescriptor::declare(CHANNEL.kind(), &BROKEN_PARAMETERS);

static BROKEN_PARAMETERS: [Descriptor; 5] = {
    let [first, second, third, fourth] = MACRO_PARAMETERS;
    let curve = Curve::Linear {
        min: 1.0,
        max: f32::MAX,
    };
    [
        first,
        second,
        third,
        fourth,
        Descriptor::new(4, "Level", Unit::None, curve, Norm::ZERO),
    ]
};

#[test]
fn a_broken_block_ends_the_fade_and_the_waiting_note_starts() {
    let mut material = Material::new();
    let material = material.lend();
    let mut player = Player::new(&material, &SYNTHESIZER);
    let working = player.stage.patches[0].clone();
    player.change(module(Place::Channel, &BROKEN));
    player.change(module(insert(0), &DISTORTION));
    player.set(insert(0), 2, Norm::ONE);
    player.change(module(insert(1), &FILTER));
    player.set(insert(1), 2, Norm::saturating(20_000));
    player.set(insert(1), 3, Norm::ONE);
    let level = player.parameter(Place::Channel, LEVEL);
    let line = Interpolation::Linear;
    player.add_lane(0, level, line, &[(0, 0), (4, 32_768)]);
    player.launch(0);
    player.stage.sequencer.command(Command::Start);
    player.press(0, 0, 40);
    let mut earlier = vec![player.clone()];
    while player.count(Fault::BrokenBlock) == 0 {
        player.render(1);
        earlier.push(player.clone());
        assert!(player.blocks < 1000);
    }
    let broken_block = player.blocks - 1;
    for blocks_before in 0..FADE {
        let mut player = earlier[broken_block - blocks_before].clone();
        player.stage.patches[0] = working.clone();
        player.stage.load(0);
        assert!(blocks_before == 0 || !is_silent(&player.render(blocks_before)));
        player.press(1, 3, 52);
        assert!(is_silent(&player.render(1)));
        assert_eq!(player.count(Fault::BrokenBlock), 1);
        assert!(!is_silent(&player.render(1)));
        assert_eq!(player.count(Fault::BrokenBlock), 1);
    }
}

/// Puts notes on every other step of the clip.
fn fill_clip(player: &mut Player<'_>, first: u8) {
    for step in 0..8 {
        let pitch = Pitch::Note(NoteNumber::new(first + step % 4).unwrap());
        let step = ClipStep::new(2 * step).unwrap();
        let note = Note::new(step, NoteLength::new(300).unwrap(), pitch);
        player.edit(&Edit::Note(clip(), note));
    }
}

#[test]
fn quick_loads_while_a_clip_plays_are_all_fades_and_leave_no_voice() {
    let mut material = Material::new();
    let material = material.lend();
    for (instruments, first) in [
        ([&SYNTHESIZER, &SYNTHESIZER], 40),
        ([&KIT, &KIT], 0),
        ([&SYNTHESIZER, &KIT], 0),
        ([&KIT, &SAMPLER], 0),
    ] {
        for interval in [1, 2, 3, 5, 17] {
            let mut player = Player::new(&material, instruments[0]);
            fill_clip(&mut player, first);
            player.launch(0);
            player.stage.sequencer.command(Command::Start);
            let (mut fades, mut loads) = (0, 0);
            for load in 1..=1200 / interval {
                player.render(interval - 1);
                let mut other = player.clone();
                let mut goes_on = other.render(1);
                let mut ticks =
                    TickIndex::all().flat_map(|tick| other.stage.events.events(track(0), tick));
                let starts_note = ticks.any(|event| matches!(event, Event::NoteStart(_)));
                for side in &mut goes_on {
                    side.extend([0.0; BLOCK]);
                }
                let expected = faded(&goes_on);

                player.stage.equip(0, instruments[load % 2]);
                player.stage.load(0);
                let sound = player.render(1);
                if interval > FADE && !starts_note && !is_silent(&sound) {
                    for (side, expected) in sound.iter().zip(&expected) {
                        assert!(side[..] == expected[..BLOCK], "load {load} clicks");
                    }
                    fades += 1;
                }
                loads += usize::from(!is_silent(&sound));
            }
            assert!(loads > 10, "interval {interval}: {loads} loads in a sound");
            assert!(interval <= FADE || fades > 10, "{fades} fades");
            player.stage.sequencer.command(Command::Stop);
            let blocks = (0..2000).position(|_| is_silent(&player.render(30)));
            assert!(blocks.is_some(), "a voice hangs");
            assert_eq!(player.count(Fault::RefusedChange), 0);
        }
    }
}
