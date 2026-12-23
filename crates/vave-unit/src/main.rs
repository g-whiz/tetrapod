//! The command line of `vave-unit`.

#![forbid(unsafe_code)]

use std::{
    env,
    io::{self, Write as _},
    process::ExitCode,
};

use vave_unit::{Error, LinuxComputer, USAGE, run};

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let result = run(&arguments, &LinuxComputer::new(), &mut io::stdout().lock());
    match result {
        Ok(outcome) => ExitCode::from(outcome.exit_code()),
        Err(error) => {
            let usage = if matches!(error, Error::Usage) {
                USAGE
            } else {
                ""
            };
            let printed = write!(io::stderr(), "vave-unit: {error}\n{usage}");
            drop(printed);
            ExitCode::from(error.exit_code())
        }
    }
}
