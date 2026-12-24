//! Names the linker scripts of the image when it is built for the device.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    let directory = env!("CARGO_MANIFEST_DIR");
    println!("cargo::rustc-link-arg-bins=-Tfm1.ld");
    for script in ["../vave-firmware/stacks.ld", "../vave-hal/store.ld"] {
        println!("cargo::rerun-if-changed={script}");
        println!("cargo::rustc-link-arg-bins=-T{directory}/{script}");
    }
}
