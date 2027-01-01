//! Writes a picture of each screen as a PNG file into the directory that is the only
//! argument.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use vave_demo::{Breaks, ComputedBreaks, Keeper, KeeperMemory, Memory, RamFlash, Sound};
use vave_mod::{ModulatorKind, ModulatorPosition, Patch};
use vave_seq::{
    Balance, BlockOutput, Chance, ClipId, ClipIndex, ClipStep, Condition, Edit, Level, Note,
    NoteLength, NoteNumber, PassSet, Pitch, RangeError, RepeatLevel, Repeats, TRACKS, TrackIndex,
};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Miniature, Picture, RequestOutcome, Screen,
    Session, StoredProject, Time,
};

const SIZE: usize = 240;

struct Device {
    interface: Interface,
    session: Session,
    picture: Picture,
    now: u32,
    directory: PathBuf,
}

impl Device {
    fn event(&mut self, event: Event) {
        let now = Time::from_millis(self.now);
        self.interface.handle(event, &mut self.session, now);
    }

    fn tap(&mut self, control: Control) {
        self.event(Event::Press(control));
        self.event(Event::Release(control));
    }

    /// Opens the instrument of the track whose step editor shows.
    fn open_track(&mut self) {
        self.tap(Control::Button(Button::Home));
        self.tap(Control::Button(Button::Edit));
    }

    fn open(&mut self, clip: Control) {
        self.event(Event::Press(clip));
        self.tap(Control::Button(Button::Edit));
        self.event(Event::Release(clip));
    }

    fn play(&mut self, blocks: u32) {
        let patches = [const { Patch::new() }; TRACKS];
        let mut output = BlockOutput::new();
        let time = |blocks: u32| self.now + blocks * 128 / 44;
        for block in 0..blocks {
            self.session.next_block(&patches, &mut output);
            for (track, peak) in TrackIndex::all().zip([0.35, 0.25, 0.0, 0.0]) {
                let is_hit = block % 80 == 40 * u32::from(track.number() % 2);
                let peak = if is_hit { peak } else { 0.0 };
                self.session.set_peak(track, peak);
            }
            if self.interface.screen() == Screen::Overview {
                let now = Time::from_millis(time(block));
                self.interface.advance(&mut self.session, now);
                self.interface.move_water(&self.session, now);
            }
        }
        for (track, peak) in TrackIndex::all().zip([0.7, 0.5, 0.62, 0.3]) {
            self.session.set_peak(track, peak);
        }
        self.now += blocks * 128 / 44;
    }

    fn save(&mut self, name: &str) -> io::Result<()> {
        let now = Time::from_millis(self.now);
        let mut pixels = vec![0; SIZE * SIZE * 3];
        while self.interface.prepare(&self.session) {}
        let mut is_complete = false;
        while !is_complete {
            is_complete = self.picture.draw_next(
                self.interface.shown(&self.session, now),
                |canvas| self.interface.draw(canvas, &self.session, now),
                |region| {
                    let (x, y) = (usize::from(region.x()), usize::from(region.y()));
                    let width = usize::from(region.width());
                    let places =
                        (0..).map(|number| ((y + number / width) * SIZE + x + number % width) * 3);
                    for (pixel, place) in region.bytes().as_chunks().0.iter().zip(places) {
                        let pixel = u16::from_be_bytes(*pixel);
                        let part = |shift: u16, bits: u16| {
                            let highest = (1 << bits) - 1;
                            let value = (pixel >> shift & highest) * 255 / highest;
                            u8::try_from(value).unwrap_or(u8::MAX)
                        };
                        let colour = [part(11, 5), part(5, 6), part(0, 5)];
                        pixels[place..place + 3].copy_from_slice(&colour);
                    }
                },
            );
        }
        self.picture = Picture::new();
        write_png(&self.directory.join(name).with_extension("png"), &pixels)
    }
}

/// Writes a square picture with 8 bits for each of red, green, and blue, without
/// compression.
fn write_png(path: &Path, pixels: &[u8]) -> io::Result<()> {
    let mut data = vec![0x78, 0x01];
    let rows = pixels.chunks(SIZE * 3).enumerate();
    let mut raw = Vec::new();
    for (number, row) in rows {
        let length = u16::try_from(row.len() + 1).map_err(io::Error::other)?;
        data.push(u8::from(number == SIZE - 1));
        data.extend(length.to_le_bytes());
        data.extend((!length).to_le_bytes());
        data.push(0);
        data.extend(row);
        raw.push(0);
        raw.extend(row);
    }
    let (low, high) = raw.iter().fold((1_u32, 0_u32), |(low, high), byte| {
        let low = (low + u32::from(*byte)) % 65_521;
        (low, (high + low) % 65_521)
    });
    data.extend((high << 16 | low).to_be_bytes());

    let size = u32::try_from(SIZE).map_err(io::Error::other)?.to_be_bytes();
    let header = [&size[..], &size, &[8, 2, 0, 0, 0]].concat();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, content) in [(b"IHDR", header), (b"IDAT", data), (b"IEND", Vec::new())] {
        let length = u32::try_from(content.len()).map_err(io::Error::other)?;
        let chunk = [&kind[..], &content].concat();
        file.extend(length.to_be_bytes());
        file.extend(&chunk);
        file.extend(checksum(&chunk).to_be_bytes());
    }
    fs::write(path, file)
}

