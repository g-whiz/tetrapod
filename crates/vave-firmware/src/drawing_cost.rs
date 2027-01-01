//! Draws each screen of the interface while the demo plays, for the emulator only.
//!
//! The lines in the log tell the host where each step of a picture begins and ends,
//! so that it can add up the cycles between them.

#![cfg_attr(target_os = "none", no_std, no_main, feature(asm_experimental_arch))]

mod emulator_log;
mod stop;

/// This image never sets up the panel, so it has no lights for [`stop`] to switch off.
mod panel_lines {
    pub(crate) const fn blank() {}
}

#[cfg(target_os = "none")]
#[path = "no_recovery.rs"]
mod recovery;
#[expect(dead_code, reason = "this image keeps no projects")]
mod zeros;

use core::{array, hint::black_box};

use fm1::{Board, entry};
use static_cell::{ConstStaticCell, StaticCell};
use vave_demo::{Breaks, ComputedBreaks, Frame, Memory, Sound, SpectrumMemory};
use vave_kernels::drawing_log::{DRAWN, END, PART, PICTURE, SCREEN, START, TILE};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Chance, ClipId, ClipIndex, ClipSettings, ClipStep, Condition, Edit,
    Note, NoteLength, NoteNumber, PassSet, Pitch, RepeatLevel, Repeats, StepCount, StepLength,
    TrackIndex,
};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Miniature, Picture, ProjectNumber, Region,
    Session, StoredProject, Time,
    canvas::{Canvas, TILE_WIDTH},
};

use crate::emulator_log::write_line;

entry!(run);

const FRAMES: usize = 256;
/// The pictures of a screen after the first one, which shows everything anew.
const LATER_PICTURES: u32 = 3;
/// The blocks between two pictures, which last 46 ms.
const BLOCKS_BETWEEN: u32 = 8;
/// The blocks that show how fast a value moves.
const FAST_BLOCKS: u32 = 90;
/// The blocks of two bars at 165 BPM, after which a launched scene plays.
const BLOCKS_OF_LAUNCH: u32 = 502;

/// Whether the image was built to draw every scene and sound. Otherwise it leaves out those whose
/// steps never need the most time.
const DRAWS_ALL: bool = option_env!("VAVE_EVERY_DRAWING").is_some();
/// The black keys of the scenes and their names.
const SCENES: [(u8, &str); 4] = [
    (6, "scene 1"),
    (7, "scene 2"),
    (8, "scene 3"),
    (9, "scene 4"),
];
/// The place of the scene whose steps need the most time.
const SLOWEST_SCENE: usize = 1;
/// The white key of the first clip of each track, and the names of its editor, of the pages
/// of its notes, and of a look at its lights.
const EDITORS: [(u8, [&str; 8]); 4] = [
    (
        0,
        [
            "drum steps",
            "drum steps, step held",
            "drum steps, large view",
            "drum steps, passes",
            "drum note, page 1",
            "drum note, page 2",
            "drum note, page 3",
            "drum steps, lights",
        ],
    ),
    (
        4,
        [
            "break steps",
            "break steps, step held",
            "break steps, large view",
            "break steps, passes",
            "break note, page 1",
            "break note, page 2",
            "break note, page 3",
            "break steps, lights",
        ],
    ),
    (
        8,
        [
            "bass steps",
            "bass steps, note held",
            "bass steps, large view",
            "bass steps, passes",
            "bass note, page 1",
            "bass note, page 2",
            "bass note, page 3",
            "bass steps, lights",
        ],
    ),
    (
        12,
        [
            "pad steps",
            "pad steps, note held",
            "pad steps, large view",
            "pad steps, passes",
            "pad note, page 1",
            "pad note, page 2",
            "pad note, page 3",
            "pad steps, lights",
        ],
    ),
];
const INSTRUMENTS: [(u8, &str); 4] = [(0, "drums"), (4, "chops"), (8, "bass"), (12, "pads")];

