use vave_panel::{PROGRAMMING_COMMANDS, START_UP, Step, Steps};

/// The published start-up, written down by command and apart from the stream.
const PUBLISHED: [(u8, &str); 19] = [
    (0x01, ""),
    (0x28, ""),
    (0x11, ""),
    (0xb2, "0c 0c 0c 00 33"),
    (0xb7, "56"),
    (0xbb, "18"),
    (0xc0, "2c"),
    (0xc2, "01"),
    (0xc3, "1f"),
    (0xc4, "20"),
    (0xc6, "0f"),
    (0xd0, "a6 a1"),
    (0xe0, "d0 0d 14 0b 0b 07 3a 44 50 08 13 13 2d 32"),
    (0xe1, "d0 0d 14 0b 0b 07 3a 44 50 08 13 13 2d 32"),
    (0x36, "00"),
    (0x3a, "55"),
    (0xe7, "00"),
    (0x51, "ff"),
    (0x21, ""),
];
const LAST: u8 = 0x13;
const WAITS: [(u8, u8); 3] = [(0x01, 150), (0x28, 100), (0x11, 120)];

#[test]
fn the_start_up_is_the_published_one() {
    let mut steps = Steps::new(START_UP);
    for (command, data) in PUBLISHED.into_iter().chain([(LAST, "")]) {
        let bytes: Vec<u8> = data
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).unwrap())
            .collect();
        let data = bytes.as_slice();
        assert_eq!(steps.next(), Some(Step::Send { command, data }));
        if let Some((_, millis)) = WAITS.iter().find(|(before, _)| *before == command) {
            assert_eq!(steps.next(), Some(Step::Wait(*millis)));
        }
    }
    assert_eq!(steps.next(), None);
}

#[test]
fn the_steps_cover_the_whole_stream() {
    let bytes: usize = Steps::new(START_UP)
        .map(|step| match step {
            Step::Send { data, .. } => 2 + data.len(),
            Step::Wait(_) => 3,
        })
        .sum();
    assert_eq!(bytes, START_UP.len());
}

#[test]
fn a_command_that_programs_permanent_memory_ends_the_steps() {
    for command in PROGRAMMING_COMMANDS {
        let stream = [0x21, 0, command, 1, 0x29, 0x13, 0];
        let steps: Vec<_> = Steps::new(&stream).collect();
        let before = Step::Send {
            command: 0x21,
            data: &[],
        };
        assert_eq!(steps, [before], "{command:#x}");
    }
}

#[test]
fn a_stream_that_is_cut_off_ends_without_a_partial_step() {
    let whole = Steps::new(START_UP).count();
    for length in 0..START_UP.len() {
        let steps: Vec<_> = Steps::new(&START_UP[..length]).collect();
        assert!(steps.len() < whole, "{length}");
        assert!(Steps::new(START_UP).zip(steps).all(|(all, cut)| all == cut));
    }
}
