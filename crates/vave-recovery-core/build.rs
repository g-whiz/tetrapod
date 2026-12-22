//! Links the recovery core at its fixed address when it is built for the device.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("none") {
        return;
    }
    let directory = env!("CARGO_MANIFEST_DIR");
    for script in ["layout.ld", "block.ld"] {
        println!("cargo::rerun-if-changed={script}");
        println!("cargo::rustc-link-arg-bins=-T{directory}/{script}");
    }
}
