# shellcheck shell=bash
# What the scripts that build a page share. Source it after set -euo pipefail.

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
page_target=wasm32-unknown-unknown

fail() {
    printf '%s: %s\n' "${0##*/}" "$1" >&2
    exit 1
}

# check_source build|publishable: a page links the source of its commit, so nothing else
# may pass for it. Sets revision, and fails when another call has set it differently.
check_source() {
    local complaint="" present changes
    present="$(git -C "${root}" rev-parse HEAD)"
    [[ "${revision:=${present}}" == "${present}" ]] || fail "another commit was checked out during the build"
    changes="$(git -C "${root}" status --porcelain --untracked-files=all)" || fail "git cannot read the worktree"
    if [[ -n "${changes}" ]]; then
        complaint="there are files that ${revision} does not hold"
    elif [[ "$1" == publishable ]] && ! git -C "${root}" merge-base --is-ancestor "${revision}" refs/remotes/origin/main; then
        complaint="${revision} is not on origin/main"
    fi
    [[ -n "${complaint}" ]] || return 0
    [[ "$1" == build ]] || fail "${complaint}"
    printf '%s: %s, so do not publish this build\n' "${0##*/}" "${complaint}" >&2
}

# use_page_toolchain TOOLCHAIN: sets sysroot, and page_flags to the flags of the compiler
# that keep the directories of this computer out of the messages of a panic.
use_page_toolchain() {
    local variables
    # Variables such as RUSTC_WRAPPER would change the build without a trace in the repository.
    mapfile -t variables < <(compgen -e | grep -E '^(CARGO|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|CARGO_BUILD_JOBS' || true)
    unset "${variables[@]}"
    if ! rustup target list --installed --toolchain "$1" 2>/dev/null | grep -qx "${page_target}"; then
        rustup toolchain install "$1" --profile minimal --no-self-update --target "${page_target}"
    fi
    sysroot="$(rustc "+$1" --print sysroot)"
    # shellcheck disable=SC2034 # The scripts that source this file read it.
    page_flags=(
        -Cstrip=symbols
        "--remap-path-prefix=${sysroot}/lib/rustlib/src/rust=rust"
        "--remap-path-prefix=${CARGO_HOME:-${HOME}/.cargo}=cargo"
        "--remap-path-prefix=${root}=."
    )
}

# check_page_crates PAGE: fails unless licences.txt names each crate, with its version, whose
# directory in the registry of Cargo a WebAssembly file of the page names. The standard library
# holds such crates too, and no lock file of a page lists them.
check_page_crates() {
    local page="$1" crates crate
    crates="$(LC_ALL=C find "${page}" -name '*.wasm' -exec \
        grep --no-filename --only-matching --text --perl-regexp \
        'cargo/registry/(?:[\w.-]+/)*?\K[\w-]+-\d+\.\d+\.\d+[\w.+-]*(?=/)' {} + | LC_ALL=C sort -u || true)"
    while IFS= read -r crate; do
        [[ "${crate}" =~ ^(.+)-([0-9]+\.[0-9]+\.[0-9]+.*)$ ]] || continue
        crate="${BASH_REMATCH[1]} ${BASH_REMATCH[2]}"
        grep --quiet --perl-regexp -- "(?<![\\w-])\\Q${crate}\\E(?![\\w+-]|\\.\\w)" "${page}/licences.txt" ||
            fail "licences.txt does not name ${crate}, which is in the page"
    done <<<"${crates}"
}

# check_page_files PAGE FILE ...: fails unless the directory holds exactly these files, each
# a regular one, and none names a directory of this computer, its host, or its user.
check_page_files() {
    local page="$1" files expected private found
    shift
    files="$(cd "${page}" && LC_ALL=C find . -mindepth 1 -printf '%P %y\n' | LC_ALL=C sort)"
    expected="$(printf '%s f\n' "$@" | LC_ALL=C sort)"
    [[ "${files}" == "${expected}" ]] ||
        fail "the page holds other files than expected: $(printf '%s\n%s\n' "${files}" "${expected}" | LC_ALL=C sort | uniq -u | paste -s -d ' ')"
    if found="$(grep --recursive --files-with-matches --text --fixed-strings -- '@REVISION@' "${page}")"; then
        fail "a file does not name its version: ${found//$'\n'/ }"
    fi
    for private in "${root}" "${HOME}" "${sysroot}" "${CARGO_HOME:-${HOME}/.cargo}" "$(uname -n)" "/$(id -un)/"; do
        if found="$(grep --recursive --files-with-matches --text --fixed-strings -- "${private}" "${page}")"; then
            fail "a file names something of this computer: ${found//$'\n'/ }"
        fi
    done
}
