//! How long the image takes for its blocks of audio and how many pictures it finishes, as its
//! accesses to the registers show it.
//!
//! The main loop asks the audio output in each round whether a half of its buffer is free. It
//! then clears the event, copies the finished block, looks at the output once more, and renders
//! the next block. After that it reads the switch of the headphone jack, unless less than a
//! millisecond has passed, or asks the output again. It waits for the end of a transfer to the
//! display before the next one, and asks for it without another transfer only when nothing is
//! left to draw. A busy image begins the next picture without this rest.

use alloc::collections::VecDeque;

use fm1_soc::Soc;

use crate::bus::{AUDIO_CONTROL, PORT_B_INPUT};

/// The events of the audio output that wait. A write clears them.
const AUDIO_EVENTS: u32 = 0x1_2e08;
/// The ticks of the 24 MHz crystal for a frame.
const FRAME_TICKS: u64 = 544;
const TICKS_PER_S: u64 = 24_000_000;

/// What the image has done, in the terms of its own report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SeenLoad {
    /// The mean time to render a block in the last second, in thousandths of its length.
    pub(crate) mean: u16,
    /// The longest time since somebody last asked.
    pub(crate) slowest: u16,
    /// The blocks that came too late since the reset.
    pub(crate) late: u16,
    /// The pictures in the last second that changed the display. One that changes nothing leaves
    /// no trace, so a still screen shows none. A picture that gives way to another page before it
    /// is complete counts too, and the end of one is missed if the next one follows at once and
    /// begins further down.
    pub(crate) pictures: u8,
    /// The blocks since the reset.
    pub(crate) blocks: u32,
}

/// A block that is copied to the output, or the next one that is rendered after it.
#[derive(Clone, Copy, Debug)]
struct Refill {
    /// The halves that the output had played when the image began.
    halves: u64,
    /// Whether the output had played more than one half since the last refill, or went on to the
    /// next one during this refill.
    is_late: bool,
    /// The last look at the output, after which the image renders.
    looked_at: u64,
}

/// The commands of the display that set the columns and the rows of a region, and the one that
/// sends its pixels.
const COLUMNS: u8 = 0x2a;
const ROWS: u8 = 0x2b;
const PIXELS: u8 = 0x2c;
/// The first row of the strips with the water, which moves between two pictures.
const WATER: u16 = 216;

/// How far the last transfer to the display is known to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Display {
    /// Nothing has been sent since the last picture was complete.
    #[default]
    Rests,
    Sending,
    /// The image has waited for the end of the transfer, and has sent nothing since.
    Awaited,
}

/// The last command to the display, with the data that matters.
#[derive(Clone, Debug, Default)]
enum Command {
    Columns(Vec<u8>),
    Rows(Vec<u8>),
    Pixels {
        /// Whether some of them have been sent.
        have_begun: bool,
    },
    #[default]
    Other,
}

/// The place where a region begins, in the order in which a picture is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Corner {
    row: u16,
    column: u16,
}

/// Follows the registers of the audio output and of the display since the last reset.
#[derive(Clone, Debug, Default)]
pub(crate) struct LoadWatch {
    refill: Option<Refill>,
    /// The halves that the output had played at the last refill.
    last_halves: Option<u64>,
    /// Whether the last access to the output was a look at the half that it plays, which each
    /// look during a refill begins with.
    has_seen_half: bool,
    display: Display,
    command: Command,
    /// The region that the image has set.
    region: Corner,
    /// The region above the water that the present picture has sent last.
    last_region: Option<Corner>,
    /// The end and the length of each block in the last second, in cycles.
    recent: VecDeque<(u64, u64)>,
    /// The ends of the pictures in the last second.
    pictures: VecDeque<u64>,
    slowest: u64,
    late: u32,
    blocks: u32,
}

impl LoadWatch {
    /// Notes a read of a register, before it happens. Those of an interrupt tell nothing.
    pub(crate) fn note_read(&mut self, soc: &Soc, address: u32) {
        if soc.periph.in_isr {
            return;
        }
        match address {
            AUDIO_CONTROL => {
                self.look(soc);
                self.has_seen_half = true;
            }
            AUDIO_EVENTS if self.has_seen_half => {
                self.look(soc);
                self.has_seen_half = false;
            }
            AUDIO_EVENTS => {
                self.end_block(soc);
                self.end_picture(soc);
            }
            PORT_B_INPUT => self.end_block(soc),
            _ => {}
        }
    }

    /// Notes a write of a register, before it happens.
    pub(crate) fn note_write(&mut self, soc: &Soc, address: u32) {
        if address == AUDIO_EVENTS && !soc.periph.in_isr {
            self.has_seen_half = false;
            let halves = soc.periph.audio_halves;
            let last = self.last_halves.replace(halves);
            self.refill = Some(Refill {
                halves,
                is_late: last.is_some_and(|last| halves - last > 1),
                looked_at: soc.periph.cycles,
            });
        }
    }

