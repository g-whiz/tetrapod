use vave_panel::{COLUMNS, Changes, Inputs, KNOBS, Lights, SWITCHES, Shift};

type Columns = [u8; COLUMNS];

const PLAY: usize = 39;
/// The column and the row of some switches as the board map of felucca-bsp gives them, with
/// the numbers of this crate: the first and the last key, OCT+, FX, HOME, and REC.
const KNOWN: [(usize, usize, u8); 6] = [
    (0, 3, 4),
    (26, 5, 2),
    (28, 1, 4),
    (29, 6, 1),
    (35, 7, 1),
    (40, 7, 2),
];
/// The rows and columns of the contacts of each knob.
const CONTACTS: [(u8, usize, usize); KNOBS] = [
    (0, 0, 1),
    (5, 0, 1),
    (0, 2, 3),
    (1, 8, 9),
    (0, 8, 9),
    (0, 6, 7),
    (0, 4, 5),
];

fn position(switch: usize) -> (usize, u8) {
    let mut lights = Lights::default();
    lights.set(switch, false);
    let before = lights;
    lights.set(switch, true);
    let mut found = (0..COLUMNS).filter_map(|column| {
        let new = lights.rows(column) & !before.rows(column);
        (new != 0).then(|| (column, u8::try_from(new.trailing_zeros()).unwrap()))
    });
    let position = found.next().unwrap();
    assert_eq!(found.next(), None);
    position
}

/// Returns the column and the row of a contact, which only for PLAY differ from those of the
/// light that `set` switches on.
fn contact(switch: usize) -> (usize, u8) {
    if switch == PLAY {
        (10, 2)
    } else {
        position(switch)
    }
}

fn turn(columns: &mut Columns, knob: usize, state: u8) {
    let (row, first, second) = CONTACTS[knob];
    for (column, bit) in [(first, state >> 1), (second, state & 1)] {
        columns[column] = columns[column] & !(1 << row) | bit << row;
    }
}

#[test]
fn one_more_bit_selects_the_next_column() {
    let mut registers = 0x1234_u16;
    let mut words = [0; COLUMNS];
    for column in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0, 1, 2] {
        let shift = Shift::into_column(column);
        for bit in (0..shift.bits).rev() {
            registers = registers << 1 | shift.word >> bit & 1;
        }
        assert_eq!(registers, shift.word, "column {column}");
        words[usize::from(column)] = registers;
    }
    assert_eq!(words[..3], [0xf7fe, 0xeffd, 0xfffb]);
    for (column, word) in words.iter().enumerate().skip(2) {
        assert_eq!(!word, 1 << column);
    }
}

#[test]
fn a_lost_bit_is_made_good_within_a_sweep() {
    let mut registers = 0xffff_u16;
    let mut select = |column: u8, lost: u32| {
        let shift = Shift::into_column(column);
        for bit in (lost..shift.bits).rev() {
            registers = registers << 1 | shift.word >> (bit - lost) & 1;
        }
        registers == shift.word
    };
    assert!(select(2, 0));
    assert!(!select(3, 1));
    let right: Vec<bool> = [4, 5, 6, 7, 8, 9, 10, 0, 1, 2]
        .map(|column| select(column, 0))
        .to_vec();
    assert_eq!(right[7..], [true; 3]);
}

#[test]
fn each_switch_has_a_place_of_its_own() {
    for (number, column, row) in KNOWN {
        assert_eq!(position(number), (column, row));
    }
    let mut contacts: Vec<_> = (0..SWITCHES).map(contact).collect();
    contacts.sort_unstable();
    contacts.dedup();
    assert_eq!(contacts.len(), SWITCHES);
    assert!(contacts.iter().all(|(_, row)| (1..5).contains(row)));
}

#[test]
fn play_is_green_or_red() {
    let mut lights = Lights::default();
    lights.set(PLAY, true);
    assert_eq!((lights.rows(8), lights.rows(10)), (0b10, 0));
    lights.set(PLAY, false);
    assert_eq!((lights.rows(8), lights.rows(10)), (0, 0b100));
    lights.set(SWITCHES, true);
    assert_eq!(
        (0..COLUMNS)
            .filter(|column| lights.rows(*column) != 0)
            .count(),
        1
    );
}