fn checksum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ ((sum & 1) * 0xedb8_8320)
        })
    })
}

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let directory = env::args_os().nth(1).ok_or("usage: screens DIRECTORY")?;
    fs::create_dir_all(&directory)?;
    let mut device = Device {
        interface: Interface::new(),
        session: Session::new(),
        picture: Picture::new(),
        now: 1_000,
        directory: directory.into(),
    };
    let sound = sound();
    let mut projects = new_projects();
    sound.set_up(&mut device.session, &mut device.interface, &mut projects)?;
    let white = |number| Key::white(number).map(Control::Key).ok_or("no such key");
    let black = |number| Key::black(number).map(Control::Key).ok_or("no such key");
    let home = Control::Button(Button::Home);

    device.tap(black(6)?);
    device.play(340);
    device.event(Event::Turn(Knob::Select, 1));
    device.tap(white(1)?);
    device.now = 2_000;
    device.save("overview")?;
    show_armed_tracks(&mut device)?;

    device.tap(black(1)?);
    device.event(Event::Turn(Knob::Two, -8));
    device.save("mixer")?;
    device.tap(white(4)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.event(Event::Turn(Knob::Four, 12));
    device.save("mixer-mute")?;
    device.tap(white(4)?);
    for (number, name) in [(2, "effects"), (3, "free")] {
        device.tap(black(number)?);
        device.save(name)?;
    }

    show_effects(&mut device)?;

    device.tap(home);
    device.open(white(0)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.save("steps-drums")?;
    device.event(Event::Press(white(7)?));
    device.save("steps-drums-held")?;
    device.event(Event::Turn(Knob::Presets, 1));
    device.save("steps-drums-held-2")?;
    device.event(Event::Release(white(7)?));
    device.open_track();
    device.save("track-drums")?;
    show_kit(&mut device)?;

    device.tap(home);
    show_chop_steps(&mut device)?;

    device.tap(home);
    device.open(white(8)?);
    device.event(Event::Turn(Knob::Select, 7));
    device.save("steps-melody")?;
    device.event(Event::Press(black(1)?));
    device.event(Event::Turn(Knob::Select, 3));
    device.event(Event::Turn(Knob::One, -12));
    device.event(Event::Turn(Knob::Two, 9));
    device.save("steps-melody-held")?;
    device.event(Event::Release(black(1)?));
    device.open_track();
    device.save("track-synth")?;
    device.event(Event::Turn(Knob::Algorithm, 1));
    device.save("engines")?;
    device.event(Event::Turn(Knob::Algorithm, 1));
    device.save("engines-other")?;
    device.tap(home);
    show_synthesizer(&mut device)?;

    device.tap(home);
    device.open(white(7)?);
    for number in 0..16 {
        device.tap(white(number)?);
        device.event(Event::Turn(Knob::Select, 1));
    }
    device.save("chops-all")?;

    device.tap(home);
    device.tap(Control::Button(Button::Edit));
    device.tap(white(5)?);
    device.open(white(2)?);
    device.save("chop")?;
    for number in [9, 12] {
        device.tap(home);
        device.open(white(number)?);
        device.event(Event::Turn(Knob::Presets, 1));
    }
    device.tap(home);
    device.tap(white(5)?);
    device.save("sampler")?;
    device.open(white(12)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.event(Event::Turn(Knob::One, -7));
    device.save("chop-end")?;
    device.tap(home);
    device.open(white(2)?);
    device.event(Event::Turn(Knob::Three, 11));
    device.save("chop-close")?;
    show_chop_pages(&mut device)?;
    show_modulators(&mut device, &sound)?;
    show_projects(&mut device, &mut projects)?;
    show_notes(&mut device)?;
    show_battery(&mut device)
}

/// Shows the pages with the settings of a chop, and the grid with that chop in it.
fn show_chop_pages(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let chop = Key::white(5).ok_or("a white key is missing")?;
    device.tap(Control::Button(Button::Home));
    device.tap(Control::Key(chop));
    device.tap(Control::Button(Button::OctaveUp));
    device.event(Event::Turn(Knob::Two, -3));
    device.event(Event::Turn(Knob::Three, -20));
    device.save("chop-sound")?;
    device.tap(Control::Button(Button::OctaveUp));
    device.event(Event::Turn(Knob::One, 1));
    device.event(Event::Turn(Knob::Three, -20));
    device.save("chop-stretch")?;
    device.event(Event::Turn(Knob::One, 1));
    device.event(Event::Turn(Knob::Four, 12));
    device.save("chop-free")?;
    device.tap(Control::Button(Button::OctaveUp));
    device.save("chop-choke")?;
    device.tap(Control::Button(Button::OctaveUp));
    device.event(Event::Turn(Knob::Two, 60));
    device.save("chop-shot")?;
    device.tap(Control::Button(Button::Home));
    device.save("sampler-fades")?;
    for _ in 0..4 {
        device.tap(Control::Button(Button::OctaveUp));
    }
    device.event(Event::Turn(Knob::One, 1));
    device.event(Event::Turn(Knob::Three, 60));
    device.event(Event::Turn(Knob::Four, 40));
    device.save("chop-envelope")?;
    Ok(())
}

/// Shows an assignment that finds no place, because all connections of the track are in use.
fn show_full_connections(
    device: &mut Device,
    sound: &Sound,
) -> Result<(), Box<dyn core::error::Error>> {
    let [edit, lfo] = [Button::Edit, Button::Lfo].map(Control::Button);
    device.session = Session::new();
    device.interface = Interface::new();
    let mut projects = new_projects();
    sound.set_up(&mut device.session, &mut device.interface, &mut projects)?;
    device.tap(edit);
    for detents in [0, 1] {
        device.event(Event::Press(lfo));
        device.event(Event::Turn(Knob::Algorithm, detents));
        device.event(Event::Release(lfo));
        for hit in 0..8 {
            device.tap(Control::Key(Key::white(hit).ok_or("no such key")?));
            device.event(Event::Press(lfo));
            for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                device.event(Event::Turn(knob, 20));
            }
            if detents == 1 && hit == 7 {
                device.save("assign-full")?;
            }
            device.event(Event::Release(lfo));
        }
    }
    Ok(())
}

/// Shows the assignment of modulators to a synthesizer and to a hit, and the modulators.
fn show_modulators(device: &mut Device, sound: &Sound) -> Result<(), Box<dyn core::error::Error>> {
    show_full_connections(device, sound)?;
    let [edit, lfo] = [Button::Edit, Button::Lfo].map(Control::Button);
    device.session = Session::new();
    device.interface = Interface::new();
    let mut projects = new_projects();
    sound.set_up(&mut device.session, &mut device.interface, &mut projects)?;
    let positions = [
        (ModulatorKind::Lfo, 0, 0.3),
        (ModulatorKind::Envelope, 2, 0.4),
        (ModulatorKind::Steps, 6, 0.5),
        (ModulatorKind::Random, 3, 0.6),
    ];
    let positions =
        positions.map(|(kind, cycle, place)| Some(ModulatorPosition::new(kind, 1, cycle, place)));
    for track in TrackIndex::all() {
        device.session.set_modulator_positions(track, positions);
    }
    device.tap(edit);
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::Two, 25));
    device.save("assign-drums")?;
    device.event(Event::Release(lfo));
    device.save("track-drums-modulated")?;
    device.event(Event::Press(Control::Button(Button::Home)));
    device.now += 400;
    let now = Time::from_millis(device.now);
    device.interface.advance(&mut device.session, now);
    device.event(Event::Release(Control::Button(Button::Home)));
    device.event(Event::Turn(Knob::Select, 2));
    device.tap(edit);
    device.event(Event::Turn(Knob::Select, 2));
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::Three, 20));
    device.event(Event::Turn(Knob::Algorithm, 1));
    device.event(Event::Turn(Knob::One, -40));
    device.event(Event::Release(lfo));
    device.save("track-synth-modulated")?;
    device.tap(edit);
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::Two, 30));
    device.save("assign-synth")?;
    device.event(Event::Release(lfo));
    device.save("filter-modulated")?;
    device.event(Event::Press(lfo));
    device.tap(edit);
    device.event(Event::Release(lfo));
    for detents in [1, 1, 1] {
        device.event(Event::Turn(Knob::Algorithm, detents));
        device.event(Event::Turn(Knob::Select, 1));
    }
    device.event(Event::Turn(Knob::Algorithm, 3));
    device.event(Event::Turn(Knob::Select, -1));
    device.event(Event::Turn(Knob::Algorithm, 1));
    device.save("modulators")?;
    for (name, detents) in [("envelope", -1), ("steps", 1), ("random", 1), ("lfo", -3)] {
        device.event(Event::Turn(Knob::Select, detents));
        device.tap(edit);
        if name == "steps" {
            for step in 0..16 {
                device.tap(Key::white(step).map(Control::Key).ok_or("no such key")?);
                let value = i8::try_from(step * 5 % 16)? * 2 - 15;
                device.event(Event::Turn(Knob::One, value));
            }
        }
        if name == "lfo" {
            device.event(Event::Turn(Knob::One, 1));
            device.event(Event::Turn(Knob::Four, -12));
        }
        device.save(&format!("modulator-{name}"))?;
        device.tap(Control::Button(Button::OctaveUp));
        device.save(&format!("modulator-{name}-2"))?;
        device.tap(edit);
        device.save(&format!("connections-{name}"))?;
        device.tap(Control::Button(Button::Home));
        device.tap(Control::Button(Button::Home));
    }
    show_moved_effects(device)?;
    show_macros(device, sound)
}

