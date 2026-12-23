use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn vave_unit(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_vave-unit"))
        .args(arguments)
        .output()
        .expect("the program starts")
}

#[test]
fn the_program_prints_results_and_errors_apart() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("program");
    fs::write(&path, [0; 268]).expect("the test directory is writable");
    let decoded = vave_unit(&["records", path.to_str().expect("the path is text")]);
    assert_eq!(decoded.status.code(), Some(0));
    assert!(decoded.stdout.starts_with(b"boot_record = unknown\n"));
    assert_eq!(decoded.stderr, b"");

    let missing = vave_unit(&["records", "/tmp/none/records.bin"]);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(missing.stdout, b"");
    assert!(
        missing
            .stderr
            .starts_with(b"vave-unit: cannot read the dump: ")
    );
}

#[test]
fn wrong_arguments_print_the_usage_as_an_error() {
    let output = vave_unit(&["send"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout, b"");
    let text = String::from_utf8(output.stderr).expect("the usage is text");
    assert!(text.contains("\nusage: vave-unit COMMAND\n"));
}
