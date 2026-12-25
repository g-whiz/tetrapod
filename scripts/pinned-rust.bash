# shellcheck shell=bash
# What the scripts share that build for another target than this computer with the pinned
# release of Rust. Source it after set -euo pipefail.

# Installs the toolchain $1 with the target $2 when it is missing. Rustup checks each
# download against the published SHA-256.
use_pinned_rust() {
    local -a variables
    # Variables such as RUSTC_WRAPPER would change the build without a trace in the
    # repository, and CARGO_TARGET_DIR would put it elsewhere.
    mapfile -t variables < <(compgen -e | grep -E '^(CARGO|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|CARGO_BUILD_JOBS' || true)
    unset "${variables[@]}"
    if ! rustup target list --installed --toolchain "$1" 2>/dev/null | grep -qx "$2"; then
        rustup toolchain install "$1" --profile minimal --no-self-update --target "$2"
    fi
}
