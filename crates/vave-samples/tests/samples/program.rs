use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    os::unix::fs::symlink,
    path::PathBuf,
    process::{self, Command},
};

use vave_dsp::{decoder::Speed, three_bit};
use vave_samples::{Error, run};

use crate::signal::{sine, wav};

/// A directory for the files of one test, which disappears with the value.
struct Directory(PathBuf);

impl Directory {
    fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("vave-samples-{}-{name}", process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn run(&self, options: &[&str]) -> Result<String, Error> {
        let mut arguments: Vec<OsString> = options.iter().map(OsString::from).collect();
        arguments.extend([self.input(), self.target()].map(OsString::from));
        let mut output = Vec::new();
        run(&arguments, &mut output).map(|()| String::from_utf8(output).unwrap())
    }

    fn input(&self) -> PathBuf {
        self.0.join("in.wav")
    }

    fn target(&self) -> PathBuf {
        self.0.join("out")
    }

    fn write(&self, samples: &[f64]) {
        fs::write(self.input(), wav(44_100, 1, 16, samples)).unwrap();
    }

    fn output(&self) -> Option<Vec<u8>> {
        fs::read(self.target()).ok()
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

#[test]
fn a_part_of_a_file_becomes_whole_blocks() {
    let directory = Directory::new("whole");
    directory.write(&sine(0.01, 0.25, 44_100));
    let printed = directory
        .run(&["--start", "0.25", "--end", "0.75"])
        .unwrap();
    assert!(
        printed.starts_with("samples = 11110\nrate = 22220.000 Hz\nbytes = 4224\ngain = 1"),
        "{printed}"
    );
    assert!(three_bit::Samples::new(&directory.output().unwrap(), 11_110).is_ok());

    let printed = directory
        .run(&["--force", "--bits", "4", "--rate", "16000"])
        .unwrap();
    assert!(printed.contains("samples = 16160\n"), "{printed}");
    assert_eq!(directory.output().unwrap().len(), 32 * 256);
}

#[test]
fn the_end_of_a_part_fades_and_its_start_does_not() {
    let directory = Directory::new("fade");
    directory.write(&vec![0.5; 44_100]);
    directory.run(&["--fade", "0.1"]).unwrap();
    let data = directory.output().unwrap();
    let mut output = vec![0.0; 22_220];
    let mut decoder = three_bit::Decoder::new(Speed::new(1.0).unwrap());
    decoder.render(&data, &mut output).unwrap();
    assert!(output[100..19_000].iter().all(|sample| *sample > 0.75));
    assert!((output[21_109] - output[10_000] / 2.0).abs() < 0.03);
    assert!(output[22_200..].iter().all(|sample| sample.abs() < 0.02));
}

#[test]
fn wrong_arguments_are_refused() {
    let directory = Directory::new("arguments");
    directory.write(&sine(0.01, 0.25, 44_100));
    for options in [
        &["--bits", "5"][..],
        &["--rate", "7999"],
        &["--rate", "NaN"],
        &["--shaping", "1"],
        &["--fade", "-1"],
        &["--start"],
        &["--unknown"],
        &["one-more-file"],
    ] {
        let result = directory.run(options);
        assert!(
            matches!(result, Err(Error::Usage)),
            "{options:?}: {result:?}"
        );
    }
    for options in [
        &["--start", "0.5", "--end", "0.4"][..],
        &["--end", "1.1"],
        &["--start", "2"],
        &["--end", "0.009"],
    ] {
        let result = directory.run(options);
        assert!(
            matches!(result, Err(Error::Part)),
            "{options:?}: {result:?}"
        );
    }
    assert_eq!(directory.output(), None);
}

#[test]
fn a_silent_part_and_a_missing_file_are_refused() {
    let directory = Directory::new("silence");
    assert!(matches!(directory.run(&[]), Err(Error::Read(..))));
    directory.write(&vec![0.0; 44_100]);
    assert!(matches!(directory.run(&[]), Err(Error::Silence)));
    assert_eq!(directory.output(), None);
}

#[test]
fn an_existing_file_is_replaced_only_by_force() {
    let directory = Directory::new("existing");
    directory.write(&sine(0.01, 0.25, 44_100));
    fs::write(directory.target(), "precious").unwrap();
    let result = directory.run(&[]);
    assert!(matches!(result, Err(Error::Exists(_))), "{result:?}");
    assert_eq!(directory.output().unwrap(), b"precious");
    directory.run(&["--force"]).unwrap();
    assert_eq!(directory.output().unwrap().len(), 44 * 192);

    fs::remove_file(directory.target()).unwrap();
    symlink("nowhere", directory.target()).unwrap();
    let result = directory.run(&[]);
    assert!(matches!(result, Err(Error::Exists(_))), "{result:?}");
}

#[test]
fn the_input_is_never_replaced() {
    let directory = Directory::new("same");
    directory.write(&sine(0.01, 0.25, 44_100));
    let content = fs::read(directory.input()).unwrap();
    let (input, target) = (directory.input(), directory.target());
    let link: [fn(&PathBuf, &PathBuf) -> io::Result<()>; 2] = [
        |from, to| symlink(from, to),
        |from, to| fs::hard_link(from, to),
    ];
    for link in link {
        link(&input, &target).unwrap();
        for options in [&[][..], &["--force"]] {
            let result = directory.run(options);
            assert!(matches!(result, Err(Error::SameFile(_))), "{result:?}");
        }
        fs::remove_file(&target).unwrap();
    }
    let same = ["--force".into(), input.clone().into(), input.into()];
    let result = run(&same, &mut Vec::new());
    assert!(matches!(result, Err(Error::SameFile(_))), "{result:?}");
    assert_eq!(fs::read(directory.input()).unwrap(), content);
}

#[test]
fn a_git_repository_has_to_ignore_the_samples() {
    let directory = Directory::new("git");
    directory.write(&sine(0.01, 0.25, 44_100));
    let mut git = Command::new("git");
    for (name, _) in env::vars().filter(|(name, _)| name.starts_with("GIT_")) {
        git.env_remove(name);
    }
    let status = git.args(["init", "--quiet"]).arg(&directory.0).status();
    assert!(status.unwrap().success());
    let result = directory.run(&[]);
    assert!(matches!(result, Err(Error::Tracked(_))), "{result:?}");
    assert_eq!(directory.output(), None);
    fs::write(directory.0.join(".gitignore"), "out\n").unwrap();
    directory.run(&[]).unwrap();
}

#[test]
fn a_short_sound_keeps_its_rate_with_padding() {
    let directory = Directory::new("short");
    directory.write(&sine(0.01, 0.25, 1499));
    let result = directory.run(&[]);
    assert!(
        matches!(result, Err(Error::Rate(rate)) if (14_800.0..14_900.0).contains(&rate)),
        "{result:?}"
    );
    assert_eq!(directory.output(), None);

    let printed = directory.run(&["--pad", "--fade", "0"]).unwrap();
    assert!(
        printed.starts_with("samples = 749\nrate = 22035.290 Hz\nbytes = 384\n"),
        "{printed}"
    );
    let data = directory.output().unwrap();
    let samples = three_bit::Samples::new(&data, 749).unwrap();
    let mut output = vec![0.0; 1010];
    let mut decoder = three_bit::Decoder::new(Speed::new(1.0).unwrap());
    decoder.render_samples(&samples, &mut output).unwrap();
    assert!(output[700..749].iter().any(|sample| sample.abs() > 0.5));
    assert_eq!(output[749..], [0.0; 261]);
}

#[test]
fn a_file_error_names_the_file_and_the_action() {
    let directory = Directory::new("names");
    let read = directory.run(&[]).unwrap_err().to_string();
    assert_eq!(read, format!("cannot read {}", directory.input().display()));

    directory.write(&sine(0.01, 0.25, 44_100));
    let target = directory.0.join("missing/out");
    let arguments = [directory.input().into(), target.clone().into()];
    let write = run(&arguments, &mut Vec::new()).unwrap_err().to_string();
    assert_eq!(write, format!("cannot write {}", target.display()));
}

/// An output that takes nothing.
struct Full;

impl Write for Full {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::StorageFull.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_full_output_is_told_apart_from_a_failed_file() {
    let directory = Directory::new("full");
    directory.write(&sine(0.01, 0.25, 44_100));
    let arguments = [directory.input().into(), directory.target().into()];
    let result = run(&arguments, &mut Full);
    assert!(matches!(result, Err(Error::Print(_))), "{result:?}");
    assert!(directory.output().is_some());
}

#[test]
fn help_is_printed_without_other_arguments() {
    let mut output = Vec::new();
    run(&["--help".into()], &mut output).unwrap();
    assert_eq!(output, vave_samples::USAGE.as_bytes());
}
