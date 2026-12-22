use vave_recovery::{MESSAGE_BYTES, SysExReader, sysex_bytes};

use crate::random::Random;

const MESSAGE: [u8; MESSAGE_BYTES] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];

fn read(bytes: &[u8]) -> Vec<[u8; MESSAGE_BYTES]> {
    let mut reader = SysExReader::new();
    bytes.iter().filter_map(|&byte| reader.push(byte)).collect()
}

/// Finds the messages in a stream by splitting it, without a state for each
/// byte.
fn messages_by_splitting(bytes: &[u8]) -> Vec<[u8; MESSAGE_BYTES]> {
    let stream: Vec<u8> = bytes.iter().copied().filter(|&byte| byte < 0xf8).collect();
    stream
        .split_inclusive(|&byte| byte == 0xf7)
        .filter_map(|part| {
            let start = part.iter().rposition(|&byte| byte == 0xf0)?;
            let message = <[u8; MESSAGE_BYTES]>::try_from(&part[start..]).ok()?;
            let [_, data @ .., end] = message;
            (end == 0xf7 && data.iter().all(|&byte| byte < 0x80)).then_some(message)
        })
        .collect()
}

#[test]
fn a_message_is_found_with_realtime_bytes_at_every_point() {
    for realtime in 0xf8..=0xff {
        let bytes: Vec<u8> = MESSAGE.iter().flat_map(|&byte| [byte, realtime]).collect();
        assert_eq!(read(&bytes), [MESSAGE]);
    }
}

#[test]
fn a_new_start_byte_drops_the_unfinished_message() {
    assert_eq!(read(&[&MESSAGE[..4], &MESSAGE].concat()), [MESSAGE]);
}

#[test]
fn any_other_status_byte_ends_a_message_early() {
    for status in 0x80..=0xf6 {
        if status == 0xf0 {
            continue;
        }
        for position in 1..MESSAGE.len() {
            let mut bytes = MESSAGE.to_vec();
            bytes.insert(position, status);
            assert!(read(&bytes).is_empty(), "{bytes:02x?}");
        }
    }
}

#[test]
fn a_message_of_another_length_is_dropped_whole() {
    for length in (2..40).filter(|&length| length != MESSAGE_BYTES) {
        let mut bytes = vec![0x11; length];
        bytes[0] = 0xf0;
        bytes[length - 1] = 0xf7;
        assert!(read(&bytes).is_empty(), "length {length}");
        bytes.extend(MESSAGE);
        assert_eq!(read(&bytes), [MESSAGE], "after length {length}");
    }
}

#[test]
fn a_random_stream_holds_the_messages_that_splitting_it_finds() {
    let mut random = Random::new(42);
    let mut found = 0;
    for _ in 0..2_000 {
        let bytes: Vec<u8> = (0..200)
            .map(|_| match random.below(12) {
                0 | 1 => 0xf0,
                2 | 3 => 0xf7,
                4 => 0xf8,
                5 => random.byte(),
                _ => random.byte() & 0x7f,
            })
            .collect();
        let messages = messages_by_splitting(&bytes);
        found += messages.len();
        assert_eq!(read(&bytes), messages, "{bytes:02x?}");
    }
    assert!(found > 1_000, "only {found} messages in all streams");
}

#[test]
fn a_packet_carries_the_bytes_that_its_code_index_says() {
    for cable in 0..16 {
        for index in 0..16_u8 {
            let packet = [(cable << 4) | index, 1, 2, 3];
            let expected: &[u8] = match index {
                0x4 | 0x7 => &[1, 2, 3],
                0x6 => &[1, 2],
                0x5 | 0xf => &[1],
                _ => &[],
            };
            assert_eq!(sysex_bytes(&packet), expected, "index {index:#x}");
        }
    }
}

#[test]
fn a_request_is_found_however_it_is_split_over_packets() {
    let request = [0xf0, 0x7d, 0x56, 0x42, 0x03, 0xf7];
    let splits: [&[[u8; 4]]; 4] = [
        &[[0x04, 0xf0, 0x7d, 0x56], [0x07, 0x42, 0x03, 0xf7]],
        &[
            [0x04, 0xf0, 0x7d, 0x56],
            [0x0f, 0xf8, 0, 0],
            [0x07, 0x42, 0x03, 0xf7],
        ],
        &[
            [0x0f, 0xf0, 0, 0],
            [0x0f, 0x7d, 0, 0],
            [0x0f, 0x56, 0, 0],
            [0x0f, 0x42, 0, 0],
            [0x0f, 0x03, 0, 0],
            [0x0f, 0xf7, 0, 0],
        ],
        &[
            [0x04, 0xf0, 0x7d, 0x56],
            [0x0f, 0x42, 0, 0],
            [0x06, 0x03, 0xf7, 0],
        ],
    ];
    for packets in splits {
        let mut reader = SysExReader::new();
        let found: Vec<_> = packets
            .iter()
            .flat_map(sysex_bytes)
            .filter_map(|&byte| reader.push(byte))
            .collect();
        assert_eq!(found, [request], "{packets:02x?}");
    }
}
