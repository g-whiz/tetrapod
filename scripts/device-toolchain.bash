# shellcheck shell=bash
# What the scripts for the device share. Source it after set -euo pipefail.

scripts="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(dirname "${scripts}")"
# shellcheck source=scripts/device-pins.bash
source "${scripts}/device-pins.bash"

say() {
    printf '%s: %s\n' "${0##*/}" "$*" >&2
}

die() {
    say "$@"
    exit 1
}

common_dir="$(git -C "${root}" rev-parse --path-format=absolute --git-common-dir)"
# The flash gate works on copies of a commit, and only it uses this path. scripts/once knows
# it too.
is_flash_copy() {
    [[ "${root}" == */target/flash/run/* ]]
}

# One copy in the main checkout serves every worktree.
toolchains="$(dirname "${common_dir}")/.toolchain"
key="$(printf '%s\n' "${RUST_SHA256}" "${LLVM_SHA256}" "${CARGO_SHA256}" | sha256sum)"
toolchain="${toolchains}/${key:0:16}"
runner="${root}/tools/vave-emulator-runner"

cargo_home="${toolchains}/cargo"
# Exists once the crates that this toolchain and both lock files need are fetched.
crates="$(cat "${root}/Cargo.lock" "${runner}/Cargo.lock" | sha256sum)"
ready="${cargo_home}/ready-${key:0:16}-${crates:0:16}"

# The packager comes from the repository and the revision that Cargo.lock pins
# for the board support crate.
packager_source="$(sed -n '/^name = "fm1"$/,/^$/s/^source = "git+\(.*\)"$/\1/p' "${root}/Cargo.lock")"
packager_revision="${packager_source##*#}"
packager="${toolchain}/packager-${packager_revision:0:16}"

# Only toolchain-install may download, so everything else runs Cargo offline.
use_toolchain() {
    local settings
    # A profile, another source of crates, or a wrapper there would change every build
    # without a trace in the repository.
    for settings in "${cargo_home}"/config{,.toml} /.cargo/config{,.toml}; do
        [[ ! -e "${settings}" && ! -L "${settings}" ]] || die "remove ${settings}, because no build may depend on it"
    done
    [[ -d "${toolchain}" && -e "${ready}" ]] \
        || die "the device toolchain, or a crate that Cargo.lock names, is not installed, run: just toolchain-install"
    export CARGO_HOME="${cargo_home}" CARGO_NET_OFFLINE=true
}

use_packager() {
    use_toolchain
    [[ -d "${packager}" ]] || die "the packager is not installed, run: just toolchain-install"
}

# Prepares every build of the workspace for the chip. Sets cargo and device_options, the
# options that each build takes, and leaves for /.
use_device_cargo() {
    local jobs="${CARGO_BUILD_JOBS:-}" metadata fm1
    local -a variables
    # Variables of Cargo and the compiler, such as CARGO_PROFILE_FIRMWARE_OPT_LEVEL,
    # would change what is built without a trace in the repository. The number of jobs
    # changes nothing.
    mapfile -t variables < <(compgen -e | grep -E '^(CARGO|RUST)' || true)
    unset "${variables[@]}"
    [[ -z "${jobs}" ]] || export CARGO_BUILD_JOBS="${jobs}"
    use_toolchain

    export RUSTC="${toolchain}/rust/bin/rustc" RUSTC_BOOTSTRAP=1
    cargo="${toolchain}/cargo/bin/cargo"
    metadata="$("${cargo}" metadata --quiet --locked --format-version 1 --manifest-path "${root}/Cargo.toml")"
    fm1="$(python3 -I -c '
import json, os, sys
print(*(os.path.dirname(package["manifest_path"]) for package in json.load(sys.stdin)["packages"] if package["name"] == "fm1"))
' <<<"${metadata}")"

    # Cargo reads configuration files from the current directory and all above it.
    cd /
    export PI32V2_BIN="${toolchain}/llvm/bin"
    export CARGO_TARGET_PI32V2_NONE_LINKER="${fm1}/scripts/pi32v2-ld.sh"
    # shellcheck disable=SC2034
    recovery_core_flags="-Dwarnings -Dlinker-messages -Cllvm-args=-verify-machineinstrs"
    # Where LLVM merges the equal ends of blocks, it can mark a register as undefined between
    # the comparison that sets it and the branch that reads it. The branch then reads another
    # register, and the verifier accepts that.
    export CARGO_TARGET_PI32V2_NONE_RUSTFLAGS="${recovery_core_flags} -Cllvm-args=-enable-tail-merge=false"
    # shellcheck disable=SC2034
    device_options=(--locked --manifest-path "${root}/Cargo.toml" --profile firmware
        --target "${fm1}/targets/pi32v2-none.json" -Zjson-target-spec
        "-Zbuild-std=core,compiler_builtins" -Zbuild-std-features=compiler-builtins-mem)
}
