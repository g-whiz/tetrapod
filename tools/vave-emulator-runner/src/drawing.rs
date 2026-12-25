use crate::{
    RecordError,
    cost::{Cost, Meter},
    machine::power_on,
};

/// What a step of a picture costs, and how many tiles of 30 x 8 pixels it changed.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Step {
    /// The cost of finding the changes in a strip, or of drawing a region of them.
    pub cost: Cost,
    /// The number of tiles that go to the display.
    pub tiles: usize,
}

/// The pictures of a screen, each with its steps. The first one shows everything anew.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct ScreenCost {
    /// What plays, and the name of the screen.
    pub name: String,
    /// The steps of each picture.
    pub pictures: Vec<Vec<Step>>,
}

/// Runs `image`, which draws the screens of the interface and marks each step in its
/// log, one instruction at a time, and returns what the steps cost.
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
    let mut part = String::new();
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
        read = log.len();
        let cost = meter.take();
        if line == "end" {
            return Ok(screens);
        }
        if let Some(name) = line.strip_prefix("part ") {
            name.clone_into(&mut part);
            continue;
        }
        if let Some(name) = line.strip_prefix("screen ") {
            screens.push(ScreenCost {
                name: format!("{part}: {name}"),
                pictures: Vec::new(),
            });
            continue;
        }
        let pictures = screens.last_mut().map(|screen| &mut screen.pictures);
        match (line.as_str(), pictures) {
            ("start", Some(_)) => {}
            ("picture", Some(pictures)) => pictures.push(Vec::new()),
            ("drawn", Some(pictures)) => {
                if let Some(steps) = pictures.last_mut() {
                    steps.push(Step { cost, tiles: 0 });
                }
            }
            ("tile", Some(pictures)) => {
                if let Some(step) = pictures.last_mut().and_then(|steps| steps.last_mut()) {
                    step.tiles += 1;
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
