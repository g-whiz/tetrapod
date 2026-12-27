use vave_demo::{Frame, Memory, Sound};
use vave_ui::{
    Button, Control, Event, Interface, Key, Knob, Lights, Picture, ProjectMemory, Region, SIZE,
    Session, Time, canvas::Canvas,
};

/// The number of frames in a block of sound.
pub const FRAMES: usize = 128;
/// The number of bytes in the picture of the display, four for each pixel.
pub const PICTURE_BYTES: usize = SIZE as usize * SIZE as usize * 4;

const SAMPLE_RATE: u64 = 44_100;
/// The number of steps of a picture that follow each block. A step looks at one strip
/// of the display or draws half of one, or a part of that if there are many shapes.
const STEPS: usize = 16;
/// The number of times that the waveforms read samples after each block.
const READS: usize = 8;
/// The count of a full battery, which the simulated one has at first.
const FULL_BATTERY: u16 = 640;
/// The shortest time between the starts of two pictures.
const PICTURE_MILLIS: u32 = 33;

const KNOBS: [Knob; 7] = [
    Knob::Select,
    Knob::Presets,
    Knob::Algorithm,
    Knob::One,
    Knob::Two,
    Knob::Three,
    Knob::Four,
];

/// The simulated device with the demo as the first of four projects. They last as long as
/// the device.
///
/// # Examples
///
/// ```
/// use vave_web::Device;
///
/// let breaks = include_bytes!("../../../assets/breaks/breaks.bin");
/// let mut device = Device::with_breaks(breaks.to_vec()).ok_or("another file")?;
/// // The first white key launches the first clip.
/// device.press(0);
/// let is_loud = |samples: &[f32]| samples.iter().any(|sample| sample.abs() > 0.01);
/// assert!((0..400).any(|_| is_loud(device.render().as_flattened())));
/// # Ok::<(), &str>(())
/// ```
#[derive(Debug)]
pub struct Device {
    session: Box<Session>,
    interface: Interface,
    projects: Box<ProjectMemory>,
    sound: Sound,
    frames: u64,
    samples: [[f32; FRAMES]; 2],
    picture: Picture,
    pixels: Vec<u8>,
    /// The start of the picture that is being drawn, or of the last one.
    picture_start: Time,
    is_drawing: bool,
    has_changed: bool,
    pictures: u32,
}

impl Device {
    /// Creates a stopped device with the demo project and the breaks of the firmware.
    ///
    /// `data` is the content of the file with the breaks, which this crate does not hold.
    /// Returns `None` if it is another one. The device keeps its memory until the program
    /// ends.
    #[must_use]
    pub fn with_breaks(data: Vec<u8>) -> Option<Self> {
        let memory = Box::leak(Box::new(Memory::new()));
        Sound::with_breaks(memory, data.leak()).map(Self::with_sound)
    }

    fn with_sound(sound: Sound) -> Self {
        let mut session = Box::new(Session::new());
        let mut interface = Interface::new();
        interface.set_battery(Some(FULL_BATTERY), false);
        let mut projects = Box::new(ProjectMemory::new());
        let is_filled = sound.set_up(&mut session, &mut interface, &mut projects);
        debug_assert!(is_filled.is_ok(), "the demo project fits into a song");
        Self {
            session,
            interface,
            projects,
            sound,
            frames: 0,
            samples: [[0.0; FRAMES]; 2],
            picture: Picture::new(),
            pixels: vec![u8::MAX; PICTURE_BYTES],
            picture_start: Time::from_millis(0),
            is_drawing: true,
            has_changed: false,
            pictures: 0,
        }
    }

    /// Presses a key or a button. The keys have the numbers 0 to 26 from the left, and
    /// the buttons follow them. Another number does nothing.
    pub fn press(&mut self, control: u8) {
        if let Some(control) = control_of(control) {
            self.handle(Event::Press(control));
        }
    }

    /// Releases a key or a button.
    pub fn release(&mut self, control: u8) {
        if let Some(control) = control_of(control) {
            self.handle(Event::Release(control));
        }
    }

    /// Turns a knob to the right, or to the left if `detents` is negative. SELECT has
    /// the number 0, PRESETS 1, and ALGORITHM 2, and the knobs 1 to 4 follow.
    pub fn turn(&mut self, knob: u8, detents: i8) {
        if let Some(knob) = KNOBS.get(usize::from(knob)) {
            self.handle(Event::Turn(*knob, detents));
        }
    }

