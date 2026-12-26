//! Writes a picture of each screen as a PNG file into the directory that is the only
//! argument.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use vave_demo::{Memory, Sound};
use vave_mod::Patch;
use vave_seq::{BlockOutput, TRACKS, TrackIndex};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Picture, ProjectMemory, RequestOutcome, Session,
    Time,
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

    fn open(&mut self, clip: Control) {
        self.event(Event::Press(clip));
        self.tap(Control::Button(Button::Edit));
        self.event(Event::Release(clip));
    }

    fn play(&mut self, blocks: u32) {
        let patches = [const { Patch::new() }; TRACKS];
        let mut output = BlockOutput::new();
        for _ in 0..blocks {
            self.session.next_block(&patches, &mut output);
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
    let sound = Sound::new(Box::leak(Box::new(Memory::new())));
    let mut projects = ProjectMemory::new();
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

    device.tap(black(1)?);
    device.event(Event::Turn(Knob::Two, -8));
    device.save("mixer")?;
    device.tap(white(4)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.event(Event::Turn(Knob::Four, 12));
    device.save("mixer-mute")?;
    device.tap(white(4)?);
    for (number, name) in [(2, "effects"), (3, "macros"), (4, "free")] {
        device.tap(black(number)?);
        device.save(name)?;
    }

    device.tap(home);
    device.open(white(0)?);
    device.event(Event::Turn(Knob::Select, 1));
    device.save("steps-drums")?;
    device.event(Event::Press(white(7)?));
    device.save("steps-drums-held")?;
    device.event(Event::Turn(Knob::Presets, 1));
    device.save("steps-drums-held-2")?;
    device.event(Event::Release(white(7)?));
    device.tap(Control::Button(Button::Seq));
    device.save("track-drums")?;
    show_kit(&mut device)?;

    device.tap(home);
    device.open(white(5)?);
    device.save("steps-sampler")?;
    device.tap(Control::Button(Button::Seq));
    device.save("track-sampler")?;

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
    device.tap(Control::Button(Button::Seq));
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
    show_projects(&mut device, &mut projects)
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
    Ok(())
}

fn show_synthesizer(device: &mut Device) -> io::Result<()> {
    device.tap(Control::Button(Button::Edit));
    let next = Control::Button(Button::OctaveUp);
    for number in 1..=8 {
        device.save(&format!("sound-synth-{number}"))?;
        device.tap(next);
    }
    for (page, knob, detents) in [
        (7, Knob::Two, 1),
        (7, Knob::One, 3),
        (8, Knob::One, 50),
        (2, Knob::Two, 24),
        (3, Knob::Four, 15),
        (3, Knob::Four, -30),
        (6, Knob::Two, 12),
        (1, Knob::One, 1),
    ] {
        for _ in 0..8 {
            device.tap(Control::Button(Button::OctaveDown));
        }
        for _ in 1..page {
            device.tap(next);
        }
        device.event(Event::Turn(knob, detents));
        let direction = if detents < 0 { "down" } else { "turned" };
        device.save(&format!("sound-synth-{page}-{direction}"))?;
    }
    device.tap(Control::Button(Button::Home));
    device.event(Event::Turn(Knob::Select, 1));
    device.save("track-synth-turned")
}

fn show_projects(
    device: &mut Device,
    projects: &mut ProjectMemory,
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
    projects.serve(&mut device.interface, &mut device.session);
    device.open(white(4)?);
    for number in [0, 3, 6, 10, 12] {
        device.tap(white(number)?);
    }
    device.tap(home);
    device.tap(home);
    device.event(Event::Turn(Knob::Select, 1));
    device.save("projects-two")?;
    device.tap(confirm);
    device.save("save-question")?;
    device.event(Event::Turn(Knob::Select, 1));
    device.save("save-question-red")?;
    device.tap(home);
    for button in [Button::Play, Button::Save] {
        device.tap(Control::Button(button));
    }
    device
        .interface
        .finish_project_request(&mut device.session, RequestOutcome::Failed);
    device.save("failed-save")?;
    Ok(())
}
