//! The functions in assembly, in the order of their cases.

use vave_ram_timing::{CASES, Work};

/// Declares the functions of `calibration.S`, which do nothing on the host.
macro_rules! functions {
    ($($name:ident,)+) => {
        #[cfg(target_os = "none")]
        #[expect(
            unsafe_code,
            reason = "the functions are in assembly"
        )]
        // SAFETY: Each function takes nothing, returns nothing, follows the calling
        // convention of C, and writes only to a word of its own.
        unsafe extern "C" {
            $(safe fn $name();)+
        }

        $(
            #[cfg(not(target_os = "none"))]
            extern "C" fn $name() {}
        )+

        const NAMES: &[&str] = &[$(stringify!($name),)+];

        pub(crate) static FUNCTIONS: [extern "C" fn(); NAMES.len()] = [$($name,)+];
    };
}

functions! {
    calibrate_empty,
    calibrate_add,
    calibrate_constant,
    calibrate_empty_loop,
    calibrate_counted_loop,
    calibrate_branch_not_taken,
    calibrate_branch_taken,
    calibrate_load_word,
    calibrate_load_and_use,
    calibrate_load_and_other,
    calibrate_store,
    calibrate_float_add,
    calibrate_float_multiply,
    calibrate_float_multiply_add,
    calibrate_float_divide,
    calibrate_call,
    calibrate_branch_always,
    calibrate_branch_never,
    calibrate_branch_alternating,
    calibrate_branch_random,
    calibrate_known_cycles,
}

const _: () = {
    let mut index = 0;
    while index < CASES.len() {
        let is_calibration = matches!(CASES[index].work, Work::Calibration);
        assert!(is_calibration == (index < NAMES.len()));
        assert!(!is_calibration || belongs_to(NAMES[index], CASES[index].name));
        index += 1;
    }
};

/// Returns whether a function has the name of a case, with a prefix and with `_` for `-`.
const fn belongs_to(function: &str, case: &str) -> bool {
    const PREFIX: usize = "calibrate_".len();
    let (function, case) = (function.as_bytes(), case.as_bytes());
    if function.len() != PREFIX + case.len() {
        return false;
    }
    let mut index = 0;
    while index < case.len() {
        let expected = if case[index] == b'-' {
            b'_'
        } else {
            case[index]
        };
        if function[PREFIX + index] != expected {
            return false;
        }
        index += 1;
    }
    true
}
