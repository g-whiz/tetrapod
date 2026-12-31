use std::collections::HashSet;

use fm1_isa::pi32v2_table::{FORMS, decode};
use vave_emulator_runner::{Cost, CostError, Meter, RecordError, largest_stages, measure_cost};
use vave_kernels::{Kernel, LOG_REGISTER, RESULTS_START, load::Stage};

/// Runs the instructions in a row, each with the distance to the one that runs
/// next, and returns their cost.
fn cost(instructions: &[(u64, u32)]) -> Cost {
    let mut meter = Meter::default();
    for (window, next) in instructions {
        let address = u32::try_from(window & 0xffff).unwrap() * 0x100;
        meter
            .add(address, address.wrapping_add(*next), || *window)
            .unwrap();
    }
    meter.take()
}

/// `[r0+0] = r1`
const STORE: (u64, u32) = (0x6081, 2);
/// `r1 = [r0+0]`
const LOAD: (u64, u32) = (0x6001, 2);
/// `r0 = [r0+0]`
const LOAD_ADDRESS: (u64, u32) = (0x6000, 2);
/// `r1 += r1`
const ADD: (u64, u32) = (0x1811, 2);
/// `r5 = r4`
const MOVE: (u64, u32) = (0x1645, 2);
/// `if (--r5 != 0) goto -6`
const LOOP_END: u64 = 0xfffd_ea05;

#[test]
fn instructions_cost_what_the_sources_measured() {
    assert_eq!(cost(&[MOVE; 10]).cycles(), [10, 10]);
    assert_eq!(cost(&[STORE; 10]).cycles(), [15, 21]);
    assert_eq!(cost(&[(LOOP_END, 4); 10]).cycles(), [10, 13]);
    assert_eq!(
        cost(&[(LOOP_END, 0_u32.wrapping_sub(2)); 10]).cycles(),
        [63, 100]
    );
    assert_eq!(cost(&[(LOOP_END, 40); 10]).cycles(), [75, 100]);
}

#[test]
fn the_calibrated_cost_is_what_an_fm1_took() {
    /// `r1 = 0x12345678`
    const LONG_CONSTANT: (u64, u32) = (0x1234_5678_ffc1, 6);
    let calibrated = |instruction| cost(&[instruction; 10]).calibrated_cycles();
    assert_eq!(calibrated(MOVE), 10);
    assert_eq!(calibrated(LONG_CONSTANT), 15);
    assert_eq!(calibrated(STORE), 20);
    assert_eq!(calibrated(LOAD), 20);
    assert_eq!(calibrated((LOOP_END, 4)), 10);
    assert_eq!(calibrated((LOOP_END, 0_u32.wrapping_sub(2))), 60);
    assert_eq!(calibrated((LOOP_END, 6)), 90);
    assert_eq!(cost(&[LOAD, ADD]).calibrated_cycles(), 3);
    assert_eq!(cost(&[LOAD_ADDRESS, LOAD]).calibrated_cycles(), 7);
}

#[test]
fn a_branch_to_itself_ends_a_loop() {
    let loop_of_one = cost(&[(LOOP_END, 0); 10]);
    assert_eq!(loop_of_one.cycles(), [63, 100]);
    assert_eq!(loop_of_one.calibrated_cycles(), 60);
}

#[test]
fn a_paired_float_instruction_costs_what_the_longer_of_both_costs() {
    /// `r4 = r10 * r6 (f)`
    const MULTIPLY: (u64, u32) = (0x46a2_e53f, 4);
    /// `r4 = r10 * r6 (f) #`
    const PAIRED_MULTIPLY: (u64, u32) = (0x46a2_f53f, 4);
    /// `r9 += r1 * r0 (f) #`
    const PAIRED_MULTIPLY_ADD: (u64, u32) = (0x9017_f53f, 4);
    assert_eq!(cost(&[MULTIPLY, LOAD]).cycles(), [3, 4]);
    assert_eq!(cost(&[PAIRED_MULTIPLY, LOAD]).cycles(), [2, 2]);
    assert_eq!(cost(&[PAIRED_MULTIPLY, STORE]).cycles(), [2, 2]);
    assert_eq!(cost(&[PAIRED_MULTIPLY_ADD, LOAD]).cycles(), [4, 4]);
    assert_eq!(cost(&[PAIRED_MULTIPLY, MOVE]).cycles(), [3, 3]);
    let pairs = [PAIRED_MULTIPLY, LOAD, PAIRED_MULTIPLY, STORE];
    assert_eq!(cost(&pairs).cycles(), [4, 4]);
}

