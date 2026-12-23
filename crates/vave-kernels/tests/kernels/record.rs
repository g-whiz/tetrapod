use vave_kernels::record::{
    Cache, CaseNumber, Core, Counts, FieldError, Input, MESSAGE_LENGTH, Measurement, Mode,
    OtherCore, Placement, Record, RecordError, Sequence, Start, Times,
};

fn measurement(mode: Mode) -> Result<Record, FieldError> {
    Ok(Record::Measurement(Measurement::new(
        Sequence::new(300)?,
        CaseNumber::new(129)?,
        mode,
        Counts::new(1024, 3),
        Times::new(150, 160, 0xffff_ffff)?,
        0x8765_4321,
    )))
}

fn mode() -> Mode {
    Mode::new(
        Core::Cpu1,
        Placement::Ram,
        Input::Tail,
        Cache::Cold,
        OtherCore::FlashReads,
    )
}

/// Replaces the CRC of a message, as a sender does that has other fields.
fn sealed(mut message: [u8; MESSAGE_LENGTH]) -> [u8; MESSAGE_LENGTH] {
    let mut crc = 0xffff_u32;
    for byte in &message[5..38] {
        for bit in (0..8).rev() {
            let feedback = (crc >> 15 ^ u32::from(*byte) >> bit) & 1;
            crc = (crc << 1 & 0xffff) ^ (feedback * 0x1021);
        }
    }
    for (place, shift) in [(38, 14), (39, 7), (40, 0)] {
        message[place] = u8::try_from(crc >> shift & 0x7f).unwrap();
    }
    message
}

#[test]
fn a_measurement_has_the_documented_layout() {
    let message = measurement(mode()).unwrap().to_message();
    let expected = [
        &[0xf0, 0x7d, 0x56, 0x42, 0x25][..],
        &[1],
        &[2, 44],
        &[1, 1],
        &[1, 0b001_1011],
        &[0, 8, 0],
        &[0, 0, 3],
        &[0, 0, 0, 1, 22],
        &[0, 0, 0, 1, 32],
        &[15, 127, 127, 127, 127],
        &[8, 59, 21, 6, 33],
    ]
    .concat();
    assert_eq!(message[..38], expected);
    assert_eq!(message, sealed(message));
    assert_eq!(message[41], 0xf7);
}

#[test]
fn every_kind_of_record_survives_a_round_trip() {
    let mut records = vec![
        Record::NotReady,
        Record::Start(Start::new(0, 0, 0)),
        Record::Start(Start::new(2000, u32::MAX, 3201)),
    ];
    for core in [Core::Cpu0, Core::Cpu1] {
        for placement in [Placement::Flash, Placement::Ram] {
            for input in [Input::FullScale, Input::Silence, Input::Tail] {
                for cache in [Cache::Warm, Cache::Cold, Cache::HalfCold] {
                    for other in [OtherCore::Idle, OtherCore::FullLoad, OtherCore::FlashReads] {
                        let mode = Mode::new(core, placement, input, cache, other);
                        records.push(measurement(mode).unwrap());
                    }
                }
            }
        }
    }
    for record in records {
        let message = record.to_message();
        assert!(message[1..41].iter().all(|byte| *byte < 0x80));
        assert_eq!(Record::from_message(&message), Ok(record));
    }
}

#[test]
fn every_changed_bit_is_detected() {
    let message = measurement(mode()).unwrap().to_message();
    for place in 0..message.len() {
        for bit in 0..8 {
            let mut damaged = message;
            damaged[place] ^= 1 << bit;
            let expected = if (5..41).contains(&place) && bit < 7 {
                RecordError::Check
            } else {
                RecordError::Format
            };
            let error = Record::from_message(&damaged);
            assert_eq!(error, Err(expected), "bit {bit} of byte {place}");
        }
    }
}

#[test]
fn an_incomplete_or_longer_message_is_rejected() {
    let message = Record::NotReady.to_message();
    for length in 0..message.len() {
        let error = Record::from_message(&message[..length]);
        assert_eq!(error, Err(RecordError::Format), "{length} bytes");
    }
    let longer = [&message[..], &[0xf7]].concat();
    assert_eq!(Record::from_message(&longer), Err(RecordError::Format));
}

#[test]
fn a_field_without_a_meaning_is_rejected() {
    let good = measurement(mode()).unwrap().to_message();
    let changed = |changes: &[(usize, u8)]| {
        let mut message = good;
        for (place, value) in changes {
            message[*place] = *value;
        }
        Record::from_message(&sealed(message))
    };
    assert_eq!(changed(&[]), measurement(mode()).map_err(RecordError::from));
    let other_version = Err(RecordError::Version(2));
    assert_eq!(changed(&[(5, 2)]), other_version);
    assert_eq!(
        changed(&[(5, 2), (18, 16)]),
        other_version,
        "another layout"
    );
    let field = Err(RecordError::Field);
    assert_eq!(changed(&[(10, 2)]), field, "an unused bit of the mode");
    assert_eq!(changed(&[(11, 0b000_1100)]), field, "an unknown input");
    assert_eq!(changed(&[(11, 0b011_0000)]), field, "an unknown cache");
    let other_core = changed(&[(10, 1), (11, 0b100_0000)]);
    assert_eq!(other_core, field, "an unknown activity of the other core");
    assert_eq!(changed(&[(18, 16)]), field, "a time above 32 bits");
    assert_eq!(changed(&[(18, 15)]), field, "times out of order");
}

#[test]
fn fields_without_a_meaning_are_ignored() {
    let start = Record::Start(Start::new(2000, 7, 3201));
    for (record, unused) in [
        (
            Record::NotReady,
            [6, 7, 10, 11, 14, 17, 22, 27, 32, 37].as_slice(),
        ),
        (start, &[8, 9, 10, 11, 14, 17, 37]),
    ] {
        let mut message = record.to_message();
        for place in unused {
            message[*place] = 1;
        }
        assert_eq!(Record::from_message(&sealed(message)), Ok(record));
    }
}

#[test]
fn numbers_that_do_not_fit_are_refused_or_limited() {
    assert_eq!(
        Sequence::new(0).unwrap_err().to_string(),
        "number does not fit into a record"
    );
    assert!(Sequence::new(16_383).is_ok() && Sequence::new(16_384).is_err());
    assert!(CaseNumber::new(16_382).is_ok() && CaseNumber::new(16_383).is_err());
    assert!(Times::new(2, 1, 3).is_err() && Times::new(1, 3, 2).is_err());
    let counts = Counts::new(u32::MAX, 2_097_152);
    assert_eq!((counts.done(), counts.errors()), (2_097_151, 2_097_151));
}

#[test]
fn an_error_says_what_is_wrong() {
    let errors = [
        RecordError::Format,
        RecordError::Check,
        RecordError::Version(7),
        RecordError::Field,
    ];
    assert_eq!(
        errors.map(|error| error.to_string()),
        [
            "not a complete record",
            "wrong CRC",
            "unknown version 7",
            "field out of range"
        ]
    );
}
