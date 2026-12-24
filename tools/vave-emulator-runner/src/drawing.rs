use crate::{
    RecordError,
    cost::{Cost, Meter},
    machine::power_on,
};

/// What the drawing of a strip costs, and how many tiles of 30 x 8 pixels it changed.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Strip {
    /// The cost of drawing the strip and of finding the tiles that changed.
    pub cost: Cost,
    /// The number of tiles that go to the display.
    pub tiles: usize,
}

/// The pictures of a screen, each with its strips. The first one shows everything anew.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct ScreenCost {
    /// The name of the screen.
    pub name: String,
    /// The strips of each picture, from the top.
    pub pictures: Vec<Vec<Strip>>,
}

/// Runs `image`, which draws the screens of the interface and marks each strip in its
/// log, one instruction at a time, and returns what the strips cost.
///
/// # Errors
///
/// Returns a [`RecordError`] when the image faults or does not end in time, and one with
/// its log when that holds an unknown line.
pub fn measure_drawing(image: &[u8], limit_ms: u64) -> Result<Vec<ScreenCost>, RecordError> {
    let mut board = power_on(image);
    let mut meter = Meter::default();
    let mut read = 0;
    let mut screens: Vec<ScreenCost> = Vec::new();
    loop {
        let step = board.step(&mut meter);
        let soc = board.soc();
        let log = &soc.console;
        if let Err(reason) = step {
            let log = log.clone();
            return Err(RecordError::Fault { reason, log });
        }
        if soc.periph.ms() >= limit_ms {
            let log = log.clone();
            return Err(RecordError::Timeout { limit_ms, log });
        }
        let new = log.get(read..).unwrap_or_default();
        let Some(length) = new.iter().position(|byte| *byte == b'\n') else {
            continue;
        };
        let line = String::from_utf8_lossy(&new[..length]).into_owned();
        // The writer fills the last word of a line with zeros.
        read = log.len();
        let cost = meter.take();
        if line == "end" {
            return Ok(screens);
        }
        if let Some(name) = line.strip_prefix("screen ") {
            screens.push(ScreenCost {
                name: name.to_owned(),
                pictures: Vec::new(),
            });
            continue;
        }
        let pictures = screens.last_mut().map(|screen| &mut screen.pictures);
        match (line.as_str(), pictures) {
            ("start", Some(_)) => {}
            ("picture", Some(pictures)) => pictures.push(Vec::new()),
            ("drawn", Some(pictures)) => {
                if let Some(strips) = pictures.last_mut() {
                    strips.push(Strip { cost, tiles: 0 });
                }
            }
            ("tile", Some(pictures)) => {
                if let Some(strip) = pictures.last_mut().and_then(|strips| strips.last_mut()) {
                    strip.tiles += 1;
                }
            }
            _ => {
                let reason = format!("the log holds an unknown line: {line:?}");
                let log = log.clone();
                return Err(RecordError::Fault { reason, log });
            }
        }
    }
}
