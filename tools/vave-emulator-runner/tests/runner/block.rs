use vave_emulator_runner::{BlockError, check_block};

const PARAMETERS: usize = 0x1e0;
const CLOCK_TICKS: usize = 0x1f0;
const CORE: usize = 0x2e0;
const CORE_END: usize = 0x12e0;
const RELEASE: [u32; 3] = [0, 30, 0];
const TEST: [u32; 3] = [300, 30, 1];

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn table() -> [u32; 13] {
    let entry = |index: u32| 0x0200_0434 + 2 * index;
    [
        u32::from_le_bytes(*b"VBRC"),
        2,
        128,
        entry(0),
        entry(1),
        entry(2),
        entry(3),
        entry(4),
        entry(5),
        entry(6),
        entry(7),
        entry(8),
        entry(9),
    ]
}

fn core(table: [u32; 13]) -> Vec<u8> {
    let mut core = bytes(&table);
    core.extend([0x5a; 100]);
    core
}

fn image(core: &[u8], parameters: [u32; 3]) -> Vec<u8> {
    let mut image = vec![0; CORE_END + 64];
    image[PARAMETERS..PARAMETERS + 12].copy_from_slice(&bytes(&parameters));
    image[CLOCK_TICKS..CLOCK_TICKS + 4].copy_from_slice(&bytes(&[2458]));
    image[CORE..CORE + core.len()].copy_from_slice(core);
    image
}

fn table_error(table: [u32; 13]) -> String {
    let core = core(table);
    match check_block(&image(&core, RELEASE), &image(&core, TEST), &core).unwrap_err() {
        BlockError::Table { reason } => reason,
        error => panic!("{error}"),
    }
}

#[test]
fn the_same_core_with_the_parameters_of_each_build_passes() {
    let core = core(table());
    assert_eq!(
        check_block(&image(&core, RELEASE), &image(&core, TEST), &core),
        Ok(())
    );
}

#[test]
fn a_changed_byte_anywhere_in_the_place_of_the_core_is_found() {
    let core = core(table());
    let (release, test) = (image(&core, RELEASE), image(&core, TEST));
    for offset in [CORE, CORE + 70, CORE + core.len(), CORE_END - 1] {
        let mut changed = test.clone();
        changed[offset] ^= 1;
        let address = 0x0200_0120 + u32::try_from(offset).unwrap();
        for (images, build) in [
            ([&release, &changed], "test"),
            ([&changed, &test], "release"),
        ] {
            assert_eq!(
                check_block(images[0], images[1], &core),
                Err(BlockError::Core { build, address })
            );
        }
    }
}

#[test]
fn a_build_without_the_core_or_cut_off_inside_it_is_rejected() {
    let core = core(table());
    let (release, test) = (image(&core, RELEASE), image(&core, TEST));
    assert!(matches!(
        check_block(&image(&[], RELEASE), &test, &core),
        Err(BlockError::Core { .. })
    ));
    assert_eq!(
        check_block(&release[..CORE_END - 1], &test, &core),
        Err(BlockError::Truncated)
    );
}

#[test]
fn the_parameters_of_the_other_build_are_rejected() {
    let core = core(table());
    let (release, test) = (image(&core, RELEASE), image(&core, TEST));
    assert_eq!(
        check_block(&test, &test, &core),
        Err(BlockError::Parameters {
            build: "release",
            expected: RELEASE,
            found: TEST,
        })
    );
    assert_eq!(
        check_block(&release, &release, &core),
        Err(BlockError::Parameters {
            build: "test",
            expected: TEST,
            found: RELEASE,
        })
    );
}

#[test]
fn another_number_of_clock_ticks_in_either_build_is_rejected() {
    let core = core(table());
    let (release, test) = (image(&core, RELEASE), image(&core, TEST));
    for found in [2457, 2459, 2185, 32_768] {
        let change = |image: &[u8]| {
            let mut image = image.to_vec();
            image[CLOCK_TICKS..CLOCK_TICKS + 4].copy_from_slice(&bytes(&[found]));
            image
        };
        for (release, test, build) in [
            (change(&release), test.clone(), "release"),
            (release.clone(), change(&test), "test"),
        ] {
            assert_eq!(
                check_block(&release, &test, &core),
                Err(BlockError::ClockTicks { build, found })
            );
        }
    }
}

#[test]
fn each_wrong_field_of_the_table_is_named() {
    for (index, value, name) in [
        (0, 0, "marker"),
        (1, 1, "version"),
        (2, 124, "state"),
        (3, 0x0200_0400, "entry point 0"),
        (4, 0x0200_0427, "entry point 1"),
        (5, 0x0200_1000, "entry point 2"),
        (12, 0x0200_0434, "entry point 9"),
    ] {
        let mut table = table();
        table[index] = value;
        let reason = table_error(table);
        assert!(reason.contains(name), "{reason}");
    }
}

#[test]
fn a_core_that_is_too_short_for_its_table_is_rejected() {
    for length in [0, 51] {
        let core = vec![0; length];
        let error = check_block(&image(&core, RELEASE), &image(&core, TEST), &core).unwrap_err();
        let expected = format!("the core has only {length} bytes");
        assert!(error.to_string().contains(&expected), "{error}");
    }
}

#[test]
fn a_core_that_is_longer_than_its_place_is_rejected() {
    let place = CORE_END - CORE;
    for (length, fits) in [(place, true), (place + 1, false)] {
        let mut core = core(table());
        core.resize(length, 0x5a);
        let whole = &core[..place];
        let result = check_block(&image(whole, RELEASE), &image(whole, TEST), &core);
        if fits {
            assert_eq!(result, Ok(()));
        } else {
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains(&format!("the core has {length} bytes")),
                "{error}"
            );
        }
    }
}
