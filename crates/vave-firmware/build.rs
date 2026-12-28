//! Chooses the linker scripts of each device image when it is built for the
//! device, writes the one that puts functions of the sound engine into RAM, and
//! passes on the names of the features that are on.

use core::{error::Error, fmt::Write as _};
use std::{env, fs, path::Path};

/// The end of the application area in the flash window. The linker script of `fm1`
/// leaves the last third of this area out by default, and the image with the
/// results of all kernels needs it. So does the test build, which measures the sound engine
/// and both processors. The release build keeps the smaller limit.
const APPLICATION_END: u32 = 0x020D_8000;

/// The names of the functions that run from RAM.
const RAM_CODE: &str = "ram-code.txt";
/// The most bytes that these functions may take.
const RAM_CODE_BYTES: u32 = 92 * 1024;
/// What they have to leave free below the stacks, for the second core: 3 KiB for its two
/// stacks and 1 KiB for its data.
const SECOND_CORE_BYTES: u32 = 4 * 1024;
/// The crates whose functions may run from RAM, as their names appear in those of
/// functions. The recovery functions must not depend on a copy in RAM, so nothing
/// that the start or an interrupt calls belongs here.
const RAM_CODE_CRATES: [&str; 4] = ["8vave_dsp", "8vave_mod", "8vave_seq", "11vave_engine"];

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

/// Returns the linker script that moves the functions of `names` into RAM.
///
/// The section is not part of what the start-up code of `fm1` copies, because the watchdog
/// does not run yet at that time. The firmware copies it from `__ram_code_load` on to
/// `__ram_code_start`. A name that fits no function stops the link.
fn ram_code_script(names: &str) -> Result<String, String> {
    let mut script = "SECTIONS {\n  .ram_code : ALIGN(4) {\n".to_owned();
    for name in names.lines().filter(|line| !line.starts_with('#')) {
        let is_known = RAM_CODE_CRATES.iter().any(|start| name.starts_with(start));
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "_*".contains(letter);
        if !is_known || !name.chars().all(is_plain) {
            return Err(format!(
                "{RAM_CODE} holds {name:?}, which names no function of the sound engine"
            ));
        }
        writeln!(
            script,
            "    __ram_code_mark = .;\n    *(.text._R*{name})\n    ASSERT(. > __ram_code_mark, \"{RAM_CODE} holds {name}, and the image holds no other function of this name\")"
        )
        .map_err(|error| error.to_string())?;
    }
    write!(
        script,
        "    . = ALIGN(4);
  }} > ram AT> flash
}} INSERT AFTER .data;
__ram_code_start = ADDR(.ram_code);
__ram_code_end = ADDR(.ram_code) + SIZEOF(.ram_code);
__ram_code_load = LOADADDR(.ram_code);
ASSERT(SIZEOF(.ram_code) <= {RAM_CODE_BYTES}, \"the code for RAM is too large\")
ASSERT(__ram_code_end + {SECOND_CORE_BYTES} <= __interrupt_stack_end, \"the code for RAM leaves no room for the second core\")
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
    // Only the test build can start the songs of the sound engine. The first script that
    // names a section gets it, so this one comes before that of `fm1`.
    if env::var_os("CARGO_FEATURE_RECOVERY_TEST").is_some() {
        println!("cargo::rerun-if-changed={RAM_CODE}");
        let script = Path::new(&env::var("OUT_DIR")?).join("ram-code.ld");
        let list = Path::new(directory).join(RAM_CODE);
        // The path could lead out of the commit that a flash exports.
        if fs::symlink_metadata(&list).is_ok_and(|file| !file.is_file()) {
            return Err(format!("{} is no regular file", list.display()).into());
        }
        let names = fs::read_to_string(&list)
            .map_err(|error| format!("cannot read {}: {error}", list.display()))?;
        fs::write(&script, ram_code_script(&names)?)
            .map_err(|error| format!("cannot write {}: {error}", script.display()))?;
        println!(
            "cargo::rustc-link-arg-bin=vave-firmware=-T{}",
            script.display()
        );
    }
    println!("cargo::rustc-link-arg-bins=-Tfm1.ld");
    println!("cargo::rustc-link-arg-bins=-T{directory}/stacks.ld");
    let mut large_images = vec!["vave-dsp-check"];
    if env::var_os("CARGO_FEATURE_RECOVERY_TEST").is_some() {
        large_images.push("vave-firmware");
    }
    for image in large_images {
        println!(
            "cargo::rustc-link-arg-bin={image}=--defsym=__fm1_assets_xip_end={APPLICATION_END:#x}"
        );
    }
    for script in ["../vave-recovery-core/layout.ld", "image.ld"] {
        println!("cargo::rerun-if-changed={script}");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/{script}");
    }
    Ok(())
}
