set positional-arguments
set shell := ["bash", "-euo", "pipefail", "-c"]

# CI is set by GitHub Actions. There, ${CI:+--locked} makes a stale Cargo.lock an error instead of resolving again.

# List the available recipes
default:
    @just --list --unsorted

# Run every check: prose, shell, the self-tests of the checkers, spelling, TOML formatting, workflows, references to project documents, the Rust checks that no target affects, and the Rust checks on the host
[group('checks')]
check: check-prose check-shell check-commit-message-self-test check-prose-self-test check-rust-comments-self-test check-doc-headings-self-test check-doctest-attributes-self-test check-feature-docs-self-test check-workflow-pins-self-test check-doc-references-self-test check-lint-tables-self-test merge-branch-self-test check-typos check-toml check-workflows check-workflow-pins check-doc-references check-rust check-host

# Check the prose of Markdown files and of Rust documentation comments in the given files, or in every Markdown and Rust file when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-prose *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-prose" "$@"

# Check that the prose checker reports exactly the expected findings on its fixtures
[group('checks')]
check-prose-self-test:
    @python3 -I scripts/self-test-checker check-prose

# Run shellcheck on every shell script and on the shell inside every recipe
[group('checks')]
check-shell:
    @scripts/check-shell

# Check a commit message file for attribution, non-ASCII text, and subject format
[group('checks')]
[no-cd]
[no-exit-message]
check-commit-message *file:
    @python3 -I "{{ justfile_directory() }}/scripts/check-commit-message" "$@"

# Check that the commit message checker accepts a clean message, rejects attribution, and strips it
[group('checks')]
check-commit-message-self-test:
    #!/usr/bin/env bash
    set -euo pipefail
    work="$(mktemp -d)"
    trap 'rm -rf -- "${work}"' EXIT
    printf 'Add the parameter ramp\n\nThe body says why.\n' >"${work}/good"
    printf 'Add the parameter ramp\n\nCo-Authored-By: Someone <someone@example.com>\n' >"${work}/bad"
    printf 'Add the parameter ramp\n\nThe body says why.\nGenerated  with Claude\nClaude Code: generated with care\n' >"${work}/generated"
    python3 -I scripts/check-commit-message "${work}/good"
    if python3 -I scripts/check-commit-message "${work}/bad" >/dev/null; then
        printf 'check-commit-message accepted an attribution line\n' >&2
        exit 1
    fi
    python3 -I scripts/check-commit-message --strip-attribution "${work}/generated" >"${work}/stripped"
    if ! cmp "${work}/good" "${work}/stripped"; then
        printf 'check-commit-message --strip-attribution did not remove exactly the attribution lines\n' >&2
        exit 1
    fi
    printf 'check-commit-message self-test passed\n'

# Check that Rust source holds only API documentation and safety comments, and ordinary line comments only in the crates that scripts/rust-comment-exceptions.txt lists, in the given files or in every Rust file when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-rust-comments *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-rust-comments" "$@"

# Check that the Rust comment checker reports exactly the expected findings on its fixtures
[group('checks')]
check-rust-comments-self-test:
    @python3 -I scripts/self-test-checker check-rust-comments

# Check the names and order of the headings in item documentation, in the given files or in every Rust file when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-doc-headings *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-doc-headings" "$@"

# Check that the heading checker reports exactly the expected findings on its fixtures
[group('checks')]
check-doc-headings-self-test:
    @python3 -I scripts/self-test-checker check-doc-headings

# Check that no documentation code block is marked ignore, in the given files or in every Rust file and README.md when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-doctest-attributes *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-doctest-attributes" "$@"

# Check that the doctest attribute checker reports exactly the expected findings on its fixtures
[group('checks')]
check-doctest-attributes-self-test:
    @python3 -I scripts/self-test-checker check-doctest-attributes

# Check that crate-level documentation names every Cargo feature, for the given manifests or for the workspace when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-feature-docs *manifests:
    @python3 -I "{{ justfile_directory() }}/scripts/check-feature-docs" "$@"

# Check that the feature documentation checker reports exactly the expected findings on its fixtures
[group('checks')]
check-feature-docs-self-test:
    @python3 -I scripts/self-test-checker check-feature-docs

# Check that every Cargo workspace but the root one holds an exact copy of the lint tables of the root one, because Cargo shares them only within a workspace
[group('checks')]
[no-cd]
[no-exit-message]
check-lint-tables:
    @python3 -I "{{ justfile_directory() }}/scripts/check-lint-tables"

# Check that the lint table checker reports exactly the expected findings on its fixtures
[group('checks')]
check-lint-tables-self-test:
    @python3 -I scripts/self-test-checker check-lint-tables

# Check every GitHub Actions workflow with actionlint
[group('checks')]
check-workflows:
    actionlint

# Check that every workflow and composite action pins each action to a full commit SHA, and that every workflow grants read access only and avoids pull_request_target, in the given files or in every one when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-workflow-pins *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-workflow-pins" "$@"

# Check that the workflow pin checker reports exactly the expected findings on its fixtures
[group('checks')]
check-workflow-pins-self-test:
    @python3 -I scripts/self-test-checker check-workflow-pins