/// Shows the assignment of the macros and of the key tracking to a synthesizer, and the overview while
/// this track is armed.
fn show_macros(device: &mut Device, sound: &Sound) -> Result<(), Box<dyn core::error::Error>> {
    let [home, edit, lfo, next, arm] = [
        Button::Home,
        Button::Edit,
        Button::Lfo,
        Button::OctaveUp,
        Button::Rec,
    ]
    .map(Control::Button);
    device.session = Session::new();
    device.interface = Interface::new();
    let mut projects = new_projects();
    sound.set_up(&mut device.session, &mut device.interface, &mut projects)?;
    device.event(Event::Turn(Knob::Select, 2));
    device.tap(edit);
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::Algorithm, 4));
    device.event(Event::Turn(Knob::Three, 60));
    device.event(Event::Turn(Knob::Two, -25));
    device.save("assign-macro")?;
    device.event(Event::Turn(Knob::Algorithm, 1));
    device.event(Event::Turn(Knob::Three, -40));
    device.event(Event::Release(lfo));
    device.tap(edit);
    for detents in [20, -30, 40] {
        device.event(Event::Press(lfo));
        for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
            device.event(Event::Turn(knob, detents));
        }
        device.event(Event::Release(lfo));
        device.tap(next);
    }
    device.tap(home);
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::Algorithm, 9));
    device.event(Event::Turn(Knob::Three, 35));
    device.save("assign-key-tracking")?;
    device.tap(edit);
    device.event(Event::Release(lfo));
    device.save("connections-key-tracking")?;
    device.tap(home);
    device.tap(home);
    device.tap(home);
    device.tap(arm);
    device.tap(Control::Button(Button::Play));
    device.play(340);
    device.save("macros-start")?;
    device.event(Event::Turn(Knob::One, 62));
    device.save("macros-turned")?;
    device.event(Event::Turn(Knob::Two, 25));
    device.save("macros-turned-many")?;
    device.event(Event::Turn(Knob::Three, 100));
    device.play(400);
    device.save("macros")?;
    device.tap(home);
    Ok(())
}

