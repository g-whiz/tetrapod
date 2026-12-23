use std::collections::HashSet;

use vave_kernels::{
    Kernel, Memory,
    cases::Case,
    record::{
        Cache, CaseNumber, Core, Counts, Input, Measurement, Mode, OtherCore, Placement, Record,
        Sequence, Times,
    },
};

const DEFAULT: Mode = Mode::new(
    Core::Cpu0,
    Placement::Flash,
    Input::FullScale,
    Cache::Warm,
    OtherCore::Idle,
);

fn modes_of(name: &str) -> Vec<Mode> {
    Case::all()
        .filter(|case| case.kernel().name() == name)
        .map(Case::mode)
        .collect()
}

fn digest(name: &str, mode: Mode) -> u32 {
    let case = Case::all()
        .find(|case| case.kernel().name() == name && case.mode() == mode)
        .unwrap();
    case.run(&mut Memory::new(), &mut |process| process())
}

#[test]
fn every_number_belongs_to_one_case_and_fits_into_a_record() {
    let mut seen = HashSet::new();
    for (case, number) in Case::all().zip(0..) {
        assert_eq!(case.number().number(), number);
        assert!(seen.insert(format!("{} {:?}", case.kernel().name(), case.mode())));
        let result = Record::Measurement(Measurement::new(
            Sequence::new(1).unwrap(),
            case.number(),
            case.mode(),
            Counts::new(1024, 0),
            Times::new(1, 2, 3).unwrap(),
            0,
        ));
        assert_eq!(Record::from_message(&result.to_message()), Ok(result));
    }
    let count = u16::try_from(seen.len()).unwrap();
    let last = Case::from_number(CaseNumber::new(count - 1).unwrap()).unwrap();
    assert_eq!(last.number().number(), count - 1);
    assert!(Case::from_number(CaseNumber::new(count).unwrap()).is_none());
}

#[test]
fn every_kernel_that_processes_blocks_has_a_case() {
    let mut memory = Memory::new();
    for kernel in Kernel::ALL {
        let mut processes_blocks = false;
        kernel.drive(&mut memory.engine(), &mut |_| processes_blocks = true);
        assert_eq!(
            !modes_of(kernel.name()).is_empty(),
            processes_blocks,
            "{}",
            kernel.name()
        );
    }
}

#[test]
fn only_the_whole_load_runs_beside_the_load() {
    let beside = |name| {
        modes_of(name)
            .into_iter()
            .filter(|mode| mode.other_core() == OtherCore::FullLoad)
            .count()
    };
    assert_eq!(["load", "mod-load", "load-cpu1"].map(beside), [4, 0, 0]);
    assert!(beside("filter") > 0);
    assert!(
        modes_of("load-cpu0")
            .iter()
            .all(|mode| mode.core() == Core::Cpu0)
    );
    assert!(
        modes_of("load-cpu1")
            .iter()
            .all(|mode| mode.core() == Core::Cpu1)
    );
}

#[test]
fn the_input_changes_the_digest_and_the_other_conditions_do_not() {
    let mode = |input, cache| Mode::new(Core::Cpu1, Placement::Ram, input, cache, OtherCore::Idle);
    let noise = digest("empty", DEFAULT);
    assert_eq!(digest("empty", mode(Input::FullScale, Cache::Cold)), noise);
    let silence = digest("empty", mode(Input::Silence, Cache::Warm));
    assert_ne!(silence, noise);
    assert_eq!(digest("empty", mode(Input::Tail, Cache::Warm)), silence);
}