    /// Sets the position of MASTER, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.sound.set_volume(volume.clamp(0.0, 1.0));
    }

    /// Sets the count of the simulated battery, from 0 to 1,023, and whether a USB host is
    /// connected. At first, the battery is full and no host is connected.
    pub fn set_battery(&mut self, count: u16, is_host_connected: bool) {
        self.interface.set_battery(Some(count), is_host_connected);
    }

    /// Renders the next block for the left and the right channel, and draws a part of
    /// the display.
    pub fn render(&mut self) -> &[[f32; FRAMES]; 2] {
        let mut frames: [Frame; FRAMES] = [[0; 2]; FRAMES];
        self.sound.render(&mut self.session, &mut frames);
        let [left, right] = &mut self.samples;
        for ((frame, left), right) in frames.into_iter().zip(left).zip(right) {
            [*left, *right] = frame.map(to_float);
        }
        self.frames += FRAMES as u64;
        let now = self.now();
        self.interface.advance(&mut self.session, now);
        for _ in 0..READS {
            self.interface.prepare(&self.session);
        }
        for _ in 0..STEPS {
            if self.draw_step(now) {
                break;
            }
        }
        &self.samples
    }

    /// Returns the display as rows of pixels with a byte each for red, green, blue, and
    /// opacity.
    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Returns a number that changes with each finished picture that differs from the
    /// one before.
    #[must_use]
    pub const fn pictures(&self) -> u32 {
        self.pictures
    }

    /// Returns which keys and buttons are lit, one bit for each control. The first word
    /// holds the controls 0 to 31.
    #[must_use]
    pub fn lights(&self) -> [u32; 2] {
        let lights = self.interface.lights(&self.session, self.now());
        let mut words = [0; 2];
        for number in (0..).take_while(|number| control_of(*number).is_some()) {
            if is_lit(lights, number) {
                words[usize::from(number / 32)] |= 1 << (number % 32);
            }
        }
        words
    }

    fn handle(&mut self, event: Event) {
        let now = self.now();
        self.interface.handle(event, &mut self.session, now);
        self.projects.serve(&mut self.interface, &mut self.session);
    }

    fn now(&self) -> Time {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the time in milliseconds starts again at 0 after 49 days"
        )]
        let millis = (self.frames * 1_000 / SAMPLE_RATE) as u32;
        Time::from_millis(millis)
    }

    /// Draws a part of the picture, or of the decoration between two pictures. Returns whether
    /// nothing is left until the next picture.
    fn draw_step(&mut self, now: Time) -> bool {
        if !self.is_drawing && now.millis_since(self.picture_start) >= PICTURE_MILLIS {
            self.is_drawing = true;
            self.picture_start = now;
        }
        let draw = |canvas: &mut Canvas<'_>| self.interface.draw(canvas, &self.session, now);
        let shown = self.interface.shown(&self.session, now);
        let show = |region: Region<'_>| {
            show(region, &mut self.pixels);
            self.has_changed = true;
        };
        let is_complete = if self.is_drawing {
            self.picture.draw_next(shown, draw, show)
        } else {
            self.picture.decorate_next(shown, draw, show)
        };
        if is_complete && self.is_drawing {
            self.is_drawing = false;
            let is_new = core::mem::take(&mut self.has_changed);
            self.pictures = self.pictures.wrapping_add(is_new.into());
            return false;
        }
        is_complete
    }
}

fn control_of(number: u8) -> Option<Control> {
    let Some(button) = number.checked_sub(Key::COUNT) else {
        return Key::new(number).map(Control::Key);
    };
    let button = Button::all().nth(usize::from(button))?;
    Some(Control::Button(button))
}

fn is_lit(lights: Lights, number: u8) -> bool {
    control_of(number).is_some_and(|control| lights.is_on(control))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a sample has 24 bits, which a float holds exactly"
)]
fn to_float(sample: i32) -> f32 {
    sample as f32 / 8_388_608.0
}

/// Copies a changed part of the display, whose pixels have 5, 6, and 5 bits.
fn show(region: Region<'_>, pixels: &mut [u8]) {
    let (x, y, width) = (
        usize::from(region.x()),
        usize::from(region.y()),
        usize::from(region.width()),
    );
    let rows = pixels
        .chunks_exact_mut(usize::from(SIZE) * 4)
        .skip(y)
        .zip(region.bytes().chunks_exact(width * 2));
    for (row, bytes) in rows {
        let row = row.as_chunks_mut::<4>().0.iter_mut().skip(x);
        for (pixel, bytes) in row.zip(bytes.as_chunks::<2>().0) {
            let colour = u16::from_be_bytes(*bytes);
            *pixel = [
                widen(colour >> 11, 5),
                widen(colour >> 5 & 0x3f, 6),
                widen(colour & 0x1f, 5),
                u8::MAX,
            ];
        }
    }
}

/// Returns a part of a colour with 8 bits in place of `bits`.
fn widen(value: u16, bits: u32) -> u8 {
    let widened = value << (8 - bits) | value >> (2 * bits - 8);
    u8::try_from(widened).unwrap_or(u8::MAX)
}