/// The names of the pages of a sound, of which the longest list has as many.
const PAGES: [&str; 7] = [
    "page 1, knobs",
    "page 2, knobs",
    "page 3, knobs",
    "page 4, knobs",
    "page 5, knobs",
    "page 6, knobs",
    "page 7, knobs",
];
const EQ: &str = "EQ";
/// The kinds of insert effects, in the order in which ALGORITHM finds them.
const EFFECTS: [&str; 6] = [
    "filter",
    "distortion",
    EQ,
    "compressor",
    "gate",
    "ring modulator",
];
/// The kinds of modulators, in the order in which ALGORITHM finds them.
const MODULATORS: [&str; 4] = ["LFO", "envelope", "steps", "random"];
/// The white key of a hit of each kind, and the clicks of ALGORITHM that lead to it.
const HITS: [(u8, i8, &str); 8] = [
    (0, 0, "kick"),
    (1, 0, "snare"),
    (2, 0, "clap"),
    (4, 0, "hi-hat"),
    (5, 0, "cymbal"),
    (7, 0, "cowbell"),
    (6, 2, "FM"),
    (3, 2, "noise"),
];
/// The knobs with their turns on every page of a sound.
const TURNS: [(Knob, i8); 4] = [
    (Knob::One, 3),
    (Knob::Two, 9),
    (Knob::Three, -5),
    (Knob::Four, 12),
];

static SESSION: ConstStaticCell<Session> = ConstStaticCell::new(zeros::SESSION);
static DRAWING: ConstStaticCell<Picture> = ConstStaticCell::new(Picture::new());
static OUTPUT: ConstStaticCell<BlockOutput> = ConstStaticCell::new(BlockOutput::new());
static INTERFACE: StaticCell<Interface> = StaticCell::new();
/// The interface after the list of projects, which the first one keeps offering.
static LATER_INTERFACE: StaticCell<Interface> = StaticCell::new();
static MEMORY: Memory = Memory::with([zeros::TRACK; _]);
static SPECTRUM: SpectrumMemory = SpectrumMemory::new();
static BREAKS: ComputedBreaks = ComputedBreaks::new();
static BLOCK: ConstStaticCell<[Frame; FRAMES]> = ConstStaticCell::new([[0; 2]; FRAMES]);

struct Device {
    session: &'static mut Session,
    picture: &'static mut Picture,
    block: &'static mut [Frame; FRAMES],
    output: &'static mut BlockOutput,
    sound: Sound,
    interface: &'static mut Interface,
    blocks: u32,
}

fn run(_: Board) -> ! {
    let session = SESSION.take();
    session.start_anew();
    let (mut sound, filled) = Sound::with_demo(&MEMORY, Breaks::Computed(&BREAKS), session);
    sound.show_spectrum(&SPECTRUM);
    if filled.is_err() {
        write_line("the demo does not fit");
        stop::halt_masked();
    }
    let mut device = Device {
        session,
        picture: DRAWING.take(),
        block: BLOCK.take(),
        output: OUTPUT.take(),
        sound,
        interface: interface(&INTERFACE),
        blocks: 0,
    };
    if device.sound.take_refusal() {
        write_line("the breaks or a setting are refused");
        stop::halt_masked();
    }
    device.show_screens();
    write_line(END);
    stop::halt_masked()
}

