use vave_panel::{COLUMNS, Changes, Inputs, KNOBS, Lights, SWITCHES, Shift};

type Columns = [u8; COLUMNS];

const PLAY: usize = 39;
/// The numbers of the switches in the rows 1 to 4 of each column, copied from `FM1_KEYMAP` in
/// `boards/fm1/fm1_input.h` of felucca-bsp at commit `5e54988`. There the buttons have the
/// numbers 0 to 13, and the keys follow.
const KEYMAP: [[i8; COLUMNS]; 4] = [
    [5, 11, 4, 10, 3, 9, 2, 8, -1, -1, -1],
    [34, 35, 36, 37, 38, 40, 39, 13, 7, 6, 12],
    [23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33],
    [0, 1, 15, 14, 17, 16, 19, 18, 20, 21, 22],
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

/// Returns the column and the row of the contact of a switch.
fn contact(switch: usize) -> (usize, u8) {
    let number = if switch < 27 {
        switch + 14
    } else {
        switch - 27
    };
    let number = i8::try_from(number).unwrap();
    let mut rows = (1..).zip(&KEYMAP);
    rows.find_map(|(row, numbers)| {
        let column = numbers.iter().position(|other| *other == number)?;
        Some((column, row))
    })
    .unwrap()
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
fn each_light_is_at_the_contact_of_its_switch() {
    for number in (0..SWITCHES).filter(|number| *number != PLAY) {
        assert_eq!(position(number), contact(number), "switch {number}");
    }
}

#[test]
fn the_buttons_come_before_the_keys() {
    let changes = Changes {
        pressed: 1 << 26 | 1 << 2 | 1 << 40,
        released: 1 << 27 | 1,
        ..Changes::default()
    };
    let expected = [(27, false), (40, true), (0, false), (2, true), (26, true)];
    assert!(changes.switches().eq(expected));
    assert_eq!(Changes::default().switches().next(), None);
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

/// The last groups are a contact that bounces, and clicks of which the sweeps miss a state, to
/// the right and to the left.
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
        assert_eq!(sum(&[2, 3, 1, 0, 3, 1, 0, 2, 1, 0]), clicks(-3));
    }
}

/// Returns the clicks of the last knob at each of some states, which last some sweeps each.
fn clicks(inputs: &mut Inputs, states: &[(u8, usize)]) -> Vec<i8> {
    let mut columns = [0; COLUMNS];
    let sweeps = states
        .iter()
        .map(|(state, sweeps)| {
            turn(&mut columns, 6, *state);
            (0..*sweeps).map(|_| inputs.sweep(&columns).turns[6]).sum()
        })
        .collect();
    sweeps
}

/// The pause counts from the sweep after the last change.
#[test]
fn a_knob_that_starts_between_two_clicks_learns_its_rest() {
    let mut inputs = Inputs::default();
    let states = [
        (1, 1),
        (3, 1),
        (2, 1),
        (0, 901),
        (1, 1),
        (3, 1),
        (2, 1),
        (0, 1),
    ];
    assert_eq!(clicks(&mut inputs, &states), [0, 0, 0, 0, 0, 0, 0, 1]);
}

#[test]
fn shorter_pauses_between_two_clicks_leave_the_rest_where_it_was() {
    let mut inputs = Inputs::default();
    let states = [(0, 1), (1, 900), (3, 900), (2, 900), (0, 1)];
    assert_eq!(clicks(&mut inputs, &states), [0, 0, 0, 0, 1]);
}

/// The knob turns a click to the right, pauses, jumps over a state, and turns back to the left.
#[test]
fn a_jump_goes_on_in_the_last_direction_only_soon_after_a_click() {
    for (pause, count) in [(19, 0), (20, -1)] {
        let mut inputs = Inputs::default();
        let turn = [(0, 1), (1, 1), (3, 1), (2, 1), (0, 1), (0, pause)];
        assert_eq!(clicks(&mut inputs, &turn), [0, 0, 0, 0, 1, 0]);
        let jump = [(3, 1), (1, 1), (0, 1)];
        assert_eq!(clicks(&mut inputs, &jump), [0, 0, count], "{pause} sweeps");
    }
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
