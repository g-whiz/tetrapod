//! Chooses the linker scripts of each device image when it is built for the
//! device.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    println!("cargo::rustc-link-arg-bins=-Tfm1.ld");
    let directory = env!("CARGO_MANIFEST_DIR");
    for script in ["../vave-recovery-core/layout.ld", "image.ld"] {
        println!("cargo::rerun-if-changed={script}");
        println!("cargo::rustc-link-arg-bin=vave-firmware=-T{directory}/{script}");
    }
}
