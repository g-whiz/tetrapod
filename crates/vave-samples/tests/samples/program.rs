use std::{env, ffi::OsString, fs, path::PathBuf, process};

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
        arguments.extend(["in.wav", "out"].map(|name| self.0.join(name).into()));
        let mut output = Vec::new();
        run(&arguments, &mut output).map(|()| String::from_utf8(output).unwrap())
    }

    fn write(&self, samples: &[f64]) {
        fs::write(self.0.join("in.wav"), wav(44_100, 1, 16, samples)).unwrap();
    }

    fn output(&self) -> Option<Vec<u8>> {
        fs::read(self.0.join("out")).ok()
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
    assert_eq!(three_bit::check(&directory.output().unwrap()), Ok(11_110));

    let printed = directory.run(&["--bits", "4", "--rate", "16000"]).unwrap();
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
    assert!(matches!(directory.run(&[]), Err(Error::File(_))));
    directory.write(&vec![0.0; 44_100]);
    assert!(matches!(directory.run(&[]), Err(Error::Silence)));
    assert_eq!(directory.output(), None);
}