# Check that code and configuration cite no project document, section, or rule identifier, in the given files or in every Rust, TOML, YAML, and JSON file, the justfile, and every file under scripts/ except the cases of this checker when none are given
[group('checks')]
[no-cd]
[no-exit-message]
check-doc-references *paths:
    @python3 -I "{{ justfile_directory() }}/scripts/check-doc-references" "$@"

# Check that the document reference checker reports exactly the expected findings on its fixtures
[group('checks')]
check-doc-references-self-test:
    @python3 -I scripts/self-test-checker check-doc-references

# Install the pre-commit, commit-msg, and post-merge git hooks
[group('checks')]
hooks-install:
    pre-commit install

# Squash-merge BRANCH onto main from the main checkout, push main, then remove its worktree and branch
[group('git')]
merge BRANCH *ARGS:
    @scripts/merge-branch "$@"

# Remove the worktrees and branches that are already squash-merged into main
[group('git')]
worktree-prune:
    @scripts/worktree-prune

# Check in throwaway repositories that merge and worktree-prune lose no work and report the state they leave
[group('git')]
merge-branch-self-test:
    @scripts/self-test-merge-branch

# Format the Rust code of the workspace, every Rust file that git tracks or does not ignore, which includes the files that a crate pulls in with include!, and every TOML file
[group('rust')]
fmt:
    #!/usr/bin/env bash
    set -euo pipefail
    listing="$(mktemp)"
    trap 'rm -f "${listing}"' EXIT
    if ! git ls-files -z --cached --others --exclude-standard -- '*.rs' >"${listing}"; then
        printf '%s\n' "fmt: git ls-files failed, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    files=()
    while IFS= read -r -d '' file; do
        if [[ -f "${file}" ]]; then
            files+=("${file}")
        fi
    done <"${listing}"
    if [[ "${#files[@]}" -eq 0 ]]; then
        printf '%s\n' "fmt: git ls-files listed no Rust file, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    cargo fmt --all -- "${files[@]}"
    taplo fmt

# Run the Rust checks that no target affects: comments, headings, doctest attributes, feature documentation, lint tables, formatting, and unused and denied dependencies
[group('checks')]
check-rust: check-rust-comments check-doc-headings check-doctest-attributes check-feature-docs check-lint-tables check-fmt check-unused-deps check-deny

# Run the Rust checks that compile for the host: Clippy, documentation, doctests, and tests
[group('host')]
check-host: check-host-clippy check-host-doc check-host-doctest test-host

# Check that the Rust code of the workspace and every Rust file that git tracks or does not ignore, which includes the files that a crate pulls in with include!, is formatted
[group('checks')]
check-fmt:
    #!/usr/bin/env bash
    set -euo pipefail
    listing="$(mktemp)"
    trap 'rm -f "${listing}"' EXIT
    if ! git ls-files -z --cached --others --exclude-standard -- '*.rs' >"${listing}"; then
        printf '%s\n' "check-fmt: git ls-files failed, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    files=()
    while IFS= read -r -d '' file; do
        if [[ -f "${file}" ]]; then
            files+=("${file}")
        fi
    done <"${listing}"
    if [[ "${#files[@]}" -eq 0 ]]; then
        printf '%s\n' "check-fmt: git ls-files listed no Rust file, so the Rust files that a crate pulls in with include! cannot be listed." >&2
        exit 1
    fi
    cargo fmt --all --check -- "${files[@]}"

# Run Clippy for the host on every target and feature of the workspace, failing on any warning
[group('host')]
check-host-clippy:
    CARGO_BUILD_WARNINGS=deny cargo clippy ${CI:+--locked} --workspace --all-targets --all-features

# Build the API documentation of the workspace for the host, failing on any rustdoc warning
[group('host')]
check-host-doc:
    CARGO_BUILD_WARNINGS=deny cargo doc ${CI:+--locked} --workspace --no-deps --all-features

# Run the doctests of the workspace on the host
[group('host')]
check-host-doctest:
    CARGO_BUILD_WARNINGS=deny cargo test ${CI:+--locked} --doc --workspace --all-features

# Run the tests of the workspace on the host
[group('host')]
test-host:
    CARGO_BUILD_WARNINGS=deny cargo nextest run ${CI:+--locked} --workspace --all-features --profile default --no-tests=fail

# Check licences, security advisories, duplicate crates, and crate sources with cargo-deny, which needs network access
[group('checks')]
check-deny:
    cargo deny ${CI:+--locked} check

# Check every file of the repository for spelling mistakes
[group('checks')]
check-typos:
    typos

# Check that every TOML file is formatted
[group('checks')]
check-toml:
    taplo fmt --check

# Check the workspace for unused dependencies
[group('checks')]
check-unused-deps:
    cargo machete

# Check that every combination of Cargo features compiles for the host, run by CI only
[group('host')]
check-host-features:
    CARGO_BUILD_WARNINGS=deny cargo hack check ${CI:+--locked} --workspace --all-targets --feature-powerset

