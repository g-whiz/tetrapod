//! Answers what the interface does with a row of controls.
//!
//! Each line of the standard input holds controls with commas between them, and starts from the
//! demo project on the overview. `EDIT` and `WHITE 1` stand for a press and a release, `+GLO`
//! for a press, `-GLO` for a release, `KNOB 1 -3` for a turn by three detents to the left, and
//! `WAIT` for the time of a press.
//!
//! The answer to a line has the name of the screen, the lights of the buttons, and a number that
//! differs if the picture differs, with a bar between them. A light is off, solid, pulse, or beat.

use core::hash::{Hash, Hasher};
use std::{
    collections::hash_map::DefaultHasher,
    io::{self, Write},
};

use vave_demo::{Breaks, ComputedBreaks, Keeper, KeeperMemory, Memory, RamFlash, Sound};
use vave_mod::Patch;
use vave_seq::{BlockOutput, TRACKS};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Picture, ProjectMemory, Session, Time,
};

const BUTTONS: [(&str, Button); 14] = [
    ("HOME", Button::Home),
    ("EDIT", Button::Edit),
    ("SEQ", Button::Seq),
    ("ENV", Button::Env),
    ("LFO", Button::Lfo),
    ("FX", Button::Fx),
    ("ARP", Button::Arp),
    ("GLO", Button::Glo),
    ("SAVE", Button::Save),
    ("SEL", Button::Sel),
    ("OCT-", Button::OctaveDown),
    ("OCT+", Button::OctaveUp),
    ("PLAY", Button::Play),
    ("REC", Button::Rec),
];

const KNOBS: [(&str, Knob); 7] = [
    ("SELECT", Knob::Select),
    ("PRESETS", Knob::Presets),
    ("ALGORITHM", Knob::Algorithm),
    ("KNOB 1", Knob::One),
    ("KNOB 2", Knob::Two),
    ("KNOB 3", Knob::Three),
    ("KNOB 4", Knob::Four),
];

/// The time of a press, which is long enough to be no tap on a note.
const PRESS_BLOCKS: u32 = 120;
const BLOCK_MICROS: u32 = 2_902;
/// The time in which the lights are watched. It holds two slow pulses.
const WATCH_BLOCKS: u32 = 1_378;
/// The lights are read once in this many blocks.
const READ_BLOCKS: u32 = 8;

#[derive(Clone)]
struct Device {
    interface: Interface,
    session: Session,
    projects: ProjectMemory,
    blocks: u32,
}

impl Device {
    fn now(&self) -> Time {
        Time::from_millis(5_000 + self.blocks * BLOCK_MICROS / 1_000)
    }

    fn event(&mut self, event: Event) {
        let now = self.now();
        self.interface.handle(event, &mut self.session, now);
        self.projects.serve(&mut self.interface, &mut self.session);
    }

    fn play(&mut self, blocks: u32) {
        let patches = [const { Patch::new() }; TRACKS];
        let mut output = BlockOutput::new();
        for _ in 0..blocks {
            self.session.next_block(&patches, &mut output);
            self.blocks += 1;
            let now = self.now();
            self.interface.advance(&mut self.session, now);
        }
    }

    fn follow(&mut self, step: &str) -> Result<(), String> {
        if step == "WAIT" {
            self.play(PRESS_BLOCKS);
        } else if let Some(name) = step.strip_prefix('+') {
            self.event(Event::Press(control(name)?));
            self.play(PRESS_BLOCKS);
        } else if let Some(name) = step.strip_prefix('-') {
            self.event(Event::Release(control(name)?));
        } else if let Some((name, detents)) = step.rsplit_once(' ')
            && let Some((_, knob)) = KNOBS.iter().find(|(known, _)| *known == name)
        {
            let detents = detents
                .parse()
                .map_err(|error| format!("{step}: {error}"))?;
            self.event(Event::Turn(*knob, detents));
        } else {
            let control = control(step)?;
            self.event(Event::Press(control));
            self.play(PRESS_BLOCKS);
            self.event(Event::Release(control));
        }
        Ok(())
    }

    fn lights(&self) -> String {
        let mut device = self.clone();
        let reads = WATCH_BLOCKS / READ_BLOCKS;
        let mut counts = [0; BUTTONS.len()];
        for _ in 0..reads {
            let lights = device.interface.lights(&device.session, device.now());
            for (count, (_, button)) in counts.iter_mut().zip(BUTTONS) {
                *count += u32::from(lights.is_on(Control::Button(button)));
            }
            device.play(READ_BLOCKS);
        }
        let lights = BUTTONS.iter().zip(counts).map(|((name, _), count)| {
            let light = match count * 100 / reads {
                0 => "off",
                100 => "solid",
                65.. => "pulse",
                _ => "beat",
            };
            format!("{name}={light}")
        });
        lights.collect::<Vec<_>>().join(" ")
    }

    fn picture(&mut self) -> u64 {
        let now = self.now();
        while self.interface.prepare(&self.session) {}
        let mut picture = Picture::new();
        let mut hasher = DefaultHasher::new();
        while !picture.draw_next(
            self.interface.shown(&self.session, now),
            |canvas| self.interface.draw(canvas, &self.session, now),
            |region| region.bytes().hash(&mut hasher),
        ) {}
        hasher.finish()
    }
}

fn control(name: &str) -> Result<Control, String> {
    if let Some((_, button)) = BUTTONS.iter().find(|(known, _)| *known == name) {
        return Ok(Control::Button(*button));
    }
    let key = name.split_once(' ').and_then(|(colour, number)| {
        let number = number.parse::<u8>().ok()?.checked_sub(1)?;
        match colour {
            "WHITE" => Key::white(number),
            "BLACK" => Key::black(number),
            _ => None,
        }
    });
    key.map(Control::Key)
        .ok_or_else(|| format!("no such control: {name}"))
}

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let breaks = Box::leak(Box::new(ComputedBreaks::new()));
    let sound = Sound::new(Box::leak(Box::new(Memory::new())), Breaks::Computed(breaks));
    let mut device = Device {
        interface: Interface::new(),
        session: Session::new(),
        projects: ProjectMemory::new(),
        blocks: 0,
    };
    let mut flash = RamFlash::new();
    let mut memory = Box::new(KeeperMemory::new());
    let mut keeper = Keeper::new(&mut flash, &mut memory);
    sound.set_up(&mut device.session, &mut device.interface, &mut keeper)?;
    device
        .projects
        .offer(&mut device.interface, &mut device.session);
    let mut output = io::stdout().lock();
    for line in io::stdin().lines() {
        let line = line?;
        let mut device = device.clone();
        for step in line.split(", ").filter(|step| !step.is_empty()) {
            device.follow(step)?;
        }
        let screen = device.interface.screen();
        writeln!(
            output,
            "{screen:?}|{}|{:x}",
            device.lights(),
            device.picture()
        )?;
    }
    Ok(())
}