/// Shows the assignment to an equalizer and to the channels in the mixer.
fn show_moved_effects(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let [home, fx, edit, lfo] =
        [Button::Home, Button::Fx, Button::Edit, Button::Lfo].map(Control::Button);
    device.tap(home);
    device.tap(fx);
    device.event(Event::Turn(Knob::Algorithm, 3));
    device.tap(edit);
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::Two, 25));
    device.event(Event::Turn(Knob::Four, -15));
    device.save("assign-eq")?;
    device.event(Event::Release(lfo));
    device.save("eq-modulated")?;
    for _ in 0..3 {
        device.tap(home);
    }
    device.event(Event::Turn(Knob::Select, -1));
    device.tap(edit);
    device.tap(Control::Button(Button::OctaveUp));
    device.event(Event::Press(lfo));
    for (knob, detents) in [(Knob::Two, 10), (Knob::Three, -20), (Knob::Four, 30)] {
        device.event(Event::Turn(knob, detents));
    }
    device.save("assign-chop")?;
    device.event(Event::Release(lfo));
    device.save("chop-modulated")?;
    device.tap(Control::Button(Button::OctaveUp));
    device.event(Event::Turn(Knob::One, 2));
    device.event(Event::Press(lfo));
    for (knob, detents) in [(Knob::Three, 20), (Knob::Four, -10)] {
        device.event(Event::Turn(knob, detents));
    }
    device.save("assign-stretch")?;
    device.event(Event::Release(lfo));
    device.save("stretch-modulated")?;
    device.tap(home);
    device.tap(home);
    device.tap(Key::black(1).map(Control::Key).ok_or("no such key")?);
    for (row, detents) in [(0, -30), (1, 40), (1, 30), (1, 50)] {
        device.event(Event::Turn(Knob::Select, row));
        device.event(Event::Press(lfo));
        for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
            device.event(Event::Turn(knob, detents));
        }
        if row == 0 {
            device.save("assign-mixer")?;
        }
        device.event(Event::Release(lfo));
    }
    device.save("mixer-modulated")?;
    device.tap(home);
    device.event(Event::Turn(Knob::Select, -1));
    device.event(Event::Press(lfo));
    device.tap(edit);
    device.event(Event::Release(lfo));
    device.tap(edit);
    device.tap(edit);
    device.save("connections")?;
    device.event(Event::Turn(Knob::Select, 4));
    device.event(Event::Turn(Knob::One, -100));
    device.save("connection-removed")?;
    for _ in 0..4 {
        device.tap(home);
    }
    Ok(())
}

/// Shows the slots of a synthesizer, the pages of each kind of effect, and the sends. The project
/// has no effects afterwards.
fn show_effects(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let [home, fx, edit, next] =
        [Button::Home, Button::Fx, Button::Edit, Button::OctaveUp].map(Control::Button);
    device.tap(home);
    device.event(Event::Turn(Knob::Select, 1));
    device.tap(fx);
    device.save("inserts-empty")?;
    let kinds = [
        ("filter", 2),
        ("distortion", 2),
        ("eq", 4),
        ("compressor", 2),
        ("gate", 2),
        ("ring", 1),
    ];
    for (name, pages) in kinds {
        device.event(Event::Turn(Knob::Algorithm, 1));
        device.tap(edit);
        device.event(Event::Turn(Knob::Two, -24));
        for page in 1..=pages {
            device.save(&format!("insert-{name}-{page}"))?;
            device.tap(next);
        }
        show_options(device, name)?;
        device.tap(home);
    }
    for (slot, kind) in [(1, 2), (1, 3), (-2, -5)] {
        device.event(Event::Turn(Knob::Select, slot));
        device.event(Event::Turn(Knob::Algorithm, kind));
    }
    device.save("inserts")?;
    device.event(Event::Turn(Knob::One, -40));
    device.event(Event::Turn(Knob::Two, -25));
    device.event(Event::Turn(Knob::Three, -90));
    device.save("inserts-mixed")?;
    device.event(Event::Turn(Knob::Select, 1));
    device.event(Event::Turn(Knob::Four, -1));
    device.save("inserts-off")?;
    let lfo = Control::Button(Button::Lfo);
    device.event(Event::Press(lfo));
    device.event(Event::Turn(Knob::One, 25));
    device.event(Event::Turn(Knob::Three, -30));
    device.save("assign-mix")?;
    device.event(Event::Release(lfo));
    device.save("inserts-modulated")?;
    device.event(Event::Turn(Knob::Four, 1));
    for (slot, kind) in [(-1, 3), (1, 3), (1, 3)] {
        device.event(Event::Turn(Knob::Select, slot));
        device.event(Event::Turn(Knob::Algorithm, kind));
    }
    device.event(Event::Turn(Knob::Three, 60));
    device.save("inserts-others")?;
    device.event(Event::Turn(Knob::Select, -1));
    device.event(Event::Turn(Knob::Algorithm, -6));
    device.save("inserts-one-empty")?;
    device.event(Event::Turn(Knob::Select, -1));
    for slot in [0, 1, 1] {
        device.event(Event::Turn(Knob::Select, slot));
        device.event(Event::Turn(Knob::Algorithm, -6));
    }
    device.tap(home);
    device.tap(home);
    device.event(Event::Turn(Knob::Select, -1));

    device.tap(Key::black(1).map(Control::Key).ok_or("no such key")?);
    device.tap(fx);
    device.save("sends-delay")?;
    device.tap(next);
    device.save("sends-reverb")?;
    device.tap(home);
    Ok(())
}