# Check that the workspace builds for the host with the toolchain of its declared rust-version, run by CI only
[group('host')]
check-host-msrv:
    CARGO_BUILD_WARNINGS=deny cargo hack check ${CI:+--locked} --workspace --all-targets --rust-version

# Write a coverage report of the host tests to target/lcov.info, run by CI only
[group('host')]
coverage:
    cargo llvm-cov nextest ${CI:+--locked} --workspace --all-features --profile default --no-tests=fail --lcov --output-path target/lcov.info

# Install the pinned device toolchain into .toolchain/ of the main checkout, which every worktree shares, after checking each archive against its pinned SHA-256
[group('device')]
toolchain-install:
    @scripts/toolchain-install

# Build one device image for the emulator into target/device: vave-firmware, vave-firmware-test, vave-firmware-emulator, or vave-dsp-check
[group('device')]
device-build IMAGE:
    @scripts/device-build "$@"

# Run every device check in the emulator, which needs the toolchain that toolchain-install installs
[group('device')]
check-device: check-emulator-runner test-emulator-runner check-device-tone check-device-silence check-device-dsp check-device-recovery check-device-recovery-block check-device-clock-code check-device-flash-code check-device-ram-reader check-device-ram-reader-self-test check-device-self-test device-size

# Check that the firmware plays a sine of 1,000 Hz at -40 dBFS on both channels, that its emulator build also logs, and that its default build holds no address of the log register
[group('device')]
check-device-tone: (device-build "vave-firmware") (device-build "vave-firmware-emulator")
    @scripts/emulator-runner run -- tone target/device/vave-firmware.bin
    @scripts/emulator-runner run -- tone-with-log target/device/vave-firmware-emulator.bin

# Check that the signal processing kernels give the same results in the emulator as on the host, bit for bit
[group('device')]
check-device-dsp: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- results target/device/vave-dsp-check.bin

# Check that the audio output of the test build is silent, that it writes no log, and that it holds no address of the log register
[group('device')]
check-device-silence: (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- silence target/device/vave-firmware-test.bin

# Check in the emulator that the recovery core resets a build that hangs, asks for download mode when it must, and leaves a running build alone, that the clock switch works or refuses, and that the firmware answers status requests
[group('device')]
check-device-recovery: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- recovery target/device/vave-firmware.bin target/device/vave-firmware-test.bin

# Check that the release build and the test build hold the same recovery core with the parameters of their kind, and that both check for a clock of 320 MHz, then print the core hash and the dependency hash
[group('device')]
check-device-recovery-block: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- recovery-block target/device/vave-firmware.bin target/device/vave-firmware-test.bin target/device/vave-recovery-core.bin
    @scripts/recovery-hashes

# Check that the clock switch of each firmware image is in RAM and stays there, and that its timing loops are aligned and hold only the additions that the firmware counts
[group('device')]
check-device-clock-code: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator")
    @scripts/check-clock-code target/device/vave-firmware.elf target/device/vave-firmware-test.elf target/device/vave-firmware-emulator.elf

# Check that no firmware image holds code that erases or programs flash
[group('device')]
check-device-flash-code: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator")
    @scripts/check-flash-code target/device/vave-firmware.elf target/device/vave-firmware-test.elf target/device/vave-firmware-emulator.elf

# Assemble the program that reads RAM in download mode into target/device/ram-reader.bin
[group('device')]
ram-reader-build:
    @scripts/ram-reader-build

# Check that the program that reads RAM in download mode is small, stores only where it may, and holds no peripheral address, and that it answers only reads of 0x01C7F000..0x01C7F800 when it is called as the ROM calls it
[group('device')]
check-device-ram-reader: ram-reader-build
    @scripts/check-ram-reader target/device/ram-reader.bin
    @scripts/emulator-runner run -- ram-reader target/device/ram-reader.bin

# Check that the checks of the program that reads RAM reject changed programs
[group('device')]
check-device-ram-reader-self-test:
    @scripts/self-test-ram-reader

# Print what the dependency hash of the recovery core covers, so that two versions can be compared
[group('device')]
recovery-inputs:
    @scripts/recovery-hashes --inputs

# Check that the device checks reject images that they must not accept, and that the dependency hash changes with everything that can alter the recovery functions
[group('device')]
check-device-self-test: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator") (device-build "vave-dsp-check")
    @scripts/self-test-device-checks
    @scripts/self-test-recovery-hashes

# Report the size of each device image
[group('device')]
device-size: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator") (device-build "vave-dsp-check")
    @scripts/device-size

# Run Clippy, rustdoc, the feature documentation check, and cargo-deny on the emulator runner, which is a workspace of its own
[group('device')]
check-emulator-runner:
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner clippy --all-targets
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner doc --no-deps
    python3 -I scripts/check-feature-docs tools/vave-emulator-runner/Cargo.toml
    scripts/emulator-runner deny

# Run the tests of the emulator runner, which prove that its checks reject a wrong frequency, a wrong level, silence, a corrupted result, and a changed or missing recovery core
[group('device')]
test-emulator-runner:
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner nextest run --no-tests=fail