#[test]
fn a_marked_addition_costs_nothing_only_beside_a_load_or_a_store() {
    /// `r3 += r3 #`
    const PAIRED_ADD: (u64, u32) = (0xd833, 2);
    assert_eq!(cost(&[PAIRED_ADD, LOAD]).calibrated_cycles(), 2);
    assert_eq!(cost(&[PAIRED_ADD, STORE]).calibrated_cycles(), 2);
    assert_eq!(cost(&[PAIRED_ADD, MOVE]).calibrated_cycles(), 2);
    assert_eq!(cost(&[PAIRED_ADD, MOVE]).cycles(), [2, 2]);
    assert_eq!(cost(&[PAIRED_ADD, PAIRED_ADD, MOVE]).calibrated_cycles(), 3);
}

#[test]
fn a_run_counts_each_cache_line_of_its_code_once() {
    let mut meter = Meter::default();
    for address in [0x0200_0120, 0x0200_0120, 0x0200_013e, 0x0200_0140] {
        meter.add(address, address + 2, || MOVE.0).unwrap();
    }
    assert_eq!(meter.code_lines(), 2);
    meter.forget_code_lines();
    assert_eq!(meter.code_lines(), 0);
    meter.add(0x0200_017e, 0x0200_0182, || LOOP_END).unwrap();
    assert_eq!(meter.code_lines(), 2);
}

#[test]
fn a_loaded_value_is_ready_one_cycle_after_its_load() {
    assert_eq!(cost(&[LOAD, ADD]).waits(), 1);
    assert_eq!(cost(&[LOAD, MOVE, ADD]).waits(), 0);
    assert_eq!(cost(&[LOAD, MOVE]).waits(), 0);
}

#[test]
fn a_loaded_address_is_ready_three_cycles_after_its_load() {
    assert_eq!(cost(&[LOAD_ADDRESS, LOAD]).waits(), 3);
    assert_eq!(cost(&[LOAD_ADDRESS, MOVE, LOAD]).waits(), 2);
}

#[test]
fn a_new_result_ends_the_wait_for_the_one_before() {
    /// `r4 = [r0+0]`
    const LOAD_FACTOR: (u64, u32) = (0x6004, 2);
    /// `r4 = r10 * r6 (f)`
    const MULTIPLY: (u64, u32) = (0x46a2_e53f, 4);
    /// `r1 = [r4+0]`
    const LOAD_BEHIND: (u64, u32) = (0x6041, 2);
    assert_eq!(cost(&[LOAD_FACTOR, LOAD_BEHIND]).waits(), 3);
    assert_eq!(cost(&[LOAD_FACTOR, MULTIPLY, LOAD_BEHIND]).waits(), 0);
}

#[test]
fn a_short_delay_does_not_hide_a_longer_one() {
    /// `r4 = r10 * r6 (f)`, which takes 2 cycles and has no delay.
    const MULTIPLY: (u64, u32) = (0x46a2_e53f, 4);
    assert_eq!(cost(&[LOAD_ADDRESS, MULTIPLY, LOAD]).waits(), 1);
}

#[test]
fn instructions_128_kib_apart_keep_their_own_costs() {
    let mut meter = Meter::default();
    let mut reads = 0;
    for _ in 0..3 {
        for (address, (window, length)) in [(0x0200_0120, STORE), (0x0202_0120, MOVE)] {
            let read = || {
                reads += 1;
                window
            };
            meter.add(address, address + length, read).unwrap();
        }
    }
    assert_eq!(reads, 2);
    assert_eq!(meter.take().calibrated_cycles(), 3 * 2 + 3);
}

#[test]
fn jumps_are_counted_with_the_registers_that_they_save() {
    /// `[--sp] = {r7-r4}`
    const SAVE: (u64, u32) = (0x0467, 2);
    /// `rts`
    const RETURN: (u64, u32) = (0x0080, 40);
    let cost = cost(&[SAVE, RETURN, MOVE]);
    assert_eq!(cost.instructions(), 3);
    assert_eq!(cost.jump_cycles(), 15);
}

#[test]
fn every_kind_of_return_costs_the_same() {
    for window in [0x0080, 0x0081, 0x0082, 0x0083] {
        assert_eq!(cost(&[(window, 40)]).jump_cycles(), 7, "{window:#06x}");
    }
}

