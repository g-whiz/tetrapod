use std::{
    fs,
    io::{ErrorKind, Read as _, Write as _},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

use vave_unit::{Computer as _, DownloadDevice, LinuxComputer, MidiDevice};

/// Makes an empty directory that stands for the root of a computer.
fn root(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if root.exists() {
        fs::remove_dir_all(&root).expect("the old directory can go");
    }
    fs::create_dir_all(&root).expect("the test directory is writable");
    root
}

fn write(path: &Path, text: &str) {
    let parent = path.parent().expect("a file is in a directory");
    fs::create_dir_all(parent).expect("the test directory is writable");
    fs::write(path, text).expect("the test directory is writable");
}

fn add_sound_device(root: &Path, usb: &str, name: &str) {
    let place = root
        .join("sys/devices")
        .join(usb)
        .join("interface/sound/card")
        .join(name);
    fs::create_dir_all(&place).expect("the test directory is writable");
    let class = root.join("sys/class/sound");
    fs::create_dir_all(&class).expect("the test directory is writable");
    symlink(place, class.join(name)).expect("the link is new");
}

fn add_usb_device(root: &Path, name: &str, vendor: &str, product: &str, number: &str) {
    let device = root.join("sys/bus/usb/devices").join(name);
    write(&device.join("idVendor"), vendor);
    write(&device.join("idProduct"), product);
    write(&device.join("devnum"), number);
}

#[test]
fn midi_devices_have_the_product_name_of_their_usb_device() {
    let root = root("midi");
    write(&root.join("sys/devices/usb1/product"), "Host Controller\n");
    write(&root.join("sys/devices/usb1/1-1/product"), "vave-breaker\n");
    add_sound_device(&root, "usb1/1-1", "midiC1D0");
    add_sound_device(&root, "usb1/1-1", "controlC1");
    add_sound_device(&root, "pci", "midiC2D0");
    let devices = LinuxComputer::below(&root).midi_devices();
    let path = root.join("dev/snd/midiC1D0");
    assert_eq!(
        devices.expect("the directory is readable"),
        [MidiDevice::new("vave-breaker".to_owned(), path)]
    );
}

#[test]
fn only_the_identifier_of_download_mode_counts() {
    let root = root("download");
    add_usb_device(&root, "1-1", "4c4a\n", "8057\n", "9\n");
    add_usb_device(&root, "1-2", "4c4a\n", "c755\n", "10\n");
    add_usb_device(&root, "1-3", "1209\n", "0001\n", "11\n");
    fs::create_dir(root.join("sys/bus/usb/devices/1-1:1.0")).expect("the directory is new");
    let devices = LinuxComputer::below(&root).download_devices();
    assert_eq!(
        devices.expect("the directory is readable"),
        [DownloadDevice::new("1-1 9".to_owned())]
    );
}

#[test]
fn a_computer_without_any_device_lists_none() {
    let computer = LinuxComputer::below(&root("none"));
    assert_eq!(computer.midi_devices().ok(), Some(Vec::new()));
    assert_eq!(computer.download_devices().ok(), Some(Vec::new()));
}

#[test]
fn an_open_device_reads_and_writes() {
    let path = root("open").join("midi");
    write(&path, "ab");
    let device = MidiDevice::new(String::new(), path.clone());
    let computer = LinuxComputer::below(Path::new("/tmp"));
    let mut port = computer.open(&device).expect("the file exists");
    let mut bytes = [0; 2];
    port.read_exact(&mut bytes).expect("the file has two bytes");
    port.write_all(b"cd").expect("the file is writable");
    assert_eq!(bytes, *b"ab");
    assert_eq!(fs::read(path).expect("the file exists"), b"abcd");
}

#[test]
fn a_read_from_an_open_device_does_not_wait() {
    let path = root("fifo").join("midi");
    let made = Command::new("mkfifo").arg(&path).status();
    assert!(made.expect("mkfifo starts").success());
    let device = MidiDevice::new(String::new(), path);
    let computer = LinuxComputer::below(Path::new("/tmp"));
    let mut port = computer.open(&device).expect("the pipe exists");
    let error = port.read(&mut [0]).expect_err("nobody has written");
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
}

#[test]
fn the_status_goes_below_the_first_absolute_directory() {
    let root = root("state-directory");
    let (state, home) = (root.join("state"), root.join("home"));
    let relative = || Some("relative".into());
    let choices = [
        (Some(state.clone().into()), Some(home.clone().into()), state),
        (
            relative(),
            Some(home.clone().into()),
            home.join(".local/state"),
        ),
        (None, Some(home.clone().into()), home.join(".local/state")),
    ];
    for (state, home, expected) in choices {
        LinuxComputer::below(&root)
            .with_state_directory(state, home)
            .store_status("text")
            .expect("the directory is writable");
        let path = expected.join("vave-breaker/status");
        assert_eq!(fs::read_to_string(&path).ok().as_deref(), Some("text"));
        fs::remove_file(path).expect("the status is there");
    }
    let nowhere = LinuxComputer::below(&root).with_state_directory(relative(), None);
    let error = nowhere.store_status("text").expect_err("there is no place");
    assert_eq!(error.kind(), ErrorKind::NotFound);
}

#[test]
fn another_process_that_still_writes_does_not_change_the_stored_status() {
    let root = root("shared-store");
    let directory = root.join("state/vave-breaker");
    fs::create_dir_all(&directory).expect("the test directory is writable");
    let mut other = fs::File::create(directory.join("status.part")).expect("the file is new");
    LinuxComputer::below(&root)
        .store_status("time = 1\n")
        .expect("the directory is writable");
    other
        .write_all(b"something else")
        .expect("the file is open");
    let stored = fs::read_to_string(directory.join("status"));
    assert_eq!(stored.expect("the status is stored"), "time = 1\n");
}

#[test]
fn a_stored_status_replaces_the_one_before() {
    let root = root("store");
    let computer = LinuxComputer::below(&root);
    for text in ["time = 1\n", "time = 2\n"] {
        computer
            .store_status(text)
            .expect("the directory is writable");
        let stored = fs::read_to_string(root.join("state/vave-breaker/status"));
        assert_eq!(stored.expect("the status is stored"), text);
    }
}

#[test]
fn a_status_that_cannot_be_stored_leaves_no_part_behind() {
    let root = root("failed-store");
    let directory = root.join("state/vave-breaker");
    fs::create_dir_all(directory.join("status/entry")).expect("the test directory is writable");
    LinuxComputer::below(&root)
        .store_status("time = 1\n")
        .expect_err("a directory with an entry is in the way");
    let entries = fs::read_dir(&directory).expect("the directory exists");
    let names: Vec<_> = entries.flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(names, ["status"]);
}
