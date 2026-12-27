//! The strip with tetrapods and waves at the lower edge of the overview.

use vave_dsp::SteadySine;

use crate::{
    Time,
    canvas::{Area, Canvas, Sprite},
    tetrapods, theme,
};

/// The first row that belongs to the strip.
pub(crate) const TOP: i16 = 219;
/// The row under the spray, where the water always covers it.
const SPRAY_END: i16 = 234;

/// The left column, the upper row, the picture, and whether it is mirrored, for each tetrapod
/// from the left to the right.
static TETRAPODS: [(i16, i16, &Sprite, bool); 8] = [
    (-6, 221, &tetrapods::LEANING, false),
    (25, 220, &tetrapods::UPRIGHT, false),
    (56, 222, &tetrapods::LYING, true),
    (87, 220, &tetrapods::STANDING, false),
    (119, 221, &tetrapods::SPREAD, true),
    (150, 220, &tetrapods::LEANING, true),
    (181, 221, &tetrapods::UPRIGHT, true),
    (213, 220, &tetrapods::STANDING, false),
];

/// The time between two moves of the water, and between two moves of quiet water.
const MOVE_MILLIS: u32 = 40;
const QUIET_MILLIS: u32 = 4 * MOVE_MILLIS;

const COLUMNS: usize = 240;
/// The columns that the sound passes in one move, on its way from the left to the right.
const GROUP: u16 = 16;
const GROUP_COLUMNS: usize = GROUP as usize;
const GROUPS: usize = COLUMNS / GROUP_COLUMNS;

/// The loudness of the highest waves.
const FULL: u8 = 128;
/// The loudness from which on the waves have foam, and from which on a hit throws up spray.
const FOAM: u8 = 58;
const HIT: u8 = 64;

/// The hits whose spray is in the air together, and the most drops of one.
const SPLASHES: usize = 4;
const DROPS: usize = 14;
/// The moves after which the spray of a hit has come down everywhere.
const SPLASH_MOVES: u8 = 26;

/// Two sines of different lengths, whose sum is the surface of the water.
#[derive(Clone, Copy, Debug)]
struct Wave {
    /// How far a column is from the one before. 2 to the power of 32 is one turn.
    column: u32,
    /// How far quiet and loud water move in [`MOVE_MILLIS`].
    quiet: f32,
    loud: f32,
}

const TURN: f32 = 4_294_967_296.0;
const SWELL: Wave = Wave {
    column: 91_142_000,
    quiet: -0.02 * TURN,
    loud: -0.115 * TURN,
};
const RIPPLE: Wave = Wave {
    column: 35_977_000,
    quiet: 0.01 * TURN,
    loud: 0.035 * TURN,
};

#[derive(Clone, Copy, Debug)]
struct Splash {
    /// The moves since the hit.
    age: u8,
    loudness: u8,
    seed: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Drop {
    x: u8,
    y: u8,
    /// The width and the height, or 0 for a drop that is not in the air.
    size: u8,
}

/// The water, which moves with the loudness of the sound.
#[derive(Clone, Debug)]
pub(crate) struct Breakwater {
    moves: u32,
    /// The time of the last move.
    moved: Option<Time>,
    /// The loudness at the left edge of each group of columns and at the right edge of the
    /// display. The first one is the newest.
    loudness: [u8; GROUPS + 1],
    /// The phases of [`SWELL`] and of [`RIPPLE`] at the left edge.
    phases: [u32; 2],
    /// The row of the surface in each column.
    surface: [u8; COLUMNS],
    splashes: [Option<Splash>; SPLASHES],
    drops: [[Drop; DROPS]; SPLASHES],
}

impl Breakwater {
    pub(crate) const fn new() -> Self {
        Self {
            moves: 0,
            moved: None,
            loudness: [0; GROUPS + 1],
            phases: [0; 2],
            surface: [235; COLUMNS],
            splashes: [None; SPLASHES],
            drops: [[Drop {
                x: 0,
                y: 0,
                size: 0,
            }; DROPS]; SPLASHES],
        }
    }

    /// Returns a number that changes with each move.
    pub(crate) const fn moves(&self) -> u32 {
        self.moves
    }