/// The names in the table of instructions whose cost no source gives. An image that runs one
/// cannot be estimated.
const WITHOUT_COST: [&str; 43] = [
    "add4", "addadd", "addsub", "align16", "align24", "align8", "all", "alls", "any", "anys",
    "bkpt", "cmps", "copex", "flush", "flushinv", "gotoss", "hbkpt", "iflush", "mem", "mts0",
    "mts1", "mul2", "mul4", "pack", "packb", "pfetch", "rthw", "rtns", "rtss", "sad4", "sat8",
    "sevg", "sevl", "subadd", "subsub", "sum", "swi", "syscall", "trigger", "unpack4", "unpackb",
    "vsat16", "wfe",
];

#[test]
fn every_instruction_of_the_table_has_a_cost_or_is_refused_by_name() {
    let mut refused = HashSet::new();
    let mut accepted = HashSet::new();
    for form in FORMS {
        let name = form.entry.name.trim_start_matches("pi:");
        let head = name.split('.').next().unwrap();
        let head = if name.contains(".mem") { "mem" } else { head };
        let window = form.entry.match_;
        if !decode(window).is_some_and(|found| core::ptr::eq(found, form)) {
            continue;
        }
        let is_known = Meter::default().add(0x100, 0x100 + u32::from(form.entry.len), || window);
        if is_known.is_ok() {
            accepted.insert(head)
        } else {
            refused.insert(head)
        };
    }
    assert!(
        accepted.is_disjoint(&refused),
        "{:?}",
        accepted.intersection(&refused)
    );
    assert_eq!(refused, HashSet::from(WITHOUT_COST));
}

#[test]
fn an_unknown_instruction_is_an_error() {
    let error = Meter::default().add(0x0200_0120, 0x0200_0122, || 0xffff_ffff_ffff);
    assert!(error.unwrap_err().contains("0x02000120"));
}

#[test]
fn an_image_with_another_result_has_no_cost() {
    let mut image = vec![0xc0, 0xff];
    image.extend(LOG_REGISTER.to_le_bytes());
    for word in RESULTS_START.into_iter().chain([0x1234_5678]) {
        image.extend([0xc1, 0xff]);
        image.extend(word.to_le_bytes());
        image.extend([0x81, 0x60]);
    }
    image.extend([0xf7, 0x9f]);
    let kernel = Kernel::ALL[0].name();
    assert_eq!(
        measure_cost(&image, 5).unwrap_err(),
        CostError::Mismatch { kernel }
    );
}

#[test]
fn an_image_without_results_has_no_cost() {
    /// `1: goto 1b`
    const ENDLESS_LOOP: [u8; 2] = [0xf7, 0x9f];
    let error = measure_cost(&ENDLESS_LOOP, 5).unwrap_err();
    assert!(
        matches!(error, CostError::Run(RecordError::Timeout { .. })),
        "{error}"
    );
}

#[test]
fn a_stack_pointer_that_skips_the_reserve_is_found_without_a_write() {
    /// `ssp = 0x01c78000; sp = 0x01c7c000; sp = 0x01c77800; sp = 0x01c7c000; 1: goto 1b`
    const SKIP: [u8; 26] = [
        0xed, 0xff, 0x00, 0x80, 0xc7, 0x01, 0xee, 0xff, 0x00, 0xc0, 0xc7, 0x01, 0xee, 0xff, 0x00,
        0x78, 0xc7, 0x01, 0xee, 0xff, 0x00, 0xc0, 0xc7, 0x01, 0xf7, 0x9f,
    ];
    let error = measure_cost(&SKIP, 5).unwrap_err().to_string();
    assert!(error.contains("the main stack has fewer"), "{error}");
}

#[test]
fn the_largest_cost_of_each_stage_comes_from_any_block() {
    let moves = |count| cost(&vec![MOVE; count]);
    let slowest = [(Stage::Modulation, moves(90)), (Stage::Mix, moves(20))];
    let other = [(Stage::Modulation, moves(10)), (Stage::Mix, moves(30))];
    let one_more = [(Stage::Mix, moves(25)), (Stage::Delay, moves(5))];
    let largest = largest_stages([&slowest[..], &other, &one_more]);
    let expected = [(Stage::Modulation, 90), (Stage::Mix, 30), (Stage::Delay, 5)];
    assert_eq!(largest, expected);
}