/// Shows the slopes of the filter, the types of an equalizer, and those of the distortion, which come with a bias at
/// the end.
fn show_options(device: &mut Device, kind: &str) -> io::Result<()> {
    match kind {
        "filter" => {
            device.tap(Control::Button(Button::OctaveDown));
            device.event(Event::Turn(Knob::Three, 30));
            for pass in ["low", "band", "high"] {
                for slope in [6, 12, 24] {
                    let detents = if slope == 6 { -2 } else { 1 };
                    device.event(Event::Turn(Knob::Four, detents));
                    device.save(&format!("insert-filter-{pass}-{slope}"))?;
                }
                device.event(Event::Turn(Knob::One, 1));
            }
        }
        "eq" => {
            for number in 1..=3 {
                for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                    device.event(Event::Turn(knob, 1));
                }
                device.save(&format!("insert-eq-types-{number}"))?;
            }
        }
        "distortion" => {
            device.tap(Control::Button(Button::OctaveDown));
            device.event(Event::Turn(Knob::One, 24));
            for number in 1..=8 {
                device.save(&format!("insert-distortion-type-{number}"))?;
                device.event(Event::Turn(Knob::Select, 1));
            }
            device.event(Event::Turn(Knob::Select, -5));
            device.event(Event::Turn(Knob::Two, 15));
            device.event(Event::Turn(Knob::Four, -20));
            device.save("insert-distortion-mixed")?;
        }
        _ => {}
    }
    Ok(())
}

/// Shows an armed drum kit, an armed synthesizer, and an armed track beside the highlighted
/// one.
fn show_armed_tracks(device: &mut Device) -> io::Result<()> {
    let arm = Control::Button(Button::Rec);
    for (name, detents) in [("drums", -1), ("synth", 2)] {
        device.event(Event::Turn(Knob::Select, detents));
        device.tap(arm);
        device.save(&format!("overview-armed-{name}"))?;
    }
    device.event(Event::Turn(Knob::Select, -1));
    device.save("overview-armed-other")?;
    device.tap(Control::Button(Button::Home));
    Ok(())
}

/// A note as step, row, level, steps, repeats, micro-timing, chance, and pan.
type Sketch = (u8, u8, u8, u16, (u8, RepeatLevel), i8, u8, i8);

const ONCE: (u8, RepeatLevel) = (1, RepeatLevel::Stays);

const HITS: [Sketch; 24] = [
    (0, 0, 128, 1, ONCE, 0, 100, 0),
    (3, 0, 80, 1, ONCE, 48, 100, 0),
    (8, 0, 118, 1, ONCE, 0, 100, 0),
    (11, 0, 96, 1, ONCE, 48, 50, 0),
    (4, 1, 128, 1, ONCE, 0, 100, 0),
    (7, 1, 40, 1, ONCE, 60, 100, 0),
    (9, 1, 34, 1, ONCE, 0, 100, 0),
    (10, 1, 70, 1, ONCE, 0, 50, 0),
    (12, 1, 120, 1, ONCE, 0, 100, 0),
    (13, 1, 120, 3, (6, RepeatLevel::Rises), 0, 50, 0),
    (4, 2, 110, 1, ONCE, -60, 100, 0),
    (12, 2, 110, 1, ONCE, 60, 100, 0),
    (0, 3, 116, 1, ONCE, 0, 100, 0),
    (1, 3, 64, 1, ONCE, 0, 100, 0),
    (2, 3, 64, 1, ONCE, 0, 50, 0),
    (10, 3, 116, 1, (3, RepeatLevel::Falls), 0, 100, 0),
    (14, 3, 100, 2, (4, RepeatLevel::Stays), 0, 100, 0),
    (1, 4, 112, 3, ONCE, 0, 100, 0),
    (7, 4, 56, 2, ONCE, 70, 100, 0),
    (0, 5, 120, 8, ONCE, 0, 100, 0),
    (9, 6, 90, 4, (4, RepeatLevel::Stays), 0, 100, 0),
    (12, 6, 128, 2, (4, RepeatLevel::Falls), 0, 100, 0),
    (13, 7, 50, 1, ONCE, 0, 100, 0),
    (14, 7, 124, 2, (8, RepeatLevel::Falls), 0, 100, 0),
];

const MELODY: [Sketch; 12] = [
    (0, 26, 118, 2, ONCE, 0, 100, 0),
    (3, 26, 50, 1, ONCE, 60, 100, 0),
    (5, 29, 104, 2, ONCE, 70, 100, 0),
    (7, 31, 88, 1, ONCE, 0, 100, -44),
    (8, 33, 124, 4, (8, RepeatLevel::Rises), 0, 100, 0),
    (13, 31, 96, 1, ONCE, 0, 50, 44),
    (14, 29, 112, 2, (4, RepeatLevel::Falls), 0, 100, 0),
    (0, 38, 70, 4, ONCE, -70, 100, -52),
    (5, 36, 78, 3, ONCE, 0, 100, 52),
    (9, 36, 120, 3, (6, RepeatLevel::Falls), 50, 50, 0),
    (12, 38, 100, 1, (2, RepeatLevel::Stays), 0, 100, 0),
    (13, 35, 110, 3, ONCE, -100, 100, 0),
];

/// The clips of the three step editors, each with its name and its track.
const SKETCHES: [(&str, u8, &[Sketch]); 3] = [
    ("drums", 0, &HITS),
    ("chops", 1, &HITS),
    ("melody", 2, &MELODY),
];

fn sketched(sketch: Sketch) -> Result<Note, RangeError> {
    let (step, row, level, steps, (count, course), timing, chance, pan) = sketch;
    let number = Pitch::Note(NoteNumber::new(row)?);
    let note = Note::new(ClipStep::new(step)?, NoteLength::new(steps * 240)?, number);
    Ok(note
        .with_level(Level::new(level)?)
        .with_repeats(Repeats::new(count, course)?)
        .with_micro_timing(timing)
        .with_chance(Chance::new(chance)?)
        .with_pan(Balance::new(pan)?))
}