    /// Notes that the image looks whether a transfer to the display has ended.
    pub(crate) fn note_display(&mut self, has_ended: bool) {
        if has_ended && self.display == Display::Sending {
            self.display = Display::Awaited;
        }
    }

    /// Notes a command to the display.
    pub(crate) fn note_command(&mut self, command: u8) {
        self.display = Display::Rests;
        self.command = match command {
            COLUMNS => Command::Columns(Vec::new()),
            ROWS => Command::Rows(Vec::new()),
            PIXELS => Command::Pixels { have_begun: false },
            _ => Command::Other,
        };
    }

    /// Notes data for the display.
    pub(crate) fn note_data(&mut self, soc: &Soc, data: &[u8]) {
        self.display = Display::Sending;
        match &mut self.command {
            Command::Columns(all) => {
                all.extend(data);
                if let Some(first) = first_number(all) {
                    self.region.column = first;
                }
            }
            Command::Rows(all) => {
                all.extend(data);
                if let Some(first) = first_number(all) {
                    self.region.row = first;
                }
            }
            Command::Pixels { have_begun } => {
                if !core::mem::replace(have_begun, true) {
                    self.begin_region(soc);
                }
            }
            Command::Other => {}
        }
    }

    /// Notes the first pixels of a region. A picture goes from the top to the bottom, so a region
    /// that does not follow the last one belongs to the next picture.
    fn begin_region(&mut self, soc: &Soc) {
        if self.region.row >= WATER {
            return;
        }
        let last = self.last_region.replace(self.region);
        if last.is_some_and(|last| self.region <= last) {
            self.add_picture(soc);
        }
    }

    /// Returns what the image has done with blocks of this many frames, and starts to look for the
    /// slowest block anew.
    pub(crate) fn take(&mut self, soc: &Soc, frames: u32) -> SeenLoad {
        self.forget_old(soc);
        let cycles = self.recent.iter().map(|(_, length)| length).sum::<u64>();
        let count = u64::try_from(self.recent.len()).unwrap_or(u64::MAX);
        SeenLoad {
            mean: permille(soc, frames, cycles.checked_div(count).unwrap_or(0)),
            slowest: permille(soc, frames, core::mem::take(&mut self.slowest)),
            late: u16::try_from(self.late).unwrap_or(u16::MAX),
            pictures: u8::try_from(self.pictures.len()).unwrap_or(u8::MAX),
            blocks: self.blocks,
        }
    }

    fn look(&mut self, soc: &Soc) {
        if let Some(refill) = &mut self.refill {
            refill.looked_at = soc.periph.cycles;
            refill.is_late |= soc.periph.audio_halves != refill.halves;
        }
    }

    fn end_block(&mut self, soc: &Soc) {
        let Some(refill) = self.refill.take() else {
            return;
        };
        let now = soc.periph.cycles;
        let length = now - refill.looked_at;
        self.blocks += 1;
        self.late += u32::from(refill.is_late);
        self.slowest = self.slowest.max(length);
        self.recent.push_back((now, length));
        self.forget_old(soc);
    }

    fn end_picture(&mut self, soc: &Soc) {
        if self.display == Display::Awaited {
            self.display = Display::Rests;
            self.last_region = None;
            self.add_picture(soc);
        }
    }

    fn add_picture(&mut self, soc: &Soc) {
        self.pictures.push_back(soc.periph.cycles);
        self.forget_old(soc);
    }

    fn forget_old(&mut self, soc: &Soc) {
        let start = soc.periph.cycles.saturating_sub(soc.periph.hz);
        while self.recent.front().is_some_and(|(end, _)| *end < start) {
            self.recent.pop_front();
        }
        while self.pictures.front().is_some_and(|end| *end < start) {
            self.pictures.pop_front();
        }
    }
}

/// Returns the first number of the data of a command, once both of its bytes are there.
fn first_number(data: &[u8]) -> Option<u16> {
    data.first_chunk().map(|bytes| u16::from_be_bytes(*bytes))
}

