use vave_recovery::{Path, Progress, Reports};

#[test]
fn a_look_takes_each_report_once() {
    let progress = Progress::default();
    assert_eq!(progress.take(), Reports::default());

    progress.report(Path::Audio);
    progress.report(Path::Audio);
    let audio = progress.take();
    assert_ne!(audio, Reports::default());
    assert_eq!(progress.take(), Reports::default());

    progress.report(Path::Usb);
    assert_ne!(progress.take(), audio);
}

#[test]
fn only_the_numbers_of_paths_name_a_path() {
    for path in Path::ALL {
        assert_eq!(Path::from_number(path.number()), Some(path));
    }
    for number in [3, 4, 0x100, u32::MAX] {
        assert_eq!(Path::from_number(number), None);
    }
}