/// Fills the first clip of a track, whose notes take the conditions in turn, and shows the
/// overview.
fn fill(
    device: &mut Device,
    track: u8,
    notes: &[Sketch],
    conditions: &[Condition],
) -> Result<(), Box<dyn core::error::Error>> {
    let clip = ClipId::new(TrackIndex::new(track)?, ClipIndex::new(0)?);
    for (&sketch, &condition) in notes.iter().zip(conditions.iter().cycle()) {
        let note = sketched(sketch)?.with_condition(condition);
        device.session.edit(&Edit::Note(clip, note))?;
    }
    device.tap(Control::Button(Button::Home));
    device.tap(Control::Button(Button::Home));
    Ok(())
}

/// Shows rolls, levels, shifts, and chances in the three step editors, and then conditions.
fn show_notes(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    device.session = Session::new();
    device.interface = Interface::new();
    for (name, track, notes) in SKETCHES {
        fill(device, track, notes, &[Condition::Always])?;
        let name = &format!("notes-{name}");
        if track == 2 {
            device.tap(Key::white(6).map(Control::Key).ok_or("no such key")?);
            device.save("overview-empty")?;
        }
        let key = Key::white(4 * track)
            .map(Control::Key)
            .ok_or("no such key")?;
        device.open(key);
        let selected = if track == 2 { 4 } else { 1 };
        device.event(Event::Turn(Knob::Select, selected));
        device.save(name)?;
        let key = if track == 2 { 2 } else { 13 };
        if track == 2 {
            device.event(Event::Turn(Knob::Select, 5));
        }
        let key = Key::white(key).map(Control::Key).ok_or("no such key")?;
        device.event(Event::Press(key));
        device.event(Event::Turn(Knob::Three, -12));
        device.save(&format!("{name}-held-sound"))?;
        device.event(Event::Turn(Knob::Three, 12));
        for (knob, detents) in [(Knob::Presets, 1), (Knob::One, 12), (Knob::Four, -2)] {
            device.event(Event::Turn(knob, detents));
        }
        device.save(&format!("{name}-held"))?;
        device.tap(Control::Button(Button::Edit));
        device.save(&format!("{name}-page-2"))?;
        device.tap(Control::Button(Button::OctaveDown));
        for (knob, detents) in [(Knob::Two, -5), (Knob::Three, 4), (Knob::Four, -5)] {
            device.event(Event::Turn(knob, detents));
        }
        device.save(&format!("{name}-page-1"))?;
        device.tap(Control::Button(Button::Home));
        device.event(Event::Release(key));
        if track == 2 {
            continue;
        }
        device.event(Event::Turn(Knob::Select, 4 - selected));
        let key = Key::white(7).map(Control::Key).ok_or("no such key")?;
        device.event(Event::Press(key));
        device.event(Event::Turn(Knob::Presets, 1));
        device.event(Event::Turn(Knob::One, -30));
        device.save(&format!("{name}-early"))?;
        device.tap(Control::Button(Button::Edit));
        device.event(Event::Turn(Knob::Two, 3));
        device.event(Event::Turn(Knob::Four, 1));
        device.save(&format!("{name}-early-page-2"))?;
        device.tap(Control::Button(Button::Home));
        device.event(Event::Release(key));
    }
    show_passes(device)
}

fn sound() -> Sound {
    let breaks = Box::leak(Box::new(ComputedBreaks::new()));
    Sound::new(Box::leak(Box::new(Memory::new())), Breaks::Computed(breaks))
}

/// Shows notes that do not play in every pass in the three step editors, among some that do.
fn show_passes(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    const ALWAYS: Condition = Condition::Always;
    let set = |bits| PassSet::new(bits).map(Condition::Passes);
    let conditions = [
        set(0b0001)?,
        ALWAYS,
        set(0b1000)?,
        set(0b0101)?,
        ALWAYS,
        set(0b1110)?,
        set(0b0011)?,
        set(0b0000)?,
        Condition::Fill,
    ];
    let white = |number| Key::white(number).map(Control::Key).ok_or("no such key");
    device.session = Session::new();
    device.interface = Interface::new();
    for (name, track, notes) in SKETCHES {
        fill(device, track, notes, &conditions)?;
        let name = &format!("passes-{name}");
        device.tap(white(4 * track)?);
        device.play(900);
        device.open(white(4 * track)?);
        let (selected, key) = if track == 2 { (4, 2) } else { (1, 4) };
        device.event(Event::Turn(Knob::Select, selected));
        device.save(name)?;
        device.event(Event::Press(white(key)?));
        device.event(Event::Turn(Knob::Presets, 1));
        device.event(Event::Turn(Knob::Three, -8));
        device.event(Event::Turn(Knob::Presets, 1));
        for knob in [Knob::One, Knob::Three] {
            device.event(Event::Turn(knob, -1));
        }
        device.save(&format!("{name}-held"))?;
        device.tap(Control::Button(Button::Edit));
        device.save(&format!("{name}-page-3"))?;
        device.tap(Control::Button(Button::OctaveDown));
        device.save(&format!("{name}-page-2"))?;
        device.tap(Control::Button(Button::Home));
        device.event(Event::Release(white(key)?));
    }
    Ok(())
}

