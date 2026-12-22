# shellcheck shell=bash disable=SC2034
# The archives of the device toolchain. Cargo.toml and Cargo.lock pin the git
# revisions of the board support crate and of the emulator. The hashes were compared with the ones that each project
# publishes. A change to any value is a change to the compiler that every check of a
# device image relies on.

RUST_URL=https://github.com/jvitkauskas/pi32v2-rust/releases/download/pi32v2-1.100.1-2/pi32v2-rust-1.100.1-2-linux-x64.tar.xz
RUST_SHA256=47f5ca30e782e077edfa2c35177d3cbc8082d69b23755cd092b22050c9df9af1

LLVM_URL=https://github.com/jvitkauskas/pi32v2-llvm/releases/download/pi32v2-23.1.8-3/pi32v2-llvm-23.1.8-3-linux-x64.tar.xz
LLVM_SHA256=8d4a54492e2bff33bc9418750c7beba26faa4363df3eb2faab69240d8273488a

# The Rust fork has no Cargo of its own.
CARGO_URL=https://static.rust-lang.org/dist/2026-11-27/cargo-1.100.1-x86_64-unknown-linux-gnu.tar.xz
CARGO_SHA256=f0a81f7ea2e3238e85fadb3b9f5bc03111ed368697a04dd350567f6ed836d638
