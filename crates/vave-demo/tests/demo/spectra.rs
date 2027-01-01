//! The spectrum of the page of an equalizer, from the engine to the screen.

use vave_demo::{Frame, Job, Sound};
use vave_engine::{Cores, OneCore};
use vave_seq::{ClipIndex, Command, Launch, TrackIndex};
use vave_ui::{
    Button, Control, Event, Interface, Knob, Session, Time,
    canvas::{Canvas, ROWS, Unpacked, WIDTH},
    fill_with_demo,
};

use crate::{SECOND, Swapped, sound};

/// The frames between two pictures of 40 ms, in whole blocks.
const PICTURE: usize = 14 * 128;
const ALGORITHM_TO_EQ: i8 = 3;

struct Device {
    sound: Sound,
    session: Box<Session>,
    interface: Interface,
    now: u32,
}

impl Device {
    /// Plays a clip of a track and shows its first slot, which gets an equalizer.
    fn new(track: u8) -> Self {
        let sound = sound();
        let mut session = Box::new(Session::new());
        session.set_breaks(sound.breaks());
        fill_with_demo(&mut session).unwrap();
        let launch = Launch::Start(ClipIndex::new(0).unwrap());
        session.command(Command::Launch(TrackIndex::new(track).unwrap(), launch));
        let mut device = Self {
            sound,
            session,
            interface: Interface::new(),
            now: 0,
        };
        device.handle(Event::Turn(Knob::Select, i8::try_from(track).unwrap()));
        device.tap(Button::Fx);
        device.handle(Event::Turn(Knob::Algorithm, ALGORITHM_TO_EQ));
        device
    }

    fn handle(&mut self, event: Event) {
        let now = Time::from_millis(self.now);
        self.interface.handle(event, &mut self.session, now);
    }

    fn tap(&mut self, button: Button) {
        self.handle(Event::Press(Control::Button(button)));
        self.handle(Event::Release(Control::Button(button)));
    }

    /// Plays on for some pictures, and does all steps of the spectrum before each one. Returns
    /// the sound and the number of the steps.
    fn play(&mut self, pictures: usize) -> (Vec<Frame>, usize) {
        self.play_on(&mut OneCore, pictures)
    }

    fn play_on(
        &mut self,
        cores: &mut impl for<'a> Cores<Job<'a>>,
        pictures: usize,
    ) -> (Vec<Frame>, usize) {
        let (mut all, mut steps) = (Vec::new(), 0);
        for _ in 0..pictures {
            let mut frames = vec![[0; 2]; PICTURE];
            self.sound.render_on(cores, &mut self.session, &mut frames);
            all.extend(frames);
            self.now += 40;
            let now = Time::from_millis(self.now);
            self.interface.advance(&mut self.session, now);
            while self.sound.step_spectrum(&mut self.session) {
                steps += 1;
            }
            self.session.sample_values();
        }
        (all, steps)
    }

    fn picture(&self) -> Vec<u16> {
        let (mut display, mut shapes) = (Vec::new(), Unpacked::new());
        for top in (0..240).step_by(ROWS) {
            let mut pixels = [[0; WIDTH]; ROWS];
            let canvas = &mut Canvas::new(&mut pixels, &mut shapes, top);
            let now = Time::from_millis(self.now);
            self.interface.draw(canvas, &self.session, now);
            display.extend(pixels.into_iter().flatten());
        }
        display
    }
}

#[test]
fn the_song_has_the_same_bits_with_the_page_open_and_closed() {
    let sounds = [false, true].map(|is_open| {
        let mut device = Device::new(0);
        if is_open {
            device.tap(Button::Edit);
        }
        device.session.command(Command::Start);
        let (sound, steps) = device.play(2 * SECOND / PICTURE);
        assert_eq!(steps > 0, is_open);
        sound
    });
    assert!(sounds[0].iter().any(|frame| *frame != [0; 2]));
    assert!(sounds[0] == sounds[1], "the page changes the sound");
}

#[test]
fn the_page_shows_what_plays_and_nothing_in_silence_or_once_it_was_closed() {
    let mut device = Device::new(0);
    device.tap(Button::Edit);
    device.play(10);
    let silent = device.picture();
    device.session.command(Command::Start);
    device.play(10);
    assert!(device.picture() != silent, "the drums play");
    device.tap(Button::Home);
    assert_eq!(device.play(1).1, 0);
    device.tap(Button::Edit);
    device.session.command(Command::Stop);
    device
        .interface
        .advance(&mut device.session, Time::from_millis(device.now + 1));
    assert!(device.picture() == silent, "the page has opened anew");
    device.play(100);
    assert!(device.picture() == silent, "the song has stopped");
}

#[test]
fn a_track_that_the_second_processor_has_lost_shows_silence() {
    let mut device = Device::new(3);
    device.tap(Button::Edit);
    device.play(10);
    let silent = device.picture();
    device.session.command(Command::Start);
    device.play(20);
    assert!(device.picture() != silent, "the synthesizer plays");
    device.play_on(&mut Swapped::new(0), 100);
    assert!(device.sound.is_alone());
    assert!(device.picture() == silent, "the synthesizer is lost");
}