/// Shows each state of the battery on its page, and on the overview and the list of projects.
fn show_battery(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let sound = sound();
    for (name, count, is_host_connected) in [
        ("unknown", None, false),
        ("three", Some(620), false),
        ("two", Some(575), false),
        ("one", Some(545), false),
        ("empty", Some(515), false),
        ("three-host", Some(620), true),
        ("one-host", Some(545), true),
    ] {
        device.session = Session::new();
        device.interface = Interface::new();
        let mut projects = new_projects();
        sound.set_up(&mut device.session, &mut device.interface, &mut projects)?;
        device.interface.set_battery(count, is_host_connected);
        for _ in 0..5 {
            device.play(35);
        }
        device.save(&format!("battery-overview-{name}"))?;
        device.event(Event::Press(Control::Button(Button::Glo)));
        device.tap(Control::Button(Button::Edit));
        device.event(Event::Release(Control::Button(Button::Glo)));
        device.save(&format!("battery-page-{name}"))?;
        device.tap(Control::Button(Button::Home));
        device.tap(Control::Button(Button::Home));
        device.save(&format!("battery-projects-{name}"))?;
    }
    show_settings(device)
}

/// Shows the settings of the project with values of different widths.
fn show_settings(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let sound = sound();
    for (name, turns) in [
        ("start", [0; 4]),
        ("bayati", [18, 2, 14, 6]),
        ("minor", [-30, 9, 2, 57]),
        ("pentatonic", [-100, 6, 10, 127]),
    ] {
        device.session = Session::new();
        device.interface = Interface::new();
        sound.set_up(
            &mut device.session,
            &mut device.interface,
            &mut new_projects(),
        )?;
        device.interface.set_battery(Some(620), false);
        for _ in 0..5 {
            device.play(35);
        }
        device.tap(Control::Button(Button::Edit));
        device.event(Event::Press(Control::Button(Button::Glo)));
        device.tap(Control::Button(Button::Edit));
        device.event(Event::Release(Control::Button(Button::Glo)));
        for (knob, detents) in [Knob::One, Knob::Two, Knob::Three, Knob::Four]
            .into_iter()
            .zip(turns)
        {
            device.event(Event::Turn(knob, detents));
        }
        device.save(&format!("settings-{name}"))?;
    }
    show_recording(device)
}

/// Shows the settings of a recording at first, and with each of them changed.
fn show_recording(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    device.tap(Control::Button(Button::Home));
    device.event(Event::Press(Control::Button(Button::Glo)));
    device.tap(Control::Button(Button::Rec));
    device.event(Event::Release(Control::Button(Button::Glo)));
    device.save("recording-start")?;
    for (knob, detents) in [(Knob::One, 1), (Knob::Two, -1), (Knob::Three, 1)] {
        device.event(Event::Turn(knob, detents));
    }
    device.save("recording-changed")?;
    show_take(device)
}

/// Shows the count-in, and the sign of a note that finds no place on a full step.
fn show_take(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let clip = ClipId::new(TrackIndex::new(0)?, ClipIndex::new(0)?);
    device.session.edit(&Edit::Clear(clip))?;
    for step in 0..16 {
        for number in 100..108 {
            let pitch = Pitch::Note(NoteNumber::new(number)?);
            let note = Note::new(ClipStep::new(step)?, NoteLength::new(10)?, pitch);
            device.session.edit(&Edit::Note(clip, note))?;
        }
    }
    device.event(Event::Turn(Knob::Two, 1));
    device.tap(Control::Button(Button::Home));
    device.tap(Control::Button(Button::Rec));
    device.tap(Control::Button(Button::Play));
    device.play(20);
    device.save("recording-count-in")?;
    device.play(1_600);
    device.tap(Control::Key(Key::white(0).ok_or("no such key")?));
    device.play(300);
    let now = Time::from_millis(device.now);
    device.interface.advance(&mut device.session, now);
    device.save("recording-full")?;
    Ok(())
}

/// Shows both halves of the 16 chops in the step editor of the sampler, and its grid.
fn show_chop_steps(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let white = |number| Key::white(number).map(Control::Key).ok_or("no such key");
    let black = |number| Key::black(number).map(Control::Key).ok_or("no such key");
    device.open(white(5)?);
    device.save("steps-sampler")?;
    device.tap(black(9)?);
    device.save("steps-sampler-second")?;
    device.tap(black(8)?);
    device.open_track();
    device.save("track-sampler")?;
    Ok(())
}

/// Shows the page of the voices with each mode and each number of voices of a note, and its card.
fn show_voices(device: &mut Device) -> io::Result<()> {
    let [edit, next, back] =
        [Button::Edit, Button::OctaveUp, Button::OctaveDown].map(Control::Button);
    for _ in 0..5 {
        device.tap(next);
    }
    device.event(Event::Turn(Knob::Two, -3));
    for (mode, detents) in [("mono", -1), ("poly", 1)] {
        device.event(Event::Turn(Knob::One, detents));
        for unison in 1..=4 {
            device.save(&format!("sound-synth-{mode}-{unison}"))?;
            device.event(Event::Turn(Knob::Two, 1));
        }
        device.event(Event::Turn(Knob::Two, -4));
    }
    device.event(Event::Turn(Knob::Two, 1));
    device.tap(Control::Button(Button::Home));
    device.save("track-synth-poly-2")?;
    device.tap(edit);
    for _ in 0..7 {
        device.tap(back);
    }
    Ok(())
}

/// Shows the kit, and each page of one hit of each kind.
fn show_kit(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let edit = Control::Button(Button::Edit);
    let home = Control::Button(Button::Home);
    let hits = [
        ("kick", 0, 4),
        ("snare", 1, 4),
        ("clap", 2, 3),
        ("hat", 3, 2),
        ("cymbal", 5, 3),
        ("bell", 7, 3),
    ];
    for (name, hit, pages) in hits {
        let key = Key::white(hit).map(Control::Key).ok_or("no such key")?;
        device.tap(key);
        if hit == 3 {
            device.event(Event::Turn(Knob::Two, 20));
            device.save("track-drums-hat")?;
        }
        device.tap(edit);
        for page in 1..=pages {
            device.save(&format!("sound-{name}-{page}"))?;
            device.tap(Control::Button(Button::OctaveUp));
        }
        device.tap(home);
    }
    show_choices(device)
}

