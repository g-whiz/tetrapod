use vave_unit::{Outcome, USAGE};

use crate::fake::Fake;

#[test]
fn wrong_arguments_send_nothing() {
    let cases: [&[&str]; 14] = [
        &[],
        &["send"],
        &["send", "f0222435 7ff7"],
        &["status", "extra"],
        &["keep-alive", "extra"],
        &["wait", "10"],
        &["count-blocks", "41"],
        &["test"],
        &["test", "10"],
        &["test", "panic", "panic"],
        &["download-mode", "7f"],
        &["records"],
        &["prove"],
        &["prove", "stop-main-loop"],
    ];
    for arguments in cases {
        let fake = Fake::healthy();
        assert_eq!(fake.fail(arguments), 2, "{arguments:?}");
        assert_eq!(fake.sent(), [[]; 0], "{arguments:?}");
    }
}

#[test]
fn help_is_printed_and_sends_nothing() {
    for argument in ["-h", "--help"] {
        let fake = Fake::healthy();
        let (result, output) = fake.run(&[argument]);
        assert_eq!(result.ok(), Some(Outcome::Done));
        assert_eq!(output, USAGE);
        assert_eq!(fake.sent(), [[]; 0]);
    }
}