/// Returns a time in thousandths of the length of a block, or 0 while the output has no blocks.
fn permille(soc: &Soc, frames: u32, cycles: u64) -> u16 {
    let block = u64::from(frames) * FRAME_TICKS * soc.periph.hz;
    let permille = (cycles * 1_000 * TICKS_PER_S).checked_div(block);
    permille.map_or(0, |permille| u16::try_from(permille).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use fm1_soc::Soc;

    use super::{
        AUDIO_CONTROL, AUDIO_EVENTS, COLUMNS, LoadWatch, PIXELS, PORT_B_INPUT, ROWS, SeenLoad,
    };

    const HZ: u64 = 240_000_000;
    const FRAMES: u32 = 256;
    const BLOCK: u64 = HZ * FRAMES as u64 * 544 / 24_000_000;

    struct Image {
        soc: Soc,
        watch: LoadWatch,
    }

    impl Image {
        fn new() -> Self {
            let mut soc = Soc::new(0, Vec::new());
            soc.periph.hz = HZ;
            Self {
                soc,
                watch: LoadWatch::default(),
            }
        }

        fn read(&mut self, address: u32) {
            self.watch.note_read(&self.soc, address);
        }

        /// Plays `halves` halves, refills one, and renders for this many thousandths of a block.
        /// The output goes on by `during` halves while the image copies.
        fn play(&mut self, halves: u64, during: u64, permille: u64) {
            self.soc.periph.audio_halves += halves;
            self.read(AUDIO_EVENTS);
            self.watch.note_write(&self.soc, AUDIO_EVENTS);
            self.read(AUDIO_CONTROL);
            self.soc.periph.audio_halves += during;
            self.soc.periph.cycles += BLOCK / 50;
            self.read(AUDIO_CONTROL);
            self.read(AUDIO_EVENTS);
            self.soc.periph.cycles += BLOCK * permille / 1_000;
            self.read(PORT_B_INPUT);
        }

        /// Sends a region that begins in this row and this column, and waits for its end.
        fn send(&mut self, row: u8, column: u8) {
            for (command, data) in [
                (COLUMNS, [0, column, 0, 239]),
                (ROWS, [0, row, 0, 239]),
                (PIXELS, [0; 4]),
            ] {
                self.watch.note_command(command);
                self.watch.note_data(&self.soc, &data);
            }
            self.read(AUDIO_EVENTS);
        }

        fn take(&mut self) -> SeenLoad {
            self.watch.take(&self.soc, FRAMES)
        }
    }

    #[test]
    fn a_block_lasts_from_the_end_of_the_copy_to_the_next_work_of_the_main_loop() {
        let mut image = Image::new();
        image.play(1, 0, 300);
        image.soc.periph.cycles += BLOCK;
        image.read(PORT_B_INPUT);
        image.play(1, 0, 900);
        let load = image.take();
        assert_eq!((load.mean, load.slowest, load.blocks), (600, 900, 2));
        assert_eq!((load.late, image.take().slowest), (0, 0));
    }

    #[test]
    fn a_missed_half_and_a_copy_that_takes_too_long_are_late() {
        let mut image = Image::new();
        image.play(1, 0, 300);
        image.play(2, 0, 300);
        assert_eq!(image.take().late, 1);
        image.play(1, 1, 300);
        assert_eq!(image.take().late, 2);
        image.play(0, 0, 300);
        assert_eq!(image.take().late, 2);
    }

    #[test]
    fn a_picture_ends_when_nothing_is_left_to_draw() {
        let mut image = Image::new();
        for row in [0, 8] {
            image.send(row, 0);
            image.watch.note_display(true);
        }
        assert_eq!(image.take().pictures, 0);
        image.read(AUDIO_EVENTS);
        image.read(AUDIO_EVENTS);
        assert_eq!(image.take().pictures, 1);
        image.soc.periph.cycles += HZ + 1;
        assert_eq!(image.take().pictures, 0);
    }

    #[test]
    fn a_picture_without_a_rest_ends_when_the_next_one_begins() {
        let mut image = Image::new();
        for (row, column) in [(8, 0), (8, 120), (216, 0), (16, 0), (232, 0)] {
            image.send(row, column);
        }
        assert_eq!(image.take().pictures, 0);
        image.send(16, 0);
        assert_eq!(image.take().pictures, 1);
        image.send(8, 120);
        assert_eq!(image.take().pictures, 2);
    }

    #[test]
    fn the_data_of_other_commands_draws_nothing() {
        let mut image = Image::new();
        for command in [0x3a, 0x36, 0x3a] {
            image.watch.note_command(command);
            image.watch.note_data(&image.soc, &[0x55]);
        }
        image.send(0, 0);
        assert_eq!(image.take().pictures, 0);
    }

    #[test]
    fn a_display_that_never_answers_shows_no_picture() {
        let mut image = Image::new();
        image.send(0, 0);
        image.watch.note_display(false);
        image.read(AUDIO_EVENTS);
        assert_eq!(image.take().pictures, 0);
    }

    #[test]
    fn an_interrupt_ends_nothing() {
        let mut image = Image::new();
        image.play(1, 0, 300);
        image.soc.periph.in_isr = true;
        image.read(AUDIO_EVENTS);
        image.watch.note_write(&image.soc, AUDIO_EVENTS);
        image.read(PORT_B_INPUT);
        assert_eq!(image.take().blocks, 1);
    }
}
