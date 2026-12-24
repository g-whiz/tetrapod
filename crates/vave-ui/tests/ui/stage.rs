use vave_mod::Patch;
use vave_seq::{BLOCK_FRAMES, BlockOutput, ClipId, ClipIndex, Note, Pitch, TRACKS, TrackIndex};
use vave_ui::{Button, Control, Event, Interface, Key, Knob, Picture, Session, Time};

/// The step, the length in sixteenths of a step, the number, and the level of a note.
pub(crate) type Seen = (u8, u16, u8, u8);

pub(crate) fn track(number: u8) -> TrackIndex {
    TrackIndex::new(number).unwrap()
}

pub(crate) fn clip(on: u8, place: u8) -> ClipId {
    ClipId::new(track(on), ClipIndex::new(place).unwrap())
}

pub(crate) fn white(number: u8) -> Control {
    Control::Key(Key::white(number).unwrap())
}

pub(crate) fn black(number: u8) -> Control {
    Control::Key(Key::black(number).unwrap())
}

pub(crate) fn button(button: Button) -> Control {
    Control::Button(button)
}

/// A device with a song, whose display is a buffer.
pub(crate) struct Stage {
    pub(crate) interface: Interface,
    pub(crate) session: Session,
    pub(crate) now: u32,
    picture: Picture,
    pub(crate) display: Vec<[u8; 2]>,
    patches: [Patch; TRACKS],
}

impl Stage {
    pub(crate) fn new() -> Self {
        Self {
            interface: Interface::new(),
            session: Session::new(),
            now: 5_000,
            picture: Picture::new(),
            display: vec![[0; 2]; 240 * 240],
            patches: [const { Patch::new() }; TRACKS],
        }
    }

    pub(crate) fn with_demo() -> Self {
        let mut stage = Self::new();
        vave_ui::fill_with_demo(&mut stage.session).unwrap();
        stage
    }

    pub(crate) fn time(&self) -> Time {
        Time::from_millis(self.now)
    }

    pub(crate) fn event(&mut self, event: Event) {
        let now = self.time();
        self.interface.handle(event, &mut self.session, now);
    }

    pub(crate) fn press(&mut self, control: Control) {
        self.event(Event::Press(control));
    }

    pub(crate) fn release(&mut self, control: Control) {
        self.event(Event::Release(control));
    }

    pub(crate) fn turn(&mut self, knob: Knob, detents: i8) {
        self.event(Event::Turn(knob, detents));
    }

    pub(crate) fn wait(&mut self, millis: u32) {
        self.now += millis;
        let now = self.time();
        self.interface.advance(&mut self.session, now);
    }

    /// Presses a control for 50 ms.
    pub(crate) fn tap(&mut self, control: Control) {
        self.press(control);
        self.wait(50);
        self.release(control);
    }

    /// Presses a second control while the first one is down.
    pub(crate) fn chord(&mut self, held: Control, control: Control) {
        self.press(held);
        self.tap(control);
        self.release(held);
    }

    /// Opens the step editor of a clip from the overview.
    pub(crate) fn open(&mut self, on: u8, place: u8) {
        self.chord(white(4 * on + place), button(Button::Edit));
    }

    /// Plays blocks for at least this many milliseconds.
    pub(crate) fn play(&mut self, millis: u32) {
        let mut output = BlockOutput::new();
        for _ in 0..(millis * 44_100 / 1_000).div_ceil(BLOCK_FRAMES.into()) {
            self.session.next_block(&self.patches, &mut output);
        }
        self.wait(millis);
    }

    pub(crate) fn raw_notes(&self, on: u8, place: u8) -> Vec<Note> {
        self.session.song().clip(clip(on, place)).notes().collect()
    }

    pub(crate) fn notes(&self, on: u8, place: u8) -> Vec<Seen> {
        let mut notes: Vec<Seen> = self
            .raw_notes(on, place)
            .into_iter()
            .map(|note| {
                let Pitch::Note(number) = note.pitch() else {
                    panic!("the interface enters no degrees");
                };
                let sixteenths = note.length().number() / 15;
                let step = note.step().number();
                (step, sixteenths, number.number(), note.level().number())
            })
            .collect();
        notes.sort_unstable();
        notes
    }

    /// Draws the whole display and returns how many pixels it was sent.
    pub(crate) fn draw(&mut self) -> usize {
        let now = self.time();
        let mut sent = 0;
        for _ in 0..Picture::STRIPS {
            self.picture.draw_next(
                |canvas| self.interface.draw(canvas, &self.session, now),
                |region| {
                    let width = usize::from(region.width());
                    let (pixels, []) = region.bytes().as_chunks::<2>() else {
                        panic!("a region ends in the middle of a pixel");
                    };
                    assert_eq!(pixels.len(), width * 8);
                    for (row, pixels) in pixels.chunks(width).enumerate() {
                        let start = (usize::from(region.y()) + row) * 240 + usize::from(region.x());
                        self.display[start..start + width].copy_from_slice(pixels);
                    }
                    sent += pixels.len();
                },
            );
        }
        sent
    }
}
