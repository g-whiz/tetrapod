use vave_emulator_runner::{ResultsError, check_results};
use vave_kernels::{Kernel, Memory, RESULTS_END, RESULTS_START};

fn log_words() -> Vec<u32> {
    let mut words = RESULTS_START.to_vec();
    for kernel in Kernel::ALL {
        kernel.run(&mut Memory::new(), &mut |word| words.push(word));
    }
    words.extend(RESULTS_END);
    words
}

fn check(words: &[u32]) -> Result<(), ResultsError> {
    let log: Vec<u8> = b"a line\n\0"
        .iter()
        .copied()
        .chain(words.iter().flat_map(|word| word.to_le_bytes()))
        .collect();
    check_results(&log).map(|_| ())
}

#[test]
fn the_results_of_the_host_are_accepted() {
    check(&log_words()).unwrap();
}

#[test]
fn one_wrong_bit_in_any_kernel_is_rejected() {
    let words = log_words();
    let mut position = RESULTS_START.len();
    for expected_kernel in Kernel::ALL {
        let mut corrupt = words.clone();
        corrupt[position] ^= 1;
        let error = check(&corrupt).unwrap_err();
        assert!(
            matches!(error, ResultsError::Mismatch { kernel, index: 0, total: 1, .. } if kernel == expected_kernel.name()),
            "{expected_kernel:?} gave {error}"
        );
        expected_kernel.run(&mut Memory::new(), &mut |_| position += 1);
    }
}

#[test]
fn the_last_result_is_compared() {
    let mut words = log_words();
    let last = words.len() - RESULTS_END.len() - 1;
    words[last] ^= 1 << 31;
    let error = check(&words).unwrap_err();
    assert!(
        matches!(
            error,
            ResultsError::Mismatch {
                kernel: "nan",
                index: 7,
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn missing_and_surplus_results_are_rejected() {
    let words = log_words();
    let mut short = words.clone();
    short.remove(RESULTS_START.len());
    let mut long = words;
    long.insert(RESULTS_START.len(), 0);
    for words in [short, long] {
        let error = check(&words).unwrap_err();
        assert!(matches!(error, ResultsError::Count { .. }), "{error}");
    }
}

#[test]
fn a_log_without_both_markers_is_rejected() {
    let words = log_words();
    for part in [&words[1..], &words[..words.len() - 1], &[]] {
        assert_eq!(check(part), Err(ResultsError::Missing));
    }
}