#[inline(never)]
fn interface(cell: &'static StaticCell<Interface>) -> &'static mut Interface {
    cell.init_with(Interface::new)
}

fn name(marker: &str, name: &str) {
    write_line(marker);
    write_line(name);
}

impl Device {
    fn show_screens(&mut self) {
        let home = Control::Button(Button::Home);
        for (place, (key, scene)) in SCENES.into_iter().enumerate() {
            if !DRAWS_ALL && place != SLOWEST_SCENE {
                continue;
            }
            self.tap(home);
            self.tap(black(key));
            self.play(BLOCKS_OF_LAUNCH);
            name(PART, scene);
            self.show_performance();
            self.show_editors(key - 6);
        }
        for (key, name) in INSTRUMENTS {
            self.open_track(key);
            self.read_waveforms();
            self.measure(name);
        }
        name(PART, "bass");
        self.show_pages(8, (0, 0));
        self.show_engines();
        for (hit, clicks, sound) in HITS {
            name(PART, sound);
            self.show_pages(0, (hit, clicks));
        }
        name(PART, "effects");
        self.show_effects();
        self.show_modulators();
        self.show_live_values();
        self.show_live_sounds("moving", None);
        self.show_live_sounds("blurred", Some(60));
        name(PART, "demo");
        self.show_chop();
        self.show_chop_pages();
        self.tap(home);
        self.tap(home);
        self.show_water();
        self.show_battery();
        self.show_projects();
        if self.fill_clips(1, Some).is_none() {
            write_line("the notes do not fit");
            return;
        }
        self.tap(black(6));
        self.play(BLOCKS_OF_LAUNCH);
        name(PART, "full clips");
        self.show_performance();
        self.show_editors(0);
        self.tap(home);
        if self.fill_clips(64, Some).is_none() {
            write_line("the long notes do not fit");
            return;
        }
        name(PART, "long notes");
        self.measure("overview");
        self.show_editors(0);
        self.tap(home);
        if self.fill_clips(1, roll).is_none() {
            write_line("the rolls do not fit");
            return;
        }
        name(PART, "full rolls");
        self.show_editors(0);
        name(PART, "armed track");
        self.show_macros();
    }

    /// Lets the first macro of a synthesizer move four values and the second one a value, and turns
    /// the first one on the overview.
    #[inline(never)]
    fn show_macros(&mut self) {
        let [home, lfo, rec] = [Button::Home, Button::Lfo, Button::Rec].map(Control::Button);
        self.open_track(8);
        self.press(Some(lfo));
        self.turn(Knob::Algorithm, -8);
        self.turn(Knob::Algorithm, 4);
        for (knob, _) in TURNS {
            self.turn(knob, 20);
        }
        self.turn(Knob::Algorithm, 1);
        self.turn(Knob::One, -20);
        self.release(Some(lfo));
        self.tap(home);
        self.tap(rec);
        self.measure("macros");
        self.turn(Knob::One, 50);
        self.measure("macro, turned");
        self.measure_turns_of_macro();
        self.tap(rec);
        self.show_recording();
    }

    /// Measures pictures that follow a turn of a macro, while nothing else moves.
    fn measure_turns_of_macro(&mut self) {
        name(SCREEN, "macro turns");
        self.picture.forget();
        for detents in [1, 1, 1, -9] {
            self.turn(Knob::One, detents);
            self.measure_picture();
        }
    }

    /// Shows the settings of a recording, and then the sign of a count-in over the first screen
    /// of a track.
    fn show_recording(&mut self) {
        let record = Control::Button(Button::Rec);
        name(PART, "recording");
        self.tap(Control::Button(Button::Home));
        self.open_track(8);
        let glo = Some(Control::Button(Button::Glo));
        self.press(glo);
        self.tap(record);
        self.release(glo);
        self.measure("settings");
        self.tap(Control::Button(Button::Home));
        self.tap(Control::Button(Button::Play));
        self.open_track(8);
        self.tap(record);
        self.tap(Control::Button(Button::Play));
        self.play(BLOCKS_BETWEEN);
        self.measure("count-in");
    }

    /// Shows the list with the demo in all four places, and the question of an unsaved
    /// change.
    fn show_projects(&mut self) {
        let demo = StoredProject::Ready(Miniature::of(self.session.song()));
        self.interface
            .offer_projects(&[demo; 4], Some(ProjectNumber::default()));
        self.interface.set_asks_to_save(true);
        self.turn(Knob::One, -1);
        self.tap(Control::Button(Button::Home));
        self.measure("projects");
        self.turn(Knob::Select, 1);
        self.tap(Control::Button(Button::Sel));
        self.measure("save question");
        self.interface = interface(&LATER_INTERFACE);
    }

    /// Moves the frame over the engines of a synthesizer.
    fn show_engines(&mut self) {
        self.open_track(8);
        name(SCREEN, "engines");
        for _ in 0..4 {
            self.turn(Knob::Algorithm, 1);
            self.measure_picture();
        }
        self.tap(Control::Button(Button::Home));
    }

    /// Turns each knob on every page of a sound. `key` is a white key of its track on the
    /// overview, and `sound` one on the first screen of the track. ALGORITHM turns by `clicks`
    /// there.
    fn show_pages(&mut self, key: u8, (sound, clicks): (u8, i8)) {
        self.open_track(key);
        self.tap(white(sound));
        if clicks != 0 {
            self.turn(Knob::Algorithm, clicks);
        }
        self.tap(Control::Button(Button::Edit));
        self.turn_pages(|page| name(SCREEN, page));
        self.tap(Control::Button(Button::Home));
    }

    /// Puts each kind of insert effect into the first slot of a synthesizer and turns the knobs
    /// on its pages and on those of the delay and the reverb. The slots are empty afterwards.
    #[inline(never)]
    fn show_effects(&mut self) {
        let [home, fx, edit] = [Button::Home, Button::Fx, Button::Edit].map(Control::Button);
        self.open(8);
        self.tap(fx);
        for kind in EFFECTS {
            name(SCREEN, "slots");
            self.turn(Knob::Algorithm, 1);
            self.measure_picture();
            name(SCREEN, kind);
            self.tap(edit);
            self.turn_pages(|_| ());
            if kind == EQ {
                self.show_spectrum();
            }
            self.tap(home);
        }
        for _ in 0..2 {
            self.turn(Knob::Select, 1);
            self.turn(Knob::Algorithm, 1);
        }
        name(SCREEN, "three slots");
        self.turn_pages(|_| ());
        for _ in 0..3 {
            self.turn(Knob::Algorithm, -6);
            self.turn(Knob::Select, -1);
        }
        self.tap(home);
        self.tap(home);
        self.tap(black(1));
        self.tap(fx);
        name(SCREEN, "sends");
        self.turn_pages(|_| ());
        self.tap(home);
        self.tap(home);
    }

    /// Computes the spectrum of the sound behind the equalizer, and then draws one whose bars all
    /// change in each picture.
    fn show_spectrum(&mut self) {
        /// The blocks until the bars move again after a turn of a knob.
        const BLOCKS_OF_TURN: u32 = 40;
        self.play(BLOCKS_OF_TURN);
        name(SCREEN, "EQ, computing its spectrum");
        write_line(PICTURE);
        let mut is_computing = true;
        while is_computing {
            write_line(START);
            is_computing = self.sound.step_spectrum(self.session);
            write_line(DRAWN);
        }
        self.session.sample_values();
        name(SCREEN, "EQ, spectrum");
        self.picture.forget();
        self.measure_picture();
        for loudest in [-48.0, -24.0, 0.0] {
            let levels = [loudest, loudest - 12.0];
            self.session
                .set_spectrum(array::from_fn(|number| levels[number % 2]));
            self.play(BLOCKS_BETWEEN);
            self.measure_picture();
        }
    }

    /// Turns each knob on every page from the first one on. The button for the
    /// next page is dark on the last one. `begin` gets the name of each page.
    fn turn_pages(&mut self, begin: impl Fn(&str)) {
        for page in PAGES {
            begin(page);
            self.picture.forget();
            self.measure_picture();
            for (knob, detents) in TURNS {
                self.turn(knob, detents);
                self.read_waveforms();
                self.measure_picture();
            }
            if !self.is_lit(Button::OctaveUp) {
                break;
            }
            self.tap(Control::Button(Button::OctaveUp));
        }
    }

    /// Assigns a modulator of a synthesizer, gives each of the four another kind, and turns the
    /// knobs on their pages. The points on the curves and the marks at the values move.
    #[inline(never)]
    fn show_modulators(&mut self) {
        let [home, lfo, edit] = [Button::Home, Button::Lfo, Button::Edit].map(Control::Button);
        self.open_track(8);
        self.press(Some(lfo));
        for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
            self.turn(knob, 20);
        }
        self.measure("assignment");
        self.release(Some(lfo));
        self.measure("moving values");
        self.press(Some(lfo));
        self.tap(edit);
        self.release(Some(lfo));
        for detents in [1, 2, 3] {
            self.turn(Knob::Select, 1);
            self.turn(Knob::Algorithm, detents);
        }
        self.measure("modulators");
        self.turn(Knob::Select, -3);
        self.tap(edit);
        self.tap(edit);
        self.measure("connections");
        self.tap(home);
        self.tap(home);
        for kind in MODULATORS {
            self.tap(edit);
            self.measure(kind);
            self.turn_pages(|_| ());
            self.tap(home);
            self.turn(Knob::Select, 1);
        }
        self.tap(home);
        self.show_every_connection();
        self.tap(home);
    }

    /// Lets all four modulators move each of the four values on the first screen of a synthesizer,
    /// and then each stage of its envelope.
    #[inline(never)]
    fn show_every_connection(&mut self) {
        let [home, lfo, edit] = [Button::Home, Button::Lfo, Button::Edit].map(Control::Button);
        self.assign_all();
        self.measure("assignment of four");
        self.release(Some(lfo));
        self.measure("values moved by four");
        self.turn(Knob::Select, -3);
        self.turn(Knob::Select, 1);
        self.tap(edit);
        self.assign_all();
        self.measure("page, assignment of four");
        self.release(Some(lfo));
        self.measure("page, values moved by four");
        self.tap(home);
    }

    /// Lets an LFO move the values behind the pictures of effects and every value of the mixer,
    /// slowly and then too fast for the display.
    #[inline(never)]
    fn show_live_values(&mut self) {
        const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
        let [home, lfo, edit] = [Button::Home, Button::Lfo, Button::Edit].map(Control::Button);
        self.open(12);
        self.tap(Control::Button(Button::Fx));
        let assign = |device: &mut Self, amount| {
            device.press(Some(lfo));
            for knob in KNOBS {
                device.turn(knob, amount);
            }
            device.release(Some(lfo));
        };
        let turn_effects = |device: &mut Self, clicks| {
            for next in [1, 1, -2] {
                device.turn(Knob::Algorithm, clicks);
                device.turn(Knob::Select, next);
            }
        };
        turn_effects(self, 1);
        assign(self, 40);
        self.measure("slots, every mix moves");
        assign(self, -40);
        turn_effects(self, -1);
        for (clicks, slow, fast) in [
            (1, "filter, moving", "filter, blurred"),
            (1, "distortion, moving", "distortion, blurred"),
            (1, "EQ, moving", "EQ, blurred"),
            (1, "compressor, moving", "compressor, blurred"),
            (1, "gate, moving", "gate, blurred"),
            (1, "ring modulator, moving", "ring modulator, blurred"),
        ] {
            self.turn(Knob::Algorithm, clicks);
            self.tap(edit);
            assign(self, 40);
            self.measure(slow);
            for (rate, screen) in [(60, Some(fast)), (-60, None)] {
                self.press(Some(lfo));
                self.tap(edit);
                self.release(Some(lfo));
                self.tap(edit);
                self.turn(Knob::Two, rate);
                self.tap(home);
                self.tap(home);
                self.tap(Control::Button(Button::Fx));
                self.tap(edit);
                if let Some(screen) = screen {
                    self.measure_fast(screen);
                }
            }
            self.tap(home);
        }
        self.turn(Knob::Algorithm, -6);
        self.tap(home);
        self.tap(home);
        self.tap(black(1));
        for (amount, screen) in [(40, Some("mixer, every value moves")), (-40, None)] {
            for next in [1, 1, 1, -3] {
                assign(self, amount);
                self.turn(Knob::Select, next);
            }
            if let Some(screen) = screen {
                self.measure(screen);
            }
        }
        self.tap(home);
    }

    /// Lets an LFO move the four values of each page of a synthesizer, of some hits, and of a
    /// chop. `rate` is the turn of its rate that makes it too fast for the display.
    #[inline(never)]
    fn show_live_sounds(&mut self, part: &str, rate: Option<i8>) {
        const SOUNDS: [(u8, u8, i8, &str); 7] = [
            (8, 0, 0, "synthesizer"),
            (4, 0, 0, "chop"),
            (0, 1, 0, "snare"),
            (0, 0, 0, "kick"),
            (0, 2, 0, "clap"),
            (0, 4, 0, "hi-hat"),
            (0, 6, 2, "FM"),
        ];
        /// The place of the page of the voices among those of a synthesizer.
        const VOICES: usize = 5;
        let [home, lfo, edit] = [Button::Home, Button::Lfo, Button::Edit].map(Control::Button);
        name(PART, part);
        let mut last = None;
        for (track, key, clicks, sound) in SOUNDS {
            if !DRAWS_ALL && matches!(sound, "kick" | "clap") {
                continue;
            }
            self.open_track(track);
            if let Some(rate) = rate.filter(|_| last != Some(track)) {
                self.press(Some(lfo));
                self.tap(edit);
                self.release(Some(lfo));
                self.tap(edit);
                self.turn(Knob::Two, rate);
                self.tap(home);
                self.tap(home);
                self.open_track(track);
            }
            last = Some(track);
            self.tap(white(key));
            if clicks != 0 {
                self.turn(Knob::Algorithm, clicks);
            }
            if track == 4 {
                self.tap(Control::Button(Button::OctaveUp));
                self.read_waveforms();
            } else {
                self.show_live_page(sound, rate.is_some());
                self.tap(edit);
            }
            while self.is_lit(Button::OctaveDown) {
                self.tap(Control::Button(Button::OctaveDown));
            }
            for page in 0..PAGES.len() {
                if (track, page) == (8, VOICES) {
                    self.turn(Knob::One, 7);
                    self.turn(Knob::Two, 1);
                }
                self.show_live_page(sound, rate.is_some());
                if !self.is_lit(Button::OctaveUp) {
                    break;
                }
                self.tap(Control::Button(Button::OctaveUp));
            }
            self.tap(home);
        }
    }

    /// Measures a page while the first modulator moves its values, and removes the connections.
    fn show_live_page(&mut self, screen: &str, is_fast: bool) {
        const KNOBS: [Knob; 4] = [Knob::One, Knob::Two, Knob::Three, Knob::Four];
        let lfo = Some(Control::Button(Button::Lfo));
        for amount in [40, -40] {
            self.press(lfo);
            for knob in KNOBS {
                self.turn(knob, amount);
            }
            self.release(lfo);
            if amount < 0 {
                return;
            }
            self.read_waveforms();
            if is_fast {
                self.measure_fast(screen);
            } else {
                self.measure(screen);
            }
        }
    }

    /// Measures a screen as [`measure`](Self::measure) does, but plays every block, so that the
    /// screen sees how fast its values move.
    fn measure_fast(&mut self, screen: &str) {
        self.play_whole(FAST_BLOCKS);
        name(SCREEN, screen);
        self.picture.forget();
        for _ in 0..if DRAWS_ALL { LATER_PICTURES } else { 1 } {
            self.measure_picture();
            self.play_whole(BLOCKS_BETWEEN);
        }
        self.measure_picture();
    }

    fn play_whole(&mut self, blocks: u32) {
        self.interface.advance(self.session, self.now());
        for _ in 0..blocks {
            self.sound.render(self.session, self.block);
        }
        self.blocks += blocks;
        self.interface.advance(self.session, self.now());
        self.session.sample_values();
    }

    /// Holds LFO and assigns each modulator to the values of all four knobs.
    fn assign_all(&mut self) {
        self.press(Some(Control::Button(Button::Lfo)));
        self.turn(Knob::Algorithm, -3);
        for next in [1, 1, 1, 0] {
            for knob in [Knob::One, Knob::Two, Knob::Three, Knob::Four] {
                self.turn(knob, 10);
            }
            self.turn(Knob::Algorithm, next);
        }
    }

    fn show_chop(&mut self) {
        self.open_track(4);
        self.press(white(2));
        self.tap(Control::Button(Button::Edit));
        self.release(white(2));
        self.read_waveforms();
        self.measure("chop");
        self.measure_scrolling();
        self.measure_reading();
    }

    /// Turns each knob on both pages with the settings of a chop.
    fn show_chop_pages(&mut self) {
        self.tap(Control::Button(Button::Home));
        self.tap(Control::Button(Button::OctaveUp));
        self.read_waveforms();
        name(PART, "chop");
        self.turn_pages(|page| name(SCREEN, page));
        self.tap(Control::Button(Button::Home));
        name(PART, "demo");
        name(SCREEN, "faded chops");
        self.picture.forget();
        self.measure_picture();
    }

    fn show_performance(&mut self) {
        self.tap(Control::Button(Button::Home));
        self.measure("overview");
        self.measure_idle_events();
        self.tap(black(1));
        self.measure("mixer");
    }

    /// Shows the low battery on the overview, and then the settings with one bar and with three.
    fn show_battery(&mut self) {
        self.set_battery(540);
        self.measure("overview, low battery");
        let glo = Some(Control::Button(Button::Glo));
        self.press(glo);
        self.tap(Control::Button(Button::Edit));
        self.release(glo);
        self.measure("settings, one bar");
        self.set_battery(640);
        self.measure("settings, three bars");
        self.tap(Control::Button(Button::Home));
    }

    /// Waits until the bars show a count, with a USB host.
    fn set_battery(&mut self, count: u16) {
        const READINGS: u32 = 40;
        const BLOCKS_OF_READING: u32 = 18;
        self.interface.set_battery(Some(count), true);
        for _ in 0..READINGS {
            self.blocks += BLOCKS_OF_READING;
            self.interface.advance(self.session, self.now());
            self.interface.move_water(self.session, self.now());
        }
    }

    /// Moves the water of the overview with the loudest hits, while nothing else moves. The
    /// spray of four hits is in the air at the end.
    fn show_water(&mut self) {
        const MOVES: u32 = 40;
        const MOVES_OF_HIT: u32 = 6;
        for (screen, is_drawn) in [
            ("a move of the water", false),
            ("overview, loud water", true),
        ] {
            name(SCREEN, screen);
            for number in 0..MOVES {
                let is_hit = number.is_multiple_of(MOVES_OF_HIT);
                let peak = if is_hit { 1.0 } else { 0.0 };
                for _ in 0..BLOCKS_BETWEEN {
                    TrackIndex::all().for_each(|track| self.session.set_peak(track, peak));
                }
                self.blocks += BLOCKS_BETWEEN;
                if is_drawn {
                    self.interface.advance(self.session, self.now());
                    self.interface.move_water(self.session, self.now());
                    self.measure_picture();
                } else {
                    write_line(PICTURE);
                    write_line(START);
                    self.interface.advance(self.session, self.now());
                    self.interface.move_water(self.session, self.now());
                    write_line(DRAWN);
                }
            }
        }
    }

    /// Shows the step editors with a held note. In a full clip, a step on which no note begins
    /// takes none, so the note of the first step is held then.
    fn show_editors(&mut self, clip: u8) {
        for (key, [steps, held, large, squares, values, repeats, passes, lights]) in EDITORS {
            self.open(key + clip);
            for _ in 0..self.played_page(key / 4) {
                self.turn(Knob::Presets, 1);
            }
            self.measure(steps);
            self.press(white(0));
            if !self.is_lit(Button::Edit) {
                self.release(white(0));
                self.turn(Knob::Presets, -4);
                self.press(white(0));
            }
            self.interface
                .handle(Event::Turn(Knob::One, 1), self.session, self.now());
            self.measure(held);
            self.turn(Knob::Presets, 1);
            self.turn(Knob::One, 1);
            self.measure(large);
            self.turn(Knob::Presets, 1);
            self.measure(squares);
            self.tap(Control::Button(Button::Edit));
            self.measure(passes);
            self.tap(Control::Button(Button::OctaveDown));
            self.measure(repeats);
            self.tap(Control::Button(Button::OctaveDown));
            self.measure(values);
            self.tap(Control::Button(Button::Home));
            self.release(white(0));
            self.measure_lights(lights);
        }
    }

    fn is_lit(&self, button: Button) -> bool {
        let lights = self.interface.lights(self.session, self.now());
        lights.is_on(Control::Button(button))
    }

    fn turn(&mut self, knob: Knob, detents: i8) {
        let event = Event::Turn(knob, detents);
        self.interface.handle(event, self.session, self.now());
    }

    fn read_waveforms(&mut self) {
        while self.interface.prepare(self.session) {}
    }

    /// Scrolls the waveform before each picture, so that nearly all of it moves.
    fn measure_scrolling(&mut self) {
        name(SCREEN, "chop, scrolling");
        for detents in [0, 3, 3, -4] {
            self.turn(Knob::Four, detents);
            self.read_waveforms();
            self.measure_picture();
        }
    }

    /// Reads blocks of samples for a new view of a whole break, one in each step.
    fn measure_reading(&mut self) {
        name(SCREEN, "reading 505 samples");
        self.turn(Knob::Three, -20);
        write_line(PICTURE);
        let mut is_reading = true;
        while is_reading {
            write_line(START);
            is_reading = self.interface.prepare(self.session);
            write_line(DRAWN);
        }
    }

    /// Opens the step editor of the clip with this white key.
    fn open(&mut self, key: u8) {
        self.tap(Control::Button(Button::Home));
        self.press(white(key));
        self.tap(Control::Button(Button::Edit));
        self.release(white(key));
    }

    /// Opens the instrument of the track that a white key of the overview belongs to.
    fn open_track(&mut self, key: u8) {
        self.open(key);
        self.tap(Control::Button(Button::Home));
        self.tap(Control::Button(Button::Edit));
    }

    /// Replaces the song by one with full first clips. All notes start on the first page,
    /// last `steps` steps, and are in rows that the editors show together.
    fn fill_clips(&mut self, steps: u8, change: fn(Note) -> Option<Note>) -> Option<()> {
        let length = NoteLength::new(240 * u16::from(steps)).ok()?;
        let steps = StepCount::new(steps.max(16)).ok()?;
        let settings = ClipSettings::new(steps, StepLength::Sixteenth);
        self.session.edit(&Edit::Reset).ok()?;
        for (track, lowest) in TrackIndex::all().zip([0, 0, 29, 53]) {
            let clip = ClipId::new(track, ClipIndex::new(0).ok()?);
            self.session.edit(&Edit::Settings(clip, settings)).ok()?;
            for step in 0..16 {
                for row in 0..8 {
                    let number = Pitch::Note(NoteNumber::new(lowest + row).ok()?);
                    let note = Note::new(ClipStep::new(step).ok()?, length, number);
                    self.session.edit(&Edit::Note(clip, change(note)?)).ok()?;
                }
            }
        }
        Some(())
    }

    fn measure(&mut self, screen: &str) {
        name(SCREEN, screen);
        self.picture.forget();
        for _ in 0..=LATER_PICTURES {
            self.measure_picture();
            self.play(BLOCKS_BETWEEN);
        }
    }

    /// Measures pictures that follow an event without an effect, while nothing moves.
    fn measure_idle_events(&mut self) {
        name(SCREEN, "overview, idle event");
        for _ in 0..2 {
            self.release(Some(Control::Button(Button::Save)));
            self.measure_picture();
        }
    }

    /// Measures looks at the lights as steps of a picture, because the main loop calls each of
    /// them between two blocks of audio too.
    fn measure_lights(&self, name: &str) {
        self::name(SCREEN, name);
        for _ in 0..2 {
            write_line(PICTURE);
            write_line(START);
            black_box(self.interface.lights(self.session, self.now()));
            write_line(DRAWN);
        }
    }

    fn measure_picture(&mut self) {
        write_line(PICTURE);
        let now = self.now();
        let mut is_picture_complete = false;
        let mut is_complete = false;
        while !is_complete {
            let mut tiles = 0;
            write_line(START);
            let shown = self.interface.shown(self.session, now);
            let draw = |canvas: &mut Canvas<'_>| self.interface.draw(canvas, self.session, now);
            let show = |region: Region<'_>| tiles += usize::from(region.width()) / TILE_WIDTH;
            if is_picture_complete {
                is_complete = self.picture.decorate_next(shown, draw, show);
            } else {
                is_picture_complete = self.picture.draw_next(shown, draw, show);
            }
            write_line(DRAWN);
            (0..tiles).for_each(|_| write_line(TILE));
        }
    }

    /// Moves the song on. Only the last block sounds, which is enough for the meters and
    /// saves the emulator most of its work.
    fn play(&mut self, blocks: u32) {
        for _ in 1..blocks {
            for _ in 0..FRAMES / usize::from(BLOCK_FRAMES) {
                self.session.next_block(self.sound.patches(), self.output);
            }
        }
        self.sound.render(self.session, self.block);
        self.blocks += blocks;
        self.interface.advance(self.session, self.now());
        self.session.sample_values();
        self.interface.move_water(self.session, self.now());
    }

    /// Returns the page of 16 steps that plays on a track, so that the measured editor
    /// shows the moving column.
    fn played_page(&self, track: u8) -> u8 {
        let track = TrackIndex::all().nth(track.into());
        let status = self.session.status(self.sound.patches());
        let position = track.and_then(|track| status.track(track).position());
        position.map_or(0, |position| position.step().number() / 16)
    }

    fn now(&self) -> Time {
        Time::from_millis(self.blocks * 1_000 / 172)
    }

    fn press(&mut self, control: Option<Control>) {
        if let Some(control) = control {
            let now = self.now();
            self.interface
                .handle(Event::Press(control), self.session, now);
        }
    }

    fn release(&mut self, control: Option<Control>) {
        if let Some(control) = control {
            let now = self.now();
            self.interface
                .handle(Event::Release(control), self.session, now);
        }
    }

    fn tap(&mut self, control: impl Into<Option<Control>>) {
        let control = control.into();
        self.press(control);
        self.play(4);
        self.release(control);
    }
}

/// Gives a note every sign that a step editor can draw.
fn roll(note: Note) -> Option<Note> {
    let repeats = Repeats::new(8, RepeatLevel::Falls).ok()?;
    let note = note.with_repeats(repeats).with_micro_timing(100);
    let passes = Condition::Passes(PassSet::new(0b0101).ok()?);
    Some(
        note.with_chance(Chance::new(50).ok()?)
            .with_condition(passes),
    )
}

fn white(number: u8) -> Option<Control> {
    Key::white(number).map(Control::Key)
}

fn black(number: u8) -> Option<Control> {
    Key::black(number).map(Control::Key)
}
