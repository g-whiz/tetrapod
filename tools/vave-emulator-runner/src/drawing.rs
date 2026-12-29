use vave_kernels::drawing_log::{DRAWN, END, PART, PICTURE, SCREEN, START, TILE};

use crate::{
    RecordError,
    cost::{Cost, Meter},
    machine::{metered_step, power_on},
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
/// log, one instruction at a time, and returns what the steps cost. It empties the log after
/// each line, because the emulator keeps only the first MiB of it.
///
/// # Errors
///
/// Returns a [`RecordError`] when the image faults or does not end in time, and one with
/// the line when the log holds an unknown one. The log of the error begins with the
/// screen that was drawn, and holds only the last line.
pub fn measure_drawing(image: &[u8], limit_ms: u64) -> Result<Vec<ScreenCost>, RecordError> {
    let mut board = power_on(image);
    let mut meter = Meter::default();
    let mut screens: Vec<ScreenCost> = Vec::new();
    let mut part = String::new();
    let mut names = None;
    loop {
        metered_step(&mut board, &mut meter, limit_ms)
            .map_err(|error| located(error, &part, &screens))?;
        let log = &board.soc().console;
        let Some(length) = log.iter().position(|byte| *byte == b'\n') else {
            continue;
        };
        let line = String::from_utf8_lossy(&log[..length]).into_owned();
        board.bus().soc.console.clear();
        let cost = meter.take();
        match names.take() {
            Some(PART) => {
                part = line;
                continue;
            }
            Some(_) => {
                screens.push(ScreenCost {
                    name: format!("{part}: {line}"),
                    pictures: Vec::new(),
                });
                continue;
            }
            None => {}
        }
        let pictures = screens.last_mut().map(|screen| &mut screen.pictures);
        match (line.as_str(), pictures) {
            (END, _) => return Ok(screens),
            (PART, _) => names = Some(PART),
            (SCREEN, _) => names = Some(SCREEN),
            (START, Some(_)) => {}
            (PICTURE, Some(pictures)) => pictures.push(Vec::new()),
            (DRAWN, Some(pictures)) => {
                if let Some(steps) = pictures.last_mut() {
                    steps.push(Step { cost, tiles: 0 });
                }
            }
            (TILE, Some(pictures)) => {
                if let Some(step) = pictures.last_mut().and_then(|steps| steps.last_mut()) {
                    step.tiles += 1;
                }
            }
            _ => {
                let reason = format!("the log holds an unknown line: {line:?}");
                let log = line.into_bytes();
                let error = RecordError::Fault { reason, log };
                return Err(located(error, &part, &screens));
            }
        }
    }
}

/// Puts the part, the last screen, and the number of its pictures in front of the log of an error.
fn located(error: RecordError, part: &str, screens: &[ScreenCost]) -> RecordError {
    let place = |log: Vec<u8>| {
        let screen = screens.last().map_or_else(String::new, |screen| {
            format!(", {}, picture {}", screen.name, screen.pictures.len())
        });
        [format!("in {part}{screen}: ").into_bytes(), log].concat()
    };
    match error {
        RecordError::Fault { reason, log } => RecordError::Fault {
            reason,
            log: place(log),
        },
        RecordError::Timeout { limit_ms, log } => RecordError::Timeout {
            limit_ms,
            log: place(log),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{ScreenCost, located};
    use crate::RecordError;

    #[test]
    fn an_error_names_the_screen_that_was_drawn() {
        let screens = [ScreenCost {
            name: "demo: mixer".to_owned(),
            pictures: vec![Vec::new(), Vec::new()],
        }];
        let log = b"sta".to_vec();
        let error = located(RecordError::Timeout { limit_ms: 9, log }, "demo", &screens);
        let text = error.to_string();
        assert!(
            text.contains("in demo, demo: mixer, picture 2: sta"),
            "{text}"
        );
    }
}
