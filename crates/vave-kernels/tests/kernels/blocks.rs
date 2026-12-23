use std::collections::HashSet;

use vave_kernels::{BLOCK_FRAMES, Kernel, LINE_SAMPLES, Memory};

fn empty() -> Kernel {
    Kernel::ALL
        .into_iter()
        .find(|kernel| kernel.name() == "empty")
        .unwrap()
}

#[test]
fn every_kernel_has_a_name_of_its_own_and_emits_results() {
    let mut names = HashSet::new();
    let mut memory = Memory::new();
    for kernel in Kernel::ALL {
        assert!(
            names.insert(kernel.name()),
            "{} is there twice",
            kernel.name()
        );
        let mut words = 0;
        kernel.run(&mut memory, &mut |_| words += 1);
        assert!(words > 0, "{} emits nothing", kernel.name());
    }
}

#[test]
fn the_empty_kernel_leaves_the_block_of_its_caller_as_it_is() {
    let mut calls = 0;
    let mut line = vec![0; LINE_SAMPLES];
    empty()
        .blocks()
        .unwrap()
        .run(line.as_mut_slice().try_into().unwrap(), &mut |process| {
            for level in [1.0, 0.5] {
                let (mut left, mut right) = ([level; BLOCK_FRAMES], [-level; BLOCK_FRAMES]);
                process(&mut left, &mut right);
                assert_eq!((left[7], right[7]), (level, -level));
                calls += 1;
            }
        });
    assert_eq!(calls, 2);
}

#[test]
fn a_kernel_gets_noise_at_full_scale_then_subnormal_numbers_and_then_silence() {
    let mut samples = Vec::new();
    empty().run(&mut Memory::new(), &mut |word| {
        samples.push(f32::from_bits(word));
    });
    let (loud, rest) = samples.split_at(6 * 2 * BLOCK_FRAMES);
    let (faint, silent) = rest.split_at(2 * BLOCK_FRAMES);
    assert!(loud.iter().any(|sample| sample.abs() > 0.99));
    assert!(faint.iter().filter(|sample| sample.is_subnormal()).count() > 200);
    assert_eq!(silent.len(), 3 * 2 * BLOCK_FRAMES);
    assert!(silent.iter().all(|sample| sample.to_bits() << 1 == 0));
}