/// Shows hits of every type and engine, and the pages of the engines without a machine. The kit
/// is as before afterwards.
fn show_choices(device: &mut Device) -> Result<(), Box<dyn core::error::Error>> {
    let [edit, home, global, next, back] = [
        Button::Edit,
        Button::Home,
        Button::Glo,
        Button::OctaveUp,
        Button::OctaveDown,
    ]
    .map(Control::Button);
    let choices = [(0, 0, 2), (1, 6, 2), (2, 6, 2), (3, 0, 1), (4, 0, 2)];
    for (hit, kind, engine) in choices {
        let key = Key::white(hit).map(Control::Key).ok_or("no such key")?;
        device.tap(key);
        device.event(Event::Turn(Knob::Presets, kind));
        device.event(Event::Turn(Knob::Algorithm, engine));
    }
    device.save("track-drums-choices")?;
    for (name, hit, pages) in [("fm", 0, 4), ("noise", 4, 2)] {
        let key = Key::white(hit).map(Control::Key).ok_or("no such key")?;
        device.tap(key);
        device.tap(edit);
        for page in 1..=pages {
            device.save(&format!("sound-{name}-{page}"))?;
            device.tap(next);
        }
        device.tap(home);
    }
    device.event(Event::Press(global));
    for _ in 0..2 * choices.len() {
        device.tap(back);
    }
    device.event(Event::Release(global));
    Ok(())
}

fn show_synthesizer(device: &mut Device) -> io::Result<()> {
    device.tap(Control::Button(Button::Edit));
    let next = Control::Button(Button::OctaveUp);
    for number in 1..=7 {
        device.save(&format!("sound-synth-{number}"))?;
        device.tap(next);
    }
    for (page, knob, detents) in [
        (6, Knob::Two, 3),
        (7, Knob::One, 50),
        (7, Knob::Four, 1),
        (2, Knob::Two, 24),
        (4, Knob::One, 4),
        (5, Knob::Two, 12),
        (1, Knob::One, 1),
    ] {
        for _ in 0..7 {
            device.tap(Control::Button(Button::OctaveDown));
        }
        for _ in 1..page {
            device.tap(next);
        }
        device.event(Event::Turn(knob, detents));
        device.save(&format!("sound-synth-{page}-turned"))?;
    }
    show_voices(device)?;
    for _ in 0..3 {
        device.tap(next);
    }
    device.event(Event::Turn(Knob::Three, 12));
    device.event(Event::Turn(Knob::One, -6));
    for name in [
        "low-6", "low-12", "low-24", "band", "high-6", "high-12", "high-24",
    ] {
        device.save(&format!("sound-synth-filter-{name}"))?;
        device.event(Event::Turn(Knob::One, 1));
    }
    device.tap(Control::Button(Button::Home));
    device.event(Event::Turn(Knob::Select, 1));
    device.save("track-synth-turned")
}

type Projects = Keeper<'static, &'static mut RamFlash>;

/// Returns four empty places, whose memory stays until the program ends.
fn new_projects() -> Projects {
    let memory = Box::leak(Box::new(KeeperMemory::new()));
    Keeper::new(Box::leak(Box::new(RamFlash::new())), memory)
}

fn show_projects(
    device: &mut Device,
    projects: &mut Projects,
) -> Result<(), Box<dyn core::error::Error>> {
    let white = |number| Key::white(number).map(Control::Key).ok_or("no such key");
    let home = Control::Button(Button::Home);
    let confirm = Control::Button(Button::Sel);
    for _ in 0..3 {
        device.tap(home);
    }
    device.event(Event::Turn(Knob::Select, 1));
    device.save("projects-one")?;
    device.tap(confirm);
    projects.serve(&mut device.interface, &mut device.session, |_, _| ());
    device.open(white(4)?);
    for number in [0, 3, 6, 10, 12] {
        device.tap(white(number)?);
    }
    device.tap(home);
    device.tap(home);
    device.event(Event::Turn(Knob::Select, 1));
    device.save("projects-two")?;
    device.event(Event::Turn(Knob::Select, -2));
    device.tap(Control::Button(Button::Edit));
    device.save("project-actions")?;
    device.event(Event::Turn(Knob::Select, 1));
    device.save("project-actions-delete")?;
    device.tap(confirm);
    device.save("delete-question")?;
    device.tap(home);
    device.tap(home);
    device.event(Event::Turn(Knob::Select, 2));
    device.tap(confirm);
    device.save("save-question")?;
    device.event(Event::Turn(Knob::Select, 1));
    device.save("save-question-red")?;
    device.tap(home);
    for button in [Button::Play, Button::Save] {
        device.tap(Control::Button(button));
    }
    device.play(300);
    device.save("save-under-way")?;
    device.interface.finish_project_request(
        &mut device.session,
        RequestOutcome::Failed,
        &StoredProject::Empty,
    );
    device.save("failed-save")?;
    let older = StoredProject::Older(Miniature::of(device.session.song()));
    let ready = StoredProject::Ready(Miniature::of(device.session.song()));
    device
        .interface
        .offer_projects(&[ready, older, StoredProject::Unreadable, ready], None);
    device.play(1_100);
    device.save("projects-older")?;
    device
        .interface
        .offer_projects(&[StoredProject::Unreadable; 4], None);
    device.play(1_100);
    device.save("projects-unreadable")?;
    device.tap(Control::Button(Button::Edit));
    device.save("project-actions-no-copy")?;
    Ok(())
}
