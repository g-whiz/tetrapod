//! Chooses the linker scripts of each device image when it is built for the
//! device, writes the one that puts the busiest functions into RAM, and
//! passes on the names of the features that are on.

use core::{error::Error, fmt::Write as _};
use std::{env, fs, path::Path};

/// The images and where the code of each one has to end in the flash window. The linker
/// script of `fm1` leaves the last third of the application area out by default. Those that
/// only the emulator runs may take all of it, and the firmware leaves the last 24 sectors to
/// the presets and the projects.
const CODE_ENDS: [(&str, u32); 3] = [
    ("vave-dsp-check", 0x020D_8000),
    ("vave-prototype", 0x020D_8000),
    ("vave-firmware", 0x020C_0000),
];

/// The file with the recorded breaks, which the release build holds.
const BREAKS: &str = "../../assets/breaks/breaks.bin";

/// The names of the functions that run from RAM in the test build, which can also start the
/// songs of the sound engine, in the one that writes a sector, and in every other build.
const TEST_RAM_CODE: &str = "ram-code.txt";
const SECTOR_RAM_CODE: &str = "ram-code-store-sector.txt";
const RELEASE_RAM_CODE: &str = "ram-code-release.txt";
/// The most bytes that these functions may take.
const RAM_CODE_BYTES: u32 = 92 * 1024;
/// What they have to leave free below the stacks of the first core.
const RESERVED_BYTES: u32 = 4 * 1024;
/// The crates whose functions may run from RAM, as their names appear in those of
/// functions. The recovery functions must not depend on a copy in RAM, so nothing
/// that the start or an interrupt calls belongs here.
const RAM_CODE_CRATES: [&str; 7] = [
    "8vave_dsp",
    "8vave_mod",
    "8vave_seq",
    "11vave_engine",
    "9vave_demo",
    "11vave_canvas",
    "7vave_ui",
];

/// Returns the features that Cargo has turned on, or `none`.
fn features() -> String {
    let mut names: Vec<_> = env::vars()
        .filter_map(|(name, _)| {
            let feature = name.strip_prefix("CARGO_FEATURE_")?;
            Some(feature.to_lowercase().replace('_', "-"))
        })
        .collect();
    names.sort();
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(",")
    }
}