    /// Moves the water if it is time. `loudness` is that of the sound now, from 0 to 128. The
    /// waves are highest from half of full scale on, because a track is seldom louder.
    pub(crate) fn advance(&mut self, loudness: u8, now: Time) {
        let loudness = loudness.saturating_mul(2).min(FULL);
        let is_quiet = loudness == 0
            && self.loudness.iter().all(|loudness| *loudness == 0)
            && self.splashes.iter().all(Option::is_none);
        let (wait, moves) = if is_quiet {
            (QUIET_MILLIS, 4.0)
        } else {
            (MOVE_MILLIS, 1.0)
        };
        if self
            .moved
            .is_some_and(|moved| now.millis_since(moved) < wait)
        {
            return;
        }
        self.moved = Some(now);
        self.moves = self.moves.wrapping_add(1);
        let before = self.loudness[0];
        self.loudness.copy_within(..GROUPS, 1);
        self.loudness[0] = loudness;
        for (phase, wave) in self.phases.iter_mut().zip([SWELL, RIPPLE]) {
            let distance =
                between(wave.quiet, wave.loud, f32::from(loudness) / f32::from(FULL)) * moves;
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a move is less than half a turn"
            )]
            let distance = distance as i32;
            *phase = phase.wrapping_add_signed(distance);
        }
        self.raise_surface();
        self.move_spray(loudness, before);
    }

    fn raise_surface(&mut self) {
        let edges = self.loudness.array_windows::<2>();
        let groups = self.surface.as_chunks_mut::<GROUP_COLUMNS>().0.iter_mut();
        let [mut swell, mut ripple] = self.phases;
        for (group, [left, right]) in groups.zip(edges) {
            let mut swells = SteadySine::new(swell, SWELL.column);
            let mut ripples = SteadySine::new(ripple, RIPPLE.column);
            let step = (f32::from(*right) - f32::from(*left)) / f32::from(GROUP * u16::from(FULL));
            let mut loudness = f32::from(*left) / f32::from(FULL);
            for row in group {
                let height = (1.0 + 5.5 * loudness) * (0.5 + 0.5 * swells.advance())
                    + 0.7 * ripples.advance();
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "the waves stay between the rows 228 and 237"
                )]
                let surface = (236.5 - height) as u8;
                *row = surface;
                loudness += step;
            }
            swell = swell.wrapping_add(SWELL.column * u32::from(GROUP));
            ripple = ripple.wrapping_add(RIPPLE.column * u32::from(GROUP));
        }
    }

    fn move_spray(&mut self, loudness: u8, before: u8) {
        for splash in &mut self.splashes {
            *splash = splash
                .map(|splash| Splash {
                    age: splash.age + 1,
                    ..splash
                })
                .filter(|splash| splash.age < SPLASH_MOVES);
        }
        let is_hit = loudness >= HIT && u16::from(loudness) * 4 > u16::from(before) * 5;
        if is_hit && let Some(free) = self.splashes.iter_mut().find(|splash| splash.is_none()) {
            *free = Some(Splash {
                age: 0,
                loudness,
                seed: self.moves,
            });
        }
        for (drops, splash) in self.drops.iter_mut().zip(&self.splashes) {
            for (drop, number) in drops.iter_mut().zip(0..) {
                *drop = splash.map_or_else(Drop::default, |splash| splash.drop(number));
            }
        }
    }
}

impl Splash {
    /// Returns where a drop is now. The hit throws it up when its wave passes the column. The
    /// time counts in 1/400 s, in which the wave passes one column.
    fn drop(self, number: u32) -> Drop {
        let loudness = i32::from(self.loudness);
        if i32::try_from(number).is_ok_and(|number| number >= 5 + 9 * loudness / 128) {
            return Drop::default();
        }
        let word = scattered(self.seed.wrapping_mul(64).wrapping_add(number));
        let part = |shift: u32, count: u32| ((word >> shift & 0xff) * count) >> 8;
        let within = |shift: u32, count: u32| i32::try_from(part(shift, count)).unwrap_or(0);
        let column = 6 + within(0, 228);
        let time = i32::from(self.age) * 16 - column;
        let speed = (35 + within(8, 40)) * (77 + 51 * loudness / 128) / 128;
        let x = column + (within(16, 36) - 14) * time / 400;
        let y = 230 - speed * time / 400 + 190 * time * time / 160_000;
        let is_visible = time >= 0 && (TOP.into()..SPRAY_END.into()).contains(&y);
        match (u8::try_from(x), u8::try_from(y)) {
            (Ok(x), Ok(y)) if is_visible => Drop {
                x,
                y,
                size: if part(24, 5) < 2 { 2 } else { 1 },
            },
            _ => Drop::default(),
        }
    }
}

/// Mixes the bits of a number, so that neighbours look unrelated.
const fn scattered(number: u32) -> u32 {
    let mixed = (number ^ number >> 15).wrapping_mul(0x2c1b_3c6d);
    let mixed = (mixed ^ mixed >> 12).wrapping_mul(0x297a_2d39);
    mixed ^ mixed >> 15
}

fn between(low: f32, high: f32, part: f32) -> f32 {
    low + (high - low) * part
}

pub(crate) fn draw(canvas: &mut Canvas<'_>, breakwater: &Breakwater) {
    /// The highest row that a wave reaches.
    const WATER_TOP: i16 = 228;
    if !canvas.shows(TOP, 240 - TOP) {
        return;
    }
    for (x, y, sprite, is_mirrored) in &TETRAPODS {
        canvas.sprite(sprite, (*x, *y), *is_mirrored);
    }
    let is_loud = |loudness: &u8| *loudness > FOAM;
    let (mut surface, mut x) = (&breakwater.surface[..], 0);
    for groups in breakwater
        .loudness
        .chunk_by(|left, right| is_loud(left) == is_loud(right))
    {
        let crest = if groups.first().is_some_and(is_loud) {
            theme::FOAM
        } else {
            theme::WATER_EDGE
        };
        let columns = surface.len().min(groups.len() * GROUP_COLUMNS);
        let (part, rest) = surface.split_at(columns);
        let width = i16::try_from(columns).unwrap_or_default();
        let water = Area::new(x, WATER_TOP, width, 240 - WATER_TOP);
        canvas.ground(water, part, crest, theme::WATER);
        (surface, x) = (rest, x + width);
    }
    for drop in breakwater.drops.as_flattened() {
        if drop.size > 0 {
            let (x, y, size) = (drop.x.into(), drop.y.into(), drop.size.into());
            canvas.fill(Area::new(x, y, size, size), theme::FOAM);
        }
    }
}