#[test]
fn every_switch_reports_its_own_number() {
    for number in 0..SWITCHES {
        let (column, row) = contact(number);
        let (mut inputs, mut columns) = (Inputs::default(), [0; COLUMNS]);
        columns[column] = 1 << row;
        assert_eq!(inputs.sweep(&columns), Changes::default());
        let pressed = Changes {
            pressed: 1 << number,
            ..Changes::default()
        };
        assert_eq!(inputs.sweep(&columns), pressed);
        assert_eq!(inputs.sweep(&columns), Changes::default());
        columns[column] = 0;
        for _ in 0..7 {
            assert_eq!(inputs.sweep(&columns), Changes::default());
        }
        assert_eq!(inputs.sweep(&columns).released, 1 << number);
    }
}

/// The last two groups are a contact that bounces, and clicks of which the sweeps miss a state.
#[test]
fn every_knob_counts_its_own_clicks_in_both_directions() {
    for knob in 0..KNOBS {
        let (mut inputs, mut columns) = (Inputs::default(), [0; COLUMNS]);
        let mut sum = |states: &[u8]| {
            states.iter().fold([0; KNOBS], |sum, state| {
                turn(&mut columns, knob, *state);
                let changes = inputs.sweep(&columns);
                assert_eq!((changes.pressed, changes.released), (0, 0));
                core::array::from_fn(|place| sum[place] + changes.turns[place])
            })
        };
        let clicks = |count| {
            let mut turns = [0; KNOBS];
            turns[knob] = count;
            turns
        };
        assert_eq!(sum(&[0, 1, 3, 2, 0]), clicks(1));
        assert_eq!(sum(&[2, 3, 1, 0]), clicks(-1));
        assert_eq!(sum(&[1, 0, 1, 0]), clicks(0));
        assert_eq!(sum(&[1, 3, 2, 0, 3, 2, 0, 1, 2, 0]), clicks(3));
    }
}

#[test]
fn a_knob_that_starts_between_two_clicks_learns_its_rest() {
    let (mut inputs, mut columns) = (Inputs::default(), [0; COLUMNS]);
    let mut sweep = |state| {
        turn(&mut columns, 6, state);
        inputs.sweep(&columns).turns[6]
    };
    for state in [1, 3, 2, 0] {
        assert_eq!(sweep(state), 0);
    }
    for _ in 0..900 {
        assert_eq!(sweep(0), 0);
    }
    assert_eq!([1, 3, 2, 0].map(&mut sweep), [0, 0, 0, 1]);
}

/// The filter of fm1-rust for the contacts of one switch, one sweep at a time.
#[derive(Clone, Copy, Default)]
struct Reference {
    held: bool,
    history: [bool; 8],
    next: usize,
}

impl Reference {
    fn sweep(&mut self, is_closed: bool) -> (bool, bool) {
        let previous = self.history[self.next.wrapping_sub(1) & 7];
        self.history[self.next] = is_closed;
        self.next = (self.next + 1) & 7;
        let was_held = self.held;
        self.held = (was_held || is_closed && previous) && self.history.contains(&true);
        (self.held && !was_held, was_held && !self.held)
    }
}

/// Each contact is mostly open, so that some stay open for eight sweeps.
#[test]
fn bouncing_switches_change_as_with_the_filter_of_the_source() {
    let mut inputs = Inputs::default();
    let mut references = [Reference::default(); SWITCHES];
    let mut random = 1_u32;
    let mut changes = 0;
    for _ in 0..20_000 {
        let mut columns = [0; COLUMNS];
        let mut expected = Changes::default();
        for (number, reference) in references.iter_mut().enumerate() {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            let is_closed = random.is_multiple_of(5);
            let (column, row) = contact(number);
            columns[column] |= u8::from(is_closed) << row;
            let (pressed, released) = reference.sweep(is_closed);
            expected.pressed |= u64::from(pressed) << number;
            expected.released |= u64::from(released) << number;
        }
        let found = inputs.sweep(&columns);
        assert_eq!(
            (found.pressed, found.released),
            (expected.pressed, expected.released)
        );
        changes += (found.pressed | found.released).count_ones();
    }
    assert!(changes > 1_000, "only {changes} changes");
}