/// Returns the linker script that moves the functions of `names`, which the file `list` holds,
/// into RAM. A name can also be that of a table in a static, which then leaves the cache for
/// constants to others.
///
/// The section lies as high as its largest size allows, because a call reaches 4 MiB and the
/// flash begins 3.5 to 4 MiB above the RAM. Higher code reaches more of the flash.
///
/// The section is not part of what the start-up code of `fm1` copies, because the watchdog
/// does not run yet at that time. The firmware copies it from `__ram_code_load` on to
/// `__ram_code_start`. A name that fits no function stops the link.
///
/// The routines of the flash driver come before the section in both memories. In RAM, the section
/// moves up behind them if they need the room, and a free word keeps the mark of their end out of
/// it. Without an address of its own in the flash, it would keep their distance in RAM also there.
fn ram_code_script(list: &str, names: &str, has_driver: bool) -> Result<String, String> {
    let (below, load, region) = if has_driver {
        (
            "ADDR(.vave_write) + SIZEOF(.vave_write) + 4",
            "AT(ALIGN(LOADADDR(.vave_write) + SIZEOF(.vave_write), 4)) ",
            "ram",
        )
    } else {
        ("__data_end", "", "ram AT> flash")
    };
    let most = RAM_CODE_BYTES + RESERVED_BYTES;
    let mut script = format!(
        "SECTIONS {{\n  .ram_code MAX(ALIGN({below}, 4), __interrupt_stack_end - {most}) : {load}ALIGN(4) {{\n"
    );
    for name in names.lines().filter(|line| !line.starts_with('#')) {
        let is_known = RAM_CODE_CRATES.iter().any(|start| name.starts_with(start));
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "_*".contains(letter);
        if !is_known || !name.chars().all(is_plain) {
            return Err(format!(
                "{list} holds {name:?}, which names no function that may run from RAM"
            ));
        }
        writeln!(
            script,
            "    __ram_code_mark = .;\n    *(.text._R*{name} .rodata._R*{name})\n    ASSERT(. > __ram_code_mark, \"{list} holds {name}, and the image holds no other function of this name\")"
        )
        .map_err(|error| error.to_string())?;
    }
    write!(
        script,
        "    . = ALIGN(4);
  }} > {region}
}} INSERT AFTER .data;
__ram_code_start = ADDR(.ram_code);
__ram_code_end = ADDR(.ram_code) + SIZEOF(.ram_code);
__ram_code_load = LOADADDR(.ram_code);
ASSERT(SIZEOF(.ram_code) <= {RAM_CODE_BYTES}, \"the code for RAM is too large\")
ASSERT(__ram_code_end + {RESERVED_BYTES} <= __interrupt_stack_end, \"the code for RAM leaves no reserve below the stacks\")
ASSERT(ADDR(.ram_code) >= __data_end, \"the start-up code would copy a part of the code for RAM\")
ASSERT((__ram_code_load & 3) == 0, \"the code for RAM does not start at a word in the flash\")
"
    )
    .map_err(|error| error.to_string())?;
    Ok(script)
}

fn main() -> Result<(), Box<dyn Error>> {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return Ok(());
    }
    println!("cargo::rustc-env=BUILD_FEATURES={}", features());
    let directory = env!("CARGO_MANIFEST_DIR");
    println!("cargo::rerun-if-changed=stacks.ld");
    let ram_code = if env::var_os("CARGO_FEATURE_STORE_SECTOR").is_some() {
        SECTOR_RAM_CODE
    } else if env::var_os("CARGO_FEATURE_RECOVERY_TEST").is_some() {
        TEST_RAM_CODE
    } else {
        RELEASE_RAM_CODE
    };
    println!("cargo::rerun-if-changed={ram_code}");
    let script = Path::new(&env::var("OUT_DIR")?).join("ram-code.ld");
    let list = Path::new(directory).join(ram_code);
    // The path could lead out of the commit that a flash exports.
    if fs::symlink_metadata(&list).is_ok_and(|file| !file.is_file()) {
        return Err(format!("{} is no regular file", list.display()).into());
    }
    let driver = ["CARGO_FEATURE_STORE", "CARGO_FEATURE_STORE_READ"];
    let has_driver = driver.map(env::var_os).iter().any(Option::is_some);
    let names = fs::read_to_string(&list)
        .map_err(|error| format!("cannot read {}: {error}", list.display()))?;
    fs::write(&script, ram_code_script(ram_code, &names, has_driver)?)
        .map_err(|error| format!("cannot write {}: {error}", script.display()))?;
    // The first script that names a section gets it, so this one comes before that of `fm1`.
    println!(
        "cargo::rustc-link-arg-bin=vave-firmware=-T{}",
        script.display()
    );
    // The test build has no recordings, but a table, which leaves its place to code this way.
    if ram_code == RELEASE_RAM_CODE {
        let size = fs::metadata(Path::new(directory).join(BREAKS))
            .map_err(|error| format!("cannot read {BREAKS}: {error}"))?
            .len();
        println!("cargo::rerun-if-changed={BREAKS}");
        println!("cargo::rerun-if-changed=breaks.ld");
        println!("cargo::rustc-link-arg-bin=vave-firmware=--defsym=__breaks_bytes={size}");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/breaks.ld");
    } else {
        println!("cargo::rerun-if-changed=table.ld");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/table.ld");
    }
    println!("cargo::rustc-link-arg-bins=-Tfm1.ld");
    if has_driver {
        println!("cargo::rerun-if-changed=../vave-hal/store.ld");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/../vave-hal/store.ld");
    }
    println!("cargo::rustc-link-arg-bins=-T{directory}/stacks.ld");
    for (image, end) in CODE_ENDS {
        println!("cargo::rustc-link-arg-bin={image}=--defsym=__fm1_assets_xip_end={end:#x}");
    }
    for script in ["../vave-recovery-core/layout.ld", "image.ld"] {
        println!("cargo::rerun-if-changed={script}");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/{script}");
    }
    Ok(())
}
