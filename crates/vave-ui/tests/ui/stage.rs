use std::sync::LazyLock;

use vave_engine::{Recording, SampleFormat};
use vave_mod::Patch;
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, ClipId, ClipIndex, Event as Sounding, Note, NoteId, Pitch, TRACKS,
    TickIndex, TrackIndex,
};
use vave_ui::canvas::{Canvas, Pixels, ROWS, Unpacked, WIDTH};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Miniature, Picture, ProjectMemory,
    ProjectRequest, Region, RequestOutcome, Screen, Session, Shown, StoredProject, Time,
};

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

/// The length of the first break. The second one has half of it.
pub(crate) const BREAK_SAMPLES: u32 = 64_640;

static BREAKS: LazyLock<[Recording<'static>; 2]> =
    LazyLock::new(|| [noise(BREAK_SAMPLES), noise(BREAK_SAMPLES / 2)]);

/// Returns two bars of noise that starts loud in every eighth.
fn noise(samples: u32) -> Recording<'static> {
    let mut word = samples;
    let blocks = samples.div_ceil(505);
    let data: Vec<u8> = (0..blocks)
        .flat_map(|block| {
            let step = 76 - u8::try_from(block % (blocks / 16)).unwrap() * 4;
            let small_steps = [0b0110_1101, 0b1101_1011, 0b1011_0110].into_iter().cycle();
            let codes = small_steps.take(189).map(|small| {
                word = word.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (word >> 24) as u8 & small
            });
            [0, 0, step].into_iter().chain(codes).collect::<Vec<_>>()
        })
        .collect();
    Recording::new(SampleFormat::ThreeBit, data.leak(), 22_050.0, samples, 2).unwrap()
}

/// A device with a song, whose display is a buffer.
pub(crate) struct Stage {
    pub(crate) interface: Interface,
    pub(crate) session: Box<Session>,
    pub(crate) now: u32,
    picture: Picture,
    pub(crate) display: Vec<[u8; 2]>,
    pub(crate) patches: [Patch; TRACKS],
    /// The track and the number of each start of a note.
    pub(crate) starts: Vec<(u8, u8)>,
    /// The level of each of these starts.
    pub(crate) levels: Vec<u8>,
    /// The notes that started and did not end.
    sounding: Vec<(NoteId, (u8, u8))>,
    /// What serves the requests for projects, if anything does.
    pub(crate) memory: Option<Box<ProjectMemory>>,
    /// The controls that are down, from the oldest one.
    pub(crate) held: Vec<Control>,
}

impl Stage {
    pub(crate) fn new() -> Self {
        let mut stage = Self::without_breaks();
        stage.session.set_breaks(&*BREAKS);
        stage
    }

    pub(crate) fn without_breaks() -> Self {
        Self {
            interface: Interface::new(),
            session: Box::new(Session::new()),
            now: 5_000,
            picture: Picture::new(),
            display: vec![[0; 2]; 240 * 240],
            patches: [const { Patch::new() }; TRACKS],
            starts: Vec::new(),
            levels: Vec::new(),
            sounding: Vec::new(),
            memory: None,
            held: Vec::new(),
        }
    }

    /// Returns a device in the same state, which goes its own way from now on.
    pub(crate) fn fork(&self) -> Self {
        Self {
            interface: self.interface.clone(),
            session: self.session.clone(),
            now: self.now,
            picture: Picture::new(),
            display: self.display.clone(),
            patches: self.patches.clone(),
            starts: self.starts.clone(),
            levels: self.levels.clone(),
            sounding: self.sounding.clone(),
            memory: self.memory.clone(),
            held: self.held.clone(),
        }
    }

    pub(crate) fn with_demo() -> Self {
        let mut stage = Self::new();
        vave_ui::fill_with_demo(&mut stage.session).unwrap();
        stage
    }

