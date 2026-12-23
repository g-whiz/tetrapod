//! The command line of `vave-samples`.

#![forbid(unsafe_code)]

use core::error::Error as _;
use std::{
    env,
    io::{self, Write as _},
    process::ExitCode,
};

use vave_samples::{Error, USAGE, run};

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let Err(error) = run(&arguments, &mut io::stdout().lock()) else {
        return ExitCode::SUCCESS;
    };
    let cause = error
        .source()
        .map_or_else(String::new, |source| format!(": {source}"));
    let (usage, code) = match error {
        Error::Usage => (USAGE, 2),
        _ => ("", 1),
    };
    let printed = write!(io::stderr(), "vave-samples: {error}{cause}\n{usage}");
    drop(printed);
    ExitCode::from(code)
}
