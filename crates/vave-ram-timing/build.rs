//! Links the program at its fixed address when it is built for the device.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    let directory = env!("CARGO_MANIFEST_DIR");
    println!("cargo::rerun-if-changed=layout.ld");
    println!("cargo::rerun-if-changed=src/entry.S");
    println!("cargo::rerun-if-changed=src/calibration.S");
    println!("cargo::rerun-if-env-changed=RAM_TIMING_MAP");
    println!("cargo::rustc-link-arg-bins=-T{directory}/layout.ld");
    if let Ok(map) = std::env::var("RAM_TIMING_MAP") {
        println!("cargo::rustc-link-arg-bins=-Map={map}");
    }
}