    /// Returns a device with the demo as the first of four projects.
    pub(crate) fn with_projects() -> Self {
        let mut stage = Self::with_demo();
        let mut memory = Box::new(ProjectMemory::new());
        memory.offer(&mut stage.interface, &mut stage.session);
        stage.memory = Some(memory);
        stage
    }

    /// Ends the present request, and reports of its place what fits this outcome.
    pub(crate) fn finish_request(&mut self, outcome: RequestOutcome) {
        let request = self.interface.project_request().unwrap();
        let stored = match (request, outcome) {
            (ProjectRequest::Open(_), _) | (ProjectRequest::Delete(_), RequestOutcome::Done) => {
                StoredProject::Empty
            }
            (ProjectRequest::Save(_) | ProjectRequest::Copy(..) | ProjectRequest::Delete(_), _) => {
                StoredProject::Ready(Miniature::of(self.session.song()))
            }
        };
        self.interface
            .finish_project_request(&mut self.session, outcome, &stored);
    }

    pub(crate) fn forget_picture(&mut self) {
        self.picture.forget();
    }

    pub(crate) fn time(&self) -> Time {
        Time::from_millis(self.now)
    }

    pub(crate) fn event(&mut self, event: Event) {
        match event {
            Event::Press(control) => self.held.push(control),
            Event::Release(control) => self.held.retain(|held| *held != control),
            Event::Turn(..) => {}
        }
        let now = self.time();
        self.interface.handle(event, &mut self.session, now);
        if let Some(memory) = &mut self.memory {
            memory.serve(&mut self.interface, &mut self.session);
        }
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
        self.session.sample_values();
        self.interface.move_water(&self.session, now);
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

    /// Opens the instrument of the selected track.
    pub(crate) fn open_track(&mut self) {
        while self.interface.screen() != Screen::Overview {
            self.tap(button(Button::Home));
        }
        self.tap(button(Button::Edit));
    }

    /// Opens the step editor of a clip.
    pub(crate) fn open(&mut self, on: u8, place: u8) {
        while self.interface.screen() != Screen::Overview {
            self.tap(button(Button::Home));
        }
        self.chord(white(4 * on + place), button(Button::Edit));
    }

    /// Plays blocks for at least this many milliseconds.
    pub(crate) fn play(&mut self, millis: u32) {
        self.play_blocks(millis);
        self.wait(millis);
    }

    /// Plays as [`play`](Self::play) does, but nothing that waits for a time happens.
    pub(crate) fn play_without_advance(&mut self, millis: u32) {
        self.play_blocks(millis);
        self.now += millis;
    }

    fn play_blocks(&mut self, millis: u32) {
        let mut output = BlockOutput::new();
        for _ in 0..(millis * 44_100 / 1_000).div_ceil(BLOCK_FRAMES.into()) {
            self.session.next_block(&self.patches, &mut output);
            self.keep_events(&output);
        }
    }

    fn keep_events(&mut self, output: &BlockOutput) {
        for tick in TickIndex::all() {
            for on in TrackIndex::all() {
                for event in output.events(on, tick) {
                    match event {
                        Sounding::NoteStart(note) => {
                            let start = (on.number(), note.number().number());
                            self.starts.push(start);
                            self.levels.push(note.level().number());
                            self.sounding.push((note.id(), start));
                        }
                        Sounding::NoteEnd(note) => {
                            self.sounding.retain(|(id, _)| *id != note.id());
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Returns the track and the number of each note that sounds.
    pub(crate) fn sounding(&self) -> Vec<(u8, u8)> {
        self.sounding.iter().map(|(_, note)| *note).collect()
    }

    /// Returns the notes that start within `millis`.
    pub(crate) fn starts_within(&mut self, millis: u32) -> Vec<(u8, u8)> {
        self.starts.clear();
        self.play(millis);
        self.starts.clone()
    }

    pub(crate) fn is_lit(&self, control: Control) -> bool {
        let lights = self.interface.lights(&self.session, self.time());
        lights.is_on(control)
    }

    /// Returns the numbers of the lit white keys, and those of the lit black ones.
    pub(crate) fn lit_keys(&self) -> (Vec<u8>, Vec<u8>) {
        let lit = |control: fn(u8) -> Control, count: u8| {
            (0..count)
                .filter(|key| self.is_lit(control(*key)))
                .collect()
        };
        (lit(white, 16), lit(black, 11))
    }

    /// Draws the whole display anew in strips that start at row `first`, from -7 to 0.
    pub(crate) fn drawn_from(&self, first: i16) -> Vec<[u8; 2]> {
        let mut rows = Vec::new();
        let mut shapes = Unpacked::new();
        for top in (first..240).step_by(ROWS) {
            let mut pixels: Pixels = [[0x5a5a; WIDTH]; ROWS];
            let canvas = &mut Canvas::new(&mut pixels, &mut shapes, top);
            self.interface.draw(canvas, &self.session, self.time());
            rows.extend(pixels);
        }
        let above = usize::from(first.unsigned_abs());
        let rows = rows.into_iter().skip(above).take(240);
        rows.flatten().map(u16::to_be_bytes).collect()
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

    pub(crate) fn read_waveforms(&mut self) {
        while self.interface.prepare(&self.session) {}
    }

    /// Finishes the picture that was begun, or draws a whole one, with the decoration.
    /// Returns how many pixels the display was sent.
    pub(crate) fn draw(&mut self) -> usize {
        self.read_waveforms();
        let mut sent = 0;
        loop {
            let (is_complete, pixels) = self.draw_step();
            sent += pixels;
            if is_complete {
                break;
            }
        }
        loop {
            let (is_complete, pixels) = self.decorate_step();
            sent += pixels;
            if is_complete {
                return sent;
            }
        }
    }

    /// Goes one step on in the picture. Returns whether it was the last one, and how many
    /// pixels the display was sent.
    pub(crate) fn draw_step(&mut self) -> (bool, usize) {
        self.step(false)
    }

    /// Goes one step on with the decoration, and returns the same.
    pub(crate) fn decorate_step(&mut self) -> (bool, usize) {
        self.step(true)
    }

    fn step(&mut self, is_decoration: bool) -> (bool, usize) {
        let now = self.time();
        let mut sent = 0;
        let shown = self.interface.shown(&self.session, now);
        let draw = |canvas: &mut Canvas<'_>| self.interface.draw(canvas, &self.session, now);
        let show = |region: Region<'_>| {
            sent = put(&mut self.display, &region);
        };
        let is_complete = if is_decoration {
            self.picture.decorate_next(shown, draw, show)
        } else {
            self.picture.draw_next(shown, draw, show)
        };
        (is_complete, sent)
    }

    /// Draws a round on `display` with a picture that looks for a change in every strip, and
    /// returns how many pixels it sends. `number` differs from call to call.
    pub(crate) fn draw_searched(
        &self,
        picture: &mut Picture,
        display: &mut [[u8; 2]],
        number: u32,
    ) -> usize {
        let now = self.time();
        let mut sent = 0;
        let mut is_complete = false;
        while !is_complete {
            is_complete = picture.draw_next(
                Shown::other(number),
                |canvas| self.interface.draw(canvas, &self.session, now),
                |region| sent += put(display, &region),
            );
        }
        sent
    }
}

/// Shows a region on a display, and returns the number of its pixels.
fn put(display: &mut [[u8; 2]], region: &Region<'_>) -> usize {
    let width = usize::from(region.width());
    let (pixels, []) = region.bytes().as_chunks::<2>() else {
        panic!("a region ends in the middle of a pixel");
    };
    assert_eq!(pixels.len(), width * 8);
    for (row, pixels) in pixels.chunks(width).enumerate() {
        let start = (usize::from(region.y()) + row) * 240 + usize::from(region.x());
        display[start..start + width].copy_from_slice(pixels);
    }
    pixels.len()
}
