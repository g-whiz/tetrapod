set positional-arguments
set shell := ["bash", "-euo", "pipefail", "-c"]

# The map of what each control does on each screen
interface_map := "docs/design/interface-map.toml"

# CI is set by GitHub Actions. There, ${CI:+--locked} makes a stale Cargo.lock an error instead of resolving again.

# List the available recipes
default:
    @just --list --unsorted

# Run every check: those that read Markdown, those of the advisories, and those of the code
[group('checks')]
check: check-documents check-advisories check-code

# Run the checks that read Markdown, which also read the text in Rust and other files: prose, spelling, references to project documents, and doctest attributes, with the self-tests of their checkers
[group('checks')]
check-documents: check-prose check-prose-self-test check-typos check-doc-references check-doc-references-self-test check-doctest-attributes check-doctest-attributes-self-test

# Run the checks that read no Markdown: shell, the short self-tests of the other checkers, TOML formatting, workflows, the jobs of CI, the map and the tables of the interface, the Rust checks that no target affects, the Rust checks on the host, the build with the declared Rust version, the host tool for the Raspberry Pi 2, and the page of the interface
[group('checks')]
check-code: check-shell check-commit-message-self-test check-rust-comments-self-test check-doc-headings-self-test check-feature-docs-self-test check-workflow-pins-self-test check-lint-tables-self-test interface-page-self-test page-files-self-test publish-page-self-test check-toml check-workflows check-workflow-pins check-ci-jobs check-ci-jobs-self-test ci-scope-self-test host-tests-self-test once-self-test check-interface-map check-interface-map-self-test check-interface-controls check-breaks check-breaks-self-test check-interface-shapes check-rust check-host check-host-msrv unit-build interface-page-build

# Run the self-tests that need more than some seconds, and those of the device checks. CI runs them on main, and before the merge of a branch that changed more than harmless files
[group('checks')]
check-self-tests: test-emulator-runner check-device-ram-reader-self-test check-device-ram-timing-self-test ram-code-propose-self-test (check-device-self-test-rest "others") check-driver-record-self-test

# Run the self-tests of the scripts that build and record an image, and check that a build gives the same image in every directory. Each one builds the firmware several times. CI runs them only when something other than the source of a portable crate has changed, and once a day
[group('checks')]
check-build-tests: check-device-same-image (check-build-record-self-test "code") (check-build-record-self-test "stamp") (check-build-record-self-test "record") (check-build-record-self-test "ram") (check-build-record-self-test "crates")

# Search the states of the project store with 1 and 2 projects, and run its long tests with faults of the flash. CI runs them only when the store or a manifest has changed, and once a day
[group('host')]
check-store: (test-host-store "0") (test-host-store "1") (test-host-store "2") (test-host-store "rest")

# Run the self-tests of scripts that work in a throwaway repository and read no crate. CI runs them only when something other than a crate has changed
[group('checks')]
check-script-tests: merge-branch-self-test version-number-self-test flash-gate-self-test emulator-queue-self-test

# Run the checks that take long and find a fault that can wait for a day. CI runs them when it runs check-self-tests
[group('checks')]
check-long: test-host-long check-host-features check-device-song-times check-device-core-times check-device-ram-reader check-device-ram-timing emulator-page-build

# Run the slow versions of checks that CI does in a shorter form for each push to main: every scene in every setup, every drawing, and every wrong name for the code in RAM. The coverage of the tests, the image with a log, and the build that measures its load are among them too. CI does this once a day if main has changed, and in a run that somebody starts
[group('checks')]
check-daily: coverage check-device-log check-device-load check-device-scenes device-drawing-cost-every-scene check-ram-code-names-self-test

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

# Run shellcheck on every shell script and on the shell inside every recipe, or only on the given files
[group('checks')]
check-shell *paths:
    @scripts/check-shell "$@"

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

# Check that the groups of CI hold every check of check and of check-device once, that no group ignores a file that its checks need, and that the workflow runs what is planned
[group('checks')]
check-ci-jobs:
    @python3 -I scripts/check-ci-jobs

# Check with changed copies of the workflow, the justfile, and the plan that check-ci-jobs finds each check that no job runs, and with a stand-in for just that a job of CI loses no failure
[group('checks')]
check-ci-jobs-self-test:
    @python3 -I scripts/self-test-ci-jobs

# Do the work of one job of CI with "run", or print the jobs that CI plans for the given groups of checks, or for all, with "plan"
[group('checks')]
ci-shard +ARGUMENTS:
    @scripts/ci-shard "$@"

# Write the measured times of the CI run with this number into scripts/ci-times.txt
[group('checks')]
ci-times RUN:
    @scripts/ci-shard times "$1"

# Start every check of CI for a commit of main, or only the groups named after it, whatever other runs have done, and print the address of the run. A commit that is written to the unit needs the groups builds and store for its own code
[group('checks')]
ci-run COMMIT *GROUPS:
    @scripts/ci-run "$@"

# Carry out one step of the choice of jobs in CI: decide, hide-documents, or report. Only the workflow sets what decide and report read
[group('checks')]
ci-scope ACTION:
    @scripts/ci-scope "$1"

# Check in a throwaway repository with a stand-in for gh that CI leaves out a group of checks only when a run of it counts for the commit, and that its last job fails when a check did not run
[group('checks')]
ci-scope-self-test:
    @scripts/once tree python3 -I scripts/self-test-ci-scope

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
    @scripts/once tree scripts/self-test-merge-branch

# Set the version in both workspaces and their Cargo.lock files to VERSION, such as 0.12.0, for the next build that is written to the unit
[group('git')]
version-bump VERSION:
    @scripts/version-number bump "$@"

# Put the annotated tag of the version in Cargo.toml on COMMIT, a hash, which was written to the unit at TIME in UTC, such as "2026-01-31 23:59", and push only this tag
[group('git')]
version-tag COMMIT TIME:
    @scripts/version-number tag "$@"

# Check in a throwaway repository that version-bump changes only the version, and that version-tag refuses what it must and pushes nothing else
[group('git')]
version-number-self-test:
    @scripts/once tree scripts/self-test-version-number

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

# Run the Rust checks that no target affects: comments, headings, feature documentation, lint tables, formatting, and unused dependencies
[group('checks')]
check-rust: check-rust-comments check-doc-headings check-feature-docs check-lint-tables check-fmt check-unused-deps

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
    CARGO_BUILD_WARNINGS=deny scripts/host-cargo clippy ${CI:+--locked} --workspace --all-targets --all-features

# Build the API documentation of the workspace for the host, failing on any rustdoc warning
[group('host')]
check-host-doc:
    CARGO_BUILD_WARNINGS=deny scripts/host-cargo doc ${CI:+--locked} --workspace --no-deps --all-features

# Run the doctests of the workspace on the host
[group('host')]
check-host-doctest:
    CARGO_BUILD_WARNINGS=deny scripts/host-cargo test ${CI:+--locked} --doc --workspace --all-features

# Run the tests on the host for the crates that differ from origin/main and those that depend on them, or for every crate with "all" and in CI
[group('host')]
test-host *all:
    @scripts/host-tests "$@"

# Check in a throwaway repository that test-host leaves out only crates that a change cannot affect
[group('checks')]
host-tests-self-test:
    @python3 -I scripts/self-test-host-tests

# Check in a throwaway repository that a check that has passed is left out only for the same input
[group('checks')]
once-self-test:
    @python3 -I scripts/self-test-once

# Run the long tests of the instrument, the sound engine, the sequencer, and the format of the projects on the host, with optimization and overflow checks, run by CI only
[group('host')]
test-host-long:
    CARGO_BUILD_WARNINGS=deny CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true scripts/host-cargo nextest run ${CI:+--locked} --release --package vave-app --package vave-engine --package vave-seq --package vave-project --run-ignored only --no-tests=fail -E 'not (package(vave-project) and test(/^(exhaustive|interruptions)::/))'

# Run one part of check-store: the search in which the place 0, 1, or 2 of the flash goes bad, or the rest
[group('host')]
test-host-store PART:
    @[[ "$1" =~ ^([012]|rest)$ ]] || { printf 'the parts are 0, 1, 2, and rest\n' >&2; exit 2; }
    @parts='test(/::two_slots_.*_bad_place_[012]$/)'; [[ "$1" == rest ]] || parts="test(/::two_slots_.*_bad_place_$1\$/)"; [[ "$1" != rest ]] || parts="test(/^(exhaustive|interruptions)::/) and not (${parts} or test(/::large_/))"; CARGO_BUILD_WARNINGS=deny CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true scripts/host-cargo nextest run ${CI:+--locked} --release --package vave-project --test project --run-ignored only --no-tests=fail -E "${parts}"

# Search the states of the project store with 3 and 4 projects, which takes hours, after a change to the store
[group('host')]
test-host-store-search:
    CARGO_BUILD_WARNINGS=deny CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo nextest run --release --package vave-project --run-ignored only --no-tests=fail --no-capture -E 'test(/::large_/)'

# Check licences, security advisories, duplicate crates, and crate sources with cargo-deny, which needs network access
[group('checks')]
check-deny:
    cargo deny ${CI:+--locked} check

# Check the security advisories, licences, and sources of the dependencies of both workspaces with cargo-deny, which needs network access and no device toolchain. The advisories change without a commit, so CI always runs it
[group('checks')]
check-advisories: check-deny
    cargo deny ${CI:+--locked} --manifest-path tools/vave-emulator-runner/Cargo.toml --config tools/vave-emulator-runner/deny.toml check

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
    CARGO_BUILD_WARNINGS=deny scripts/host-cargo hack check ${CI:+--locked} --workspace --all-targets --feature-powerset

# Check that the workspace builds for the host with the toolchain of its declared rust-version, run by CI only
[group('host')]
check-host-msrv:
    CARGO_BUILD_WARNINGS=deny scripts/host-cargo hack check ${CI:+--locked} --workspace --all-targets --rust-version

# Turn a part of a WAV file into compressed samples, by default of 3 bits at 22,050 Hz. The breaks of the firmware need --shaping 0.5. ARGUMENTS are the options, the WAV file, and the file to write, with paths from the current directory. --help prints the options
[group('host')]
[no-cd]
samples *ARGUMENTS:
    @cargo run --quiet ${CI:+--locked} --release --manifest-path "{{ justfile_directory() }}/Cargo.toml" --package vave-samples -- "$@"

# Write a coverage report of the host tests to target/lcov.info, run by CI only
[group('host')]
coverage:
    cargo llvm-cov nextest ${CI:+--locked} --workspace --all-features --profile default --no-tests=fail --lcov --output-path target/lcov.info

# Install the pinned device toolchain into .toolchain/ of the main checkout, which every worktree shares, after checking each archive against its pinned SHA-256
[group('device')]
toolchain-install:
    @scripts/toolchain-install

# Build one device image into target/device: vave-firmware, vave-firmware-store, vave-firmware-load, vave-firmware-test, vave-firmware-store-read, vave-firmware-store-sector, vave-firmware-emulator, vave-dsp-check, vave-prototype, vave-drawing-cost, or vave-store-check. The last five are for the emulator only
[group('device')]
device-build IMAGE:
    @scripts/device-build "$@"

# Find the errors and warnings of the compiler in both images for the unit, in seconds and without a linked image
[group('device')]
device-check:
    @scripts/device-build --check vave-firmware
    @scripts/device-build --check vave-firmware-test

# Run every device check in the emulator, which needs the toolchain that toolchain-install installs
[group('device')]
check-device: check-device-builds check-device-short check-device-tests check-device-self-test check-device-images check-device-package

# Run the part of check-device that tests the emulator runner, the checks of the programs for download mode, and that a build gives the same image in every directory, with the other self-tests
[group('device')]
check-device-tests: test-emulator-runner check-device-ram-reader-self-test check-device-ram-timing-self-test ram-code-propose-self-test check-device-same-image

# Build both images for the unit, and check their recovery core, clock switch, stacks, code in RAM, direct access to the flash, wide multiplies, calls that end in a panic, crates, and sizes, all without the emulator, and run Clippy on the runner. CI does this for every change of the code
[group('device')]
check-device-builds: check-device-recovery-block check-device-clock-code check-device-stack-depth check-device-ram-code check-device-flash-code check-device-wide-math check-device-panic-calls check-device-build-record check-emulator-runner device-size

# Run the part of check-device that ends soon and that a change of the engine, the interface, or a dependency can make fail: the results, costs, and frames of the kernels, the image of the interface, and the self-test of the recovery hashes. CI does this for every change of the code
[group('device')]
check-device-short: check-device-dsp check-device-cost-table check-device-frame-sizes check-device-prototype check-recovery-hashes-self-test

# Run the part of check-device that plays the images in the emulator for minutes
[group('device')]
check-device-images: check-device-sound (check-device-scene "limit") device-drawing-cost check-device-store check-device-store-read check-device-store-sector check-device-store-projects (check-device-store-scene "limit")

# Check that the release build starts the display with the whole list of commands, shows its screens and lights, obeys the keys, plays the song no louder than a quarter of full scale, answers status requests, and that it holds no address of the log register
[group('device')]
check-device-sound: (device-build "vave-firmware")
    @scripts/emulator-runner run -- sound target/device/vave-firmware.bin

# Check that the release build with the log of the emulator does the same as check-device-sound asks for, and writes its log
[group('device')]
check-device-log: (device-build "vave-firmware-emulator")
    @scripts/emulator-runner run -- sound-with-log target/device/vave-firmware-emulator.bin

# Check that each scene of the song in the release build plays without a late block and with at least 15 pictures a second and with moving water in the time that the chip needs by the model of its caches, also with three insert effects on each track, and with four modulators on each track, and with both, where the modulators also move an equalizer on each track, and with stretched chops, steep filters, the distortion that needs the most time, and a macro that turns as well
[group('device')]
check-device-scenes: (check-device-scene "sound") (check-device-scene "effects") (check-device-scene "modulation") (check-device-scene "everything") (check-device-scene "costliest")

# Run one part of check-device-scenes: sound, effects, modulation, everything, or costliest. The part limit plays only the slowest scene of costliest, for a second and with knobs that turn on the page of the drum kit, which CI does for each push to main because no other block comes as close to the limits
[group('device')]
check-device-scene SETUP: (device-build "vave-firmware")
    @scripts/emulator-runner run -- "$1-in-time" target/device/vave-firmware.bin 32:8:64:lru:746/484 32:8:64:lru:473/473 12:0

# Run one part of check-device-scenes, or limit, with the release build that saves projects, whose code lies at other places of the flash and therefore misses the cache at other moments. The emulator gives it an unknown flash chip, so that it keeps its song
[group('device')]
check-device-store-scene SETUP: (device-build "vave-firmware-store")
    @scripts/emulator-runner run -- "$1-in-time" target/device/vave-firmware-store.bin 32:8:64:lru:746/484 32:8:64:lru:473/473 12:0

# Check that the kernels give the same results in the emulator as on the host, bit for bit, and that no portable code in them multiplies or divides 64-bit numbers
[group('device')]
check-device-dsp: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- results target/device/vave-dsp-check.bin
    @scripts/check-wide-math target/device/vave-dsp-check.elf

# Check that the costs with which the engine plans a block match the estimates of device-cost
[group('device')]
check-device-cost-table: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- cost-table target/device/vave-dsp-check.bin

# Check that the test build does the same with a silent audio output, that it writes no log, and that it holds no address of the log register
[group('device')]
check-device-silence: (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- silence target/device/vave-firmware-test.bin

# Check in the emulator that the recovery core resets a build that hangs, asks for download mode when it must, and leaves a running build alone, that the clock switch works or refuses, and that the firmware answers status requests. A shortcut without a package, which check-device leaves out, because check-device-package runs the same scenarios on what the packages hold
[group('device')]
check-device-recovery: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- recovery target/device/vave-firmware.bin target/device/vave-firmware-test.bin

# Check that the release build and the test build hold the same recovery core with the parameters of their kind, and that both check for a clock of 320 MHz, then print the core hash and the dependency hash
[group('device')]
check-device-recovery-block: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- recovery-block target/device/vave-firmware.bin target/device/vave-firmware-test.bin target/device/vave-recovery-core.bin
    @scripts/recovery-hashes

# Check that the clock switch of the release build and the test build is in RAM and stays there, and that its timing loops are aligned and hold only the additions that the firmware counts
[group('device')]
check-device-clock-code: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-clock-code target/device/vave-firmware.elf target/device/vave-firmware-test.elf

# Check that no path through the release build or the test build can use up the main stack or the stack of the interrupts
[group('device')]
check-device-stack-depth: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-stack-depth target/device/vave-firmware.elf target/device/vave-firmware-test.elf

# Check that no function of the sound engine has a stack frame above 2 KiB in the image with the kernels
[group('device')]
check-device-frame-sizes: (device-build "vave-dsp-check")
    @scripts/check-frame-sizes target/device/vave-dsp-check.elf

# Check that the section for code in RAM holds the functions of crates/vave-firmware/ram-code.txt in the test build, and those of ram-code-release.txt in the release build, and no others, that nothing calls them before they are copied, and that the code in the flash of the release build may grow by 16 KiB before a call between it and the RAM reaches too far. For the test build, print this room
[group('device')]
check-device-ram-code: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-ram-code crates/vave-firmware/ram-code-release.txt target/device/vave-firmware.elf
    @scripts/check-ram-code crates/vave-firmware/ram-code.txt target/device/vave-firmware-test.elf
    @scripts/propose-ram-code room 16384 target/device/vave-firmware
    @scripts/propose-ram-code room 0 target/device/vave-firmware-test

# Check that no function of the release build or the test build multiplies or divides 64-bit numbers, apart from the measurements of the test build and the recovery core, which the check does not see
[group('device')]
check-device-wide-math: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-wide-math target/device/vave-firmware.elf target/device/vave-firmware-test.elf

# Check that the release build has no more calls that end in a panic than before, because each is a check that takes room and that the compiler leaves out when it sees that nothing can go wrong. The number may only fall
[group('device')]
check-device-panic-calls: (device-build "vave-firmware")
    @scripts/check-panic-calls 71 target/device/vave-firmware.elf

# Check that neither the release build nor the test build, the two images for the unit, holds the storage routine of the board support crate or a direct constant that reaches the registers of the flash
[group('device')]
check-device-flash-code: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-flash-code target/device/vave-firmware.elf target/device/vave-firmware-test.elf

# Build both images of the firmware once more in another directory with a copy of the toolchain, and check that they are the same byte for byte
[group('device')]
check-device-same-image: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/once tree scripts/check-same-image

# Check that the recovery hashes cover the unsafe code and the outside crates of the release build and the test build, and that the files of these crates are the pinned ones, and print the features of both
[group('device')]
check-device-build-record: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/check-build-record target/device/vave-firmware.record target/device/vave-firmware.bin
    @scripts/check-build-record target/device/vave-firmware-test.record target/device/vave-firmware-test.bin
    @scripts/check-crates target/device/vave-firmware.record target/device/vave-firmware-test.record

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

# Build the program that times instructions and kernels in the RAM of a unit in download mode, with the sound engine at the optimization level s, or at 3 as in the firmware, into target/device/ram-timing-LEVEL.bin
[group('device')]
ram-timing-build LEVEL:
    @scripts/ram-timing-build "$1"

# Check that the timing program of both levels names no register but those of TIMER4 and the cycle counter, that it uses nothing else when it is called as the ROM calls it, that it puts every register back, and that each command ends in time
[group('device')]
check-device-ram-timing: (ram-timing-build "s") (ram-timing-build "3")
    @scripts/check-ram-timing target/device/ram-timing-s target/device/ram-timing-3
    @scripts/emulator-runner run -- ram-timing target/device/ram-timing-s.bin
    @scripts/emulator-runner run -- ram-timing target/device/ram-timing-3.bin

# Print the instructions of the timing program with the optimization level s or 3 that no emulator run executes, so that a review covers them
[group('device')]
ram-timing-unexecuted LEVEL: (ram-timing-build LEVEL)
    @scripts/check-ram-timing --unexecuted "target/device/ram-timing-$1"

# Check that the checks of the timing program reject changed programs
[group('device')]
check-device-ram-timing-self-test: (ram-timing-build "s")
    @scripts/once tree scripts/self-test-ram-timing

# Pack vave-firmware, vave-firmware-store, vave-firmware-load, vave-firmware-test, vave-firmware-store-read, or vave-firmware-store-sector for M-Flasher into target/device/package and check the package, without flashing anything
[group('device')]
device-package IMAGE: (device-build IMAGE)
    @scripts/device-package "$1" target/device/package

# Check that the packages of the five images for the unit hold their application and nothing else, and run the checks in the emulator on what they hold
[group('device')]
check-device-package: (check-device-package-image "vave-firmware") (check-device-package-image "vave-firmware-test") (check-device-package-image "vave-firmware-store") (check-device-package-image "vave-firmware-store-read") (check-device-package-image "vave-firmware-store-sector")

# Pack one of the images for the unit, check the package, and run the check of its audio output and every recovery scenario that boots it on what the package holds
[group('device')]
check-device-package-image IMAGE: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build IMAGE)
    @scripts/check-device-package "$1"

# Check that the image that shows the interface in the emulator starts, answers its keys on the screens, plays its song without a late block of audio, and leaves room on both stacks
[group('device')]
check-device-prototype: (device-build "vave-prototype")
    @scripts/emulator-runner run -- prototype target/device/vave-prototype.bin

# Check with a simulated flash chip in the emulator that the store saves, deletes, and loads projects, that it writes nothing else, and that it refuses or resets the cores at each fault, also at a loss of power or when the processor jumps by itself. The image writes flash, so it is for the emulator only and is never flashed
[group('device')]
check-device-store: (device-build "vave-store-check")
    @scripts/check-flash-code --store target/device/vave-store-check.elf
    @scripts/emulator-runner run -- store target/device/vave-store-check.bin

# Let the processor jump by itself, from each instruction of an erase and of a page at which the flash chip may write or works, to each halfword of the routine that writes in IMAGE, which is vave-store-check, vave-firmware-store, or vave-firmware-store-sector. Checks that only the right place changes and that the flash window stays off while the chip works, and prints how the runs ended. It takes 10 to 30 minutes for each image. check-device-store does it with the places where a jump is most likely to do harm, so this is only for a change of the routine, and CI does not run it
[group('device')]
device-store-jumps IMAGE: (device-build IMAGE)
    @scripts/emulator-runner run -- store-jumps "target/device/$1.bin"

# Check the linked code and the record of the test build that looks at the flash chip at its start and may write nothing. check-device-package-image runs its scenarios, also with a chip and a controller that fail
[group('device')]
check-device-store-read: (check-device-store-build "vave-firmware-store-read")

# Check the same of the test build that also writes one sector of the project area on request. check-device-package-image runs its scenarios, in which it writes only this sector and stops when the chip fails
[group('device')]
check-device-store-sector: (check-device-store-build "vave-firmware-store-sector")

# Check one of the two test builds that use the flash driver, vave-firmware-store-read or vave-firmware-store-sector
[group('device')]
check-device-store-build IMAGE: (device-build "vave-firmware") (device-build IMAGE)
    @scripts/check-flash-code "--${1#vave-firmware-}" "target/device/$1.elf"
    @scripts/check-build-record "target/device/$1.record" "target/device/$1.bin"
    @scripts/check-crates "target/device/$1.record"
    @list=ram-code.txt; [[ "$1" != vave-firmware-store-sector ]] || list=ram-code-store-sector.txt; scripts/check-ram-code "crates/vave-firmware/${list}" "target/device/$1.elf"
    @scripts/check-clock-code "target/device/$1.elf"
    @scripts/check-stack-depth "target/device/$1.elf"
    @scripts/check-wide-math "target/device/$1.elf"

# Check the linked code and the record of the audible build that saves projects as those of a release build, that it writes only the project area, and what it does when a save fails or loses its power. check-device-store-scene checks the time of its sound
[group('device')]
check-device-store-projects: (device-build "vave-firmware-store") (device-build "vave-firmware-test")
    @scripts/check-flash-code --store-sector target/device/vave-firmware-store.elf
    @scripts/check-build-record target/device/vave-firmware-store.record target/device/vave-firmware-store.bin
    @scripts/check-crates target/device/vave-firmware-store.record
    @scripts/check-ram-code crates/vave-firmware/ram-code-release.txt target/device/vave-firmware-store.elf
    @scripts/check-clock-code target/device/vave-firmware-store.elf
    @scripts/check-stack-depth target/device/vave-firmware-store.elf
    @scripts/check-wide-math target/device/vave-firmware-store.elf
    @scripts/check-panic-calls 77 target/device/vave-firmware-store.elf
    @scripts/propose-ram-code room 16384 target/device/vave-firmware-store
    @scripts/emulator-runner run -- saving target/device/vave-firmware-store.bin

# Check the build that saves projects and also measures how busy it is, with its package, its sound, and its recovery scenarios. It takes about 3 minutes, and only this check finds that the build no longer measures, no longer fits, or no longer starts
[group('device')]
check-device-load: check-device-load-code (check-device-package-image "vave-firmware-load")

# Check the linked code and the record of the build that also measures how busy it is
[group('device')]
check-device-load-code: (device-build "vave-firmware-load")
    @scripts/check-flash-code --store-sector target/device/vave-firmware-load.elf
    @scripts/check-build-record target/device/vave-firmware-load.record target/device/vave-firmware-load.bin
    @scripts/check-ram-code crates/vave-firmware/ram-code-release.txt target/device/vave-firmware-load.elf
    @scripts/check-clock-code target/device/vave-firmware-load.elf
    @scripts/check-stack-depth target/device/vave-firmware-load.elf
    @scripts/check-wide-math target/device/vave-firmware-load.elf

# Build the interface for the emulator, and the page of the emulator from its pinned commit, into target/emulator-page, and check its files. The image is for the emulator only and is never flashed. The first run downloads the emulator, and the pinned Rust release with its WebAssembly target when that is missing
[group('device')]
emulator-page-build:
    @scripts/emulator-page build "{{ pinned_toolchain }}"

# Show the interface in the browser: build the page, and serve it on 127.0.0.1 only, at the given port, until Ctrl+C
[group('device')]
emulator-page PORT="8642": emulator-page-build
    @scripts/serve-page target/emulator-page "$1"

# Print what the dependency hash of the recovery core covers, so that two versions can be compared
[group('device')]
recovery-inputs:
    @scripts/recovery-hashes --inputs

# Check that the device checks reject images that they must not accept, and that the dependency hash changes with everything that can alter the recovery functions, and that the check of the build rejects unsafe code that the hashes do not show
[group('device')]
check-device-self-test: (check-device-self-test-rest "all") check-recovery-hashes-self-test (check-build-record-self-test "code") (check-build-record-self-test "stamp") (check-build-record-self-test "record") (check-build-record-self-test "ram") (check-build-record-self-test "crates") check-driver-record-self-test

# Run one recovery scenario for each recovery function on images with a fault in one of them, and check that exactly those of the lists in scripts/fixtures/recovery-failures/ fail
[group('device')]
check-device-self-test-images: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/self-test-device-checks recovery

# Print which recovery scenarios fail on the images of check-device-self-test-images, and why, in the form of the lists in scripts/fixtures/recovery-failures/, for a person to compare. It writes none of them
[group('device')]
recovery-failures: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/self-test-device-checks --print recovery

# Run the parts of check-device-self-test that need no recovery scenario
[group('device')]
check-device-self-test-others: (check-device-self-test-rest "others") check-recovery-hashes-self-test (check-build-record-self-test "code") (check-build-record-self-test "stamp") (check-build-record-self-test "record") (check-build-record-self-test "ram") (check-build-record-self-test "crates") check-driver-record-self-test

[private]
check-device-self-test-rest PART: (device-build "vave-firmware") (device-build "vave-firmware-test") (device-build "vave-firmware-emulator") (device-build "vave-dsp-check") (device-build "vave-prototype") (device-build "vave-store-check") (device-build "vave-firmware-store") (device-build "vave-firmware-store-read") (device-build "vave-firmware-store-sector")
    @scripts/once tree scripts/self-test-device-checks "$1"

# Check that the dependency hash changes with everything that can alter the recovery functions
[group('device')]
check-recovery-hashes-self-test: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/once tree scripts/self-test-recovery-hashes

# Check that no function outside the crates that may run from RAM can enter the list of the code in RAM, with every kind of name, where check-build-record-self-test tries five
[group('device')]
check-ram-code-names-self-test: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/once tree scripts/self-test-build-record names

# Check that check-device-build-record rejects unsafe code that the recovery hashes do not show, and outside crates that somebody changed. PART is code, stamp, record, ram, or crates
[group('device')]
check-build-record-self-test PART: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/once tree scripts/self-test-build-record "$1"

# Check that check-device-build-record rejects each of the three builds with the flash driver when the driver has other features than the name of the build says
[group('device')]
check-driver-record-self-test: (device-build "vave-firmware-store-read") (device-build "vave-firmware-store-sector") (device-build "vave-firmware-store")
    @scripts/once tree scripts/self-test-build-record driver

# Estimate the cycles of the slowest block and of a busy one, with each of their parts and its largest cost in any block, and of a frame of both decoders for samples, from the instructions that the emulator runs
[group('device')]
device-cost: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- cost target/device/vave-dsp-check.bin

# Record the lines of code that a build runs in the emulator, for ram-code-propose, which takes some minutes: vave-firmware-test while it times its songs, or vave-firmware while it plays its scenes. Best start from a build whose list, crates/vave-firmware/ram-code.txt or ram-code-release.txt, holds only its comments
[group('device')]
ram-code-record RECORDING IMAGE="vave-firmware-test": (device-build IMAGE)
    @scripts/propose-ram-code record "target/device/$2" "$1"

# Propose the lines of crates/vave-firmware/ram-code.txt, or of ram-code-release.txt for the IMAGE vave-firmware, that save the most missing lines of the cache in at most BYTES of RAM. RECORDING is what ram-code-record wrote for the same source and IMAGE
[group('device')]
ram-code-propose RECORDING BYTES="92916" IMAGE="vave-firmware-test": (device-build IMAGE)
    @scripts/propose-ram-code list "target/device/$3" "$1" "$2"

# Print crates/vave-firmware/ram-code.txt, or ram-code-release.txt for the IMAGE vave-firmware, in the order that leaves the code in the flash the most room to grow. The IMAGE has to link with the present order
[group('device')]
ram-code-order IMAGE="vave-firmware-test": (device-build IMAGE)
    @scripts/propose-ram-code order "target/device/$1"

# Check that the choice of the functions for RAM saves the most, stays within its limit, names nothing outside the crates that may run from RAM, and refuses recordings and builds that it cannot read, and that the order of these functions leaves the code in the flash the most room
[group('device')]
ram-code-propose-self-test: (device-build "vave-firmware-test")
    @scripts/once tree scripts/self-test-ram-code-choice
    @scripts/once tree scripts/self-test-ram-code-reach

# Let the test build time the songs of the real engine in the emulator, collect its reports as the host does, and check that the instructions of each song are within 3 % of those of device-cost
[group('device')]
check-device-song-times: (device-build "vave-firmware-test") (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- song-times target/device/vave-firmware-test.bin target/device/song-times.txt
    @scripts/emulator-runner run -- cost target/device/vave-dsp-check.bin >target/device/cost.txt
    @scripts/song-times-table --emulator target/device/song-times.txt target/device/cost.txt

# Let the host tool collect the times of both cores and those of the single instructions from the test build in the emulator, and check that core-times and instruction-times read them and that every result is right. The times are numbers of instructions
[group('device')]
check-device-core-times: (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- step-8 target/device/vave-firmware-test.bin target/device/step-8.txt
    @scripts/song-times-table --cores target/device/step-8.txt
    @scripts/emulator-runner run -- time-instructions target/device/vave-firmware-test.bin target/device/instruction-times.txt
    @scripts/song-times-table --instructions target/device/instruction-times.txt

# Print what the songs of the real engine and the small cases take on the unit, beside the estimate and the budget of the songs. FILE holds the answers to at least 109 status requests, which the test build gives after its second command play-demo
[group('device')]
song-times FILE: (device-build "vave-dsp-check")
    @scripts/emulator-runner run -- cost target/device/vave-dsp-check.bin >target/device/cost.txt
    @scripts/song-times-table "$1" target/device/cost.txt

# Print what the songs of the real engine take on the unit, beside a model of the chip with its caches, which takes some minutes. FILE holds the answers as for song-times, and the source has to be that of the image that gave them. CODE and DATA describe the caches as SIZE:WAYS:LINE:RULE:MISS, with KiB, bytes, lru, tree, fifo or random, and the cycles of a miss, alone and behind the line before. INTERRUPT gives the time of the instructions in an interrupt in tenths, and the lines that it uses beyond those that the emulator sees
[group('device')]
song-times-model FILE CODE="32:8:64:lru:746/484" DATA="32:8:64:lru:473/473" INTERRUPT="12:0": (device-build "vave-firmware-test")
    @scripts/emulator-runner run -- song-times-with-caches target/device/vave-firmware-test.bin target/device/song-times-model.txt "$2" "$3" "$4"
    @scripts/song-times-table --model "$1" target/device/song-times-model.txt

# Print what both cores of the unit take for the songs together, beside one alone, and how the work of one slows the other one down. Then say whether the kept division meets its threshold. FILES holds the output of just unit-step 8, or three of them when the first one is too near to a limit, and the source has to be that of the image
[group('device')]
core-times +FILES:
    @scripts/song-times-table --cores "$@"

# Print the times of single instructions, of the interrupt, and what the counters of stalls count. FILE holds the answers to at least 7 status requests, some seconds after just unit test time-instructions
[group('device')]
instruction-times FILE:
    @scripts/song-times-table --instructions "$1"

# Estimate the cycles that each screen of the interface needs, for a whole picture, for a later one, and for the slowest step, from the instructions that the emulator runs. One scene of the demo plays, then full clips, and then clips with long notes. Fails when a step needs more than 20 % of a block of audio
[group('device')]
device-drawing-cost: (device-build "vave-drawing-cost")
    @scripts/emulator-runner run -- drawing-cost target/device/vave-drawing-cost.bin

# Do the same as device-drawing-cost with all four scenes of the demo, with the kick and the clap, and with more pictures of fast values. The image stays in target/device until device-drawing-cost builds its own again
[group('device')]
device-drawing-cost-every-scene:
    @VAVE_EVERY_DRAWING=1 scripts/device-build vave-drawing-cost
    @scripts/emulator-runner run -- drawing-cost target/device/vave-drawing-cost.bin

# The Rust release that builds vave-unit for the Raspberry Pi 2 and the WebAssembly of both pages. Rustup checks each download against the published SHA-256.
pinned_toolchain := "1.100.1"

# Build vave-unit, the program that talks to the unit, as a static binary for the Raspberry Pi 2 into target/armv7-unknown-linux-musleabihf/release/vave-unit. Installs the pinned Rust release for it when that is missing
[group('host')]
unit-build:
    @scripts/unit-build "{{ pinned_toolchain }}"

# Draw each screen of the interface on the host into DIRECTORY, one PNG file each
[group('host')]
interface-screens DIRECTORY:
    @cargo run --quiet --locked --package vave-demo --example screens -- "$1"

# Play the demonstration song on the host into DIRECTORY, as song.wav, as track-1.wav to track-4.wav with one track each, and as song.md, a table of what enters when
[group('host')]
music DIRECTORY:
    @cargo run --quiet --locked --release --package vave-project --example music -- "$1"

# Draw the icons and characters of the interface and pack them into crates/vave-canvas/src/shapes.rs. The first run downloads Pillow, which it draws with, into target/interface-shapes
[group('host')]
interface-shapes:
    @scripts/interface-shapes write

# Fit the model that packs the icons and characters to them, write it to scripts/shape-model.json, and pack them with it. Takes more than a minute, and saves space after many icons have changed
[group('host')]
interface-shapes-train:
    @scripts/interface-shapes train

# Check that the map of what each control does on each screen keeps the rules for the interface, apart from the problems that it lists
[group('checks')]
check-interface-map:
    @python3 -I scripts/interface-map check "{{ interface_map }}"

# Check with a small map and changed copies of it that check-interface-map finds a violation of each rule and refuses a map that is not valid, and with a small program that check-interface-controls finds code that does not follow the map
[group('checks')]
check-interface-map-self-test:
    @python3 -I scripts/self-test-interface-map

# Check that the code of the interface follows the map: the lights of the buttons on each screen, also while a control is held, where each control leads, and that a control without a function changes nothing
[group('checks')]
check-interface-controls:
    @cargo build --quiet --locked --release --target-dir target --package vave-demo --example controls
    @python3 -I scripts/interface-map compare "{{ interface_map }}" target/release/examples/controls

# Print every place where the map of the interface breaks a rule, with the problem that lists it, and the counts for each rule
[group('host')]
interface-map-violations:
    @python3 -I scripts/interface-map list "{{ interface_map }}"

# Write the map of the interface into DIRECTORY as map.mmd, a Mermaid flowchart
[group('host')]
interface-map DIRECTORY:
    @python3 -I scripts/interface-map write "{{ interface_map }}" "$1"

# Check that assets/breaks holds only the files of the breaks, compare the breaks, their table, and their licence note with their checksums, and decode every block
[group('checks')]
check-breaks:
    @scripts/check-breaks-files assets/breaks
    @cargo nextest run ${CI:+--locked} --package vave-samples -E 'test(the_breaks_of_the_firmware)'

# Check with changed copies of assets/breaks that check-breaks rejects any other file and any changed one
[group('checks')]
check-breaks-self-test:
    @scripts/self-test-breaks-files

# Check that crates/vave-canvas/src/shapes.rs holds what interface-shapes draws and packs. The first run downloads Pillow into target/interface-shapes
[group('checks')]
check-interface-shapes:
    @scripts/interface-shapes check

# Build the page that simulates the interface into target/interface-page, and check its files. It holds the interface as WebAssembly and no firmware. Installs the pinned Rust release with its WebAssembly target when that is missing
[group('host')]
interface-page-build:
    @scripts/interface-page build "{{ pinned_toolchain }}"

# Build the page as interface-page-build does, for publishing. It fails when files are changed or untracked, or when the commit is not on origin/main as of the last fetch, because the page links the source of its commit
[group('host')]
interface-page-publishable:
    @scripts/interface-page publishable "{{ pinned_toolchain }}"

# Build both pages for publishing into target/pages, the simulation at its root and the emulator in emulator/, under the conditions of interface-page-publishable. It needs the toolchain that toolchain-install installs
[group('device')]
pages-publishable: interface-page-publishable
    @scripts/emulator-page publishable "{{ pinned_toolchain }}"
    @rm -rf target/pages
    @cp -R target/interface-page target/pages
    @cp -R target/emulator-page target/pages/emulator

# Publish both pages from main on GitHub Pages, where everyone can see them, if main is still the given commit, which was reviewed for publishing: check the settings of Pages, start its workflow, cancel it if it is for another commit, and wait for the end. A new kind of content on a page needs the owner's approval first
[group('host')]
interface-page-publish COMMIT:
    @scripts/publish-page "$1"

# Check with a stand-in for gh that the pages are published only with the right settings and from the right commit, and that no page is built for publishing from another source than a commit of main
[group('host')]
publish-page-self-test:
    @scripts/self-test-publish-page

# Check with stand-ins for Cargo and rustup that the page is built for publishing only from a commit on origin/main, and that a page with a wrong file fails
[group('host')]
interface-page-self-test:
    @scripts/self-test-interface-page

# Check that a page with a missing or another file, with a file that names something of this computer, or with a crate that its licences do not name, is rejected
[group('host')]
page-files-self-test:
    @scripts/self-test-page-files

# Show the page that simulates the interface: build it, and serve it on 127.0.0.1 only, at the given port, until Ctrl+C
[group('host')]
interface-page PORT="8643": interface-page-build
    @scripts/serve-page target/interface-page "$1"

# Report the size of the release build, the test build, and each other device image that was built before
[group('device')]
device-size: (device-build "vave-firmware") (device-build "vave-firmware-test")
    @scripts/device-size

# Run Clippy, rustdoc, and the feature documentation check on the emulator runner, which is a workspace of its own
[group('device')]
check-emulator-runner:
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner clippy --all-targets
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner doc --no-deps
    python3 -I scripts/check-feature-docs tools/vave-emulator-runner/Cargo.toml

# Run the tests of the emulator runner, which prove that its checks reject a song in the test build, silence or a level too high in the release build, a wrong start-up of the display, a corrupted result, and a changed or missing recovery core
[group('device')]
test-emulator-runner:
    CARGO_BUILD_WARNINGS=deny scripts/emulator-runner nextest run --no-tests=fail

# Show which emulator runs of all worktrees run now, and which wait for a place and in what order
[group('device')]
emulator-queue:
    @scripts/emulator-queue show

# Check with small programs in place of the emulator that its runs keep to the limit and to their order, that a killed run frees its place, and that a flash goes first
[group('device')]
emulator-queue-self-test:
    @scripts/once tree python3 -I scripts/self-test-emulator-queue

# Build, package, and check vave-firmware, vave-firmware-store, vave-firmware-load, vave-firmware-test, vave-firmware-store-read, or vave-firmware-store-sector as before a flash write, without the attestation and without contact to the recovery computer
[group('unit')]
flash-check IMAGE:
    @scripts/flash-gate check "$1"

# Check vave-firmware, vave-firmware-store, vave-firmware-load, vave-firmware-test, vave-firmware-store-read, or vave-firmware-store-sector and write it to the unit, through the recovery computer. The owner has to answer at a terminal, except for a test build that the attestation covers and whose unit has told a battery count in the last 10 minutes
[group('unit')]
flash IMAGE:
    @scripts/flash-gate flash "$1"

# Check vave-firmware, vave-firmware-store, vave-firmware-load, vave-firmware-test, vave-firmware-store-read, or vave-firmware-store-sector and write it to the unit with nobody at a terminal, also an audible build or one that is not attested. Only the coordinating agent runs it, and only after the owner has approved the flash in the chat of the current session. PACKAGE_SHA256 is what flash-check printed for this commit in this worktree. The unit must have told a battery count of at least 565 in the last 10 minutes, and no answer replaces that
[group('unit')]
flash-approved IMAGE PACKAGE_SHA256:
    @scripts/flash-gate approved "$1" "$2"

# Check the test build and write it to the unit in a bootstrap session, which needs the owner at a terminal and proves the recovery core that the attestation does not name yet
[group('unit')]
flash-bootstrap:
    @scripts/flash-gate bootstrap

# Check the test build and write it to the unit in the one bootstrap session that the owner permitted without being there. PACKAGE_SHA256 is what flash-check printed for this commit in this worktree. The unit must have told a battery count of at least 565 in the last 10 minutes, and no answer replaces that
[group('unit')]
flash-bootstrap-unattended PACKAGE_SHA256:
    @scripts/flash-gate bootstrap-unattended "$1"

# Write the package of a failed or interrupted write once more, after reading why it failed. Needs the same permission or answers as the first write, and after a write of flash-approved or flash-bootstrap-unattended their answers at a terminal. After the last one, the owner first lifts the stop
[group('unit')]
flash-repeat:
    @scripts/flash-gate repeat

# Write the attestation, which only the owner may do, at a terminal. The recovery core and the dates that it names come from the results of unit-prove
[group('unit')]
flash-attest: unit-build ram-reader-build
    @scripts/flash-attest

# Clear a stored failure of a recovery function, or lift the stop of a session, which only the owner may do, at a terminal. Clearing a failure also deletes every proof of that build, so the bootstrap session starts again. Lifting a stop deletes no proof
[group('unit')]
flash-forget-failure:
    @scripts/flash-forget-failure

# Switch the 5 V of the USB ports on, to charge the unit, or off. The recipe refuses to switch it on during a write or while one is incomplete
[group('unit')]
unit-power STATE:
    @scripts/flash-gate power "$1"

# Run a command of vave-unit on the recovery computer, which the unit is connected to: status, keep-alive, wait, test NAME, flash-chip, write-sector, sector, download-mode, or records FILE. write-sector erases one sector of the area for projects, and the build refuses if a project lies there
[group('unit')]
unit +COMMAND:
    @scripts/flash-gate unit "$@"

# Restart the unit from download mode, print its records first, and wait until it answers. The recipe refuses while a write is incomplete
[group('unit')]
unit-restart: unit-build ram-reader-build
    @scripts/flash-gate restart

# Trigger one recovery function in a bootstrap session and store the result for flash-attest: watchdog, failed-starts, usb-recovery, keep-alive, or rec
[group('unit')]
unit-prove NAME:
    @scripts/flash-gate prove "$1"

# Carry out one step of the test of the second processor in a bootstrap session: 1, 3, 4, 5, 8, and 7, in this order, or 9 at any time. Only the owner may do it, at a terminal and beside the unit, after unit-prove has proven every function but rec. Step 5 also checks the hold in download mode, and step 8 stores its times on the recovery computer. A step that does not pass stops the session
[group('unit')]
unit-step NUMBER:
    @scripts/flash-gate step "$1"

# Carry out one step of the test of the second processor without the owner, only with the build of an unattended session and after watchdog, failed-starts, usb-recovery, and keep-alive are proven. The order is 1, 3, 4, 5, 8, 7. A step that does not pass stops the session, and nothing is sent to the unit until the owner lifts the stop
[group('unit')]
unit-step-unattended NUMBER:
    @scripts/flash-gate step-unattended "$1"

# Time the songs of the test build on both processors, with nobody at a terminal, and print the table of core-times. Only the coordinating agent runs it, after a flash of vave-firmware-test that the owner has approved in the chat of the current session. It carries out only step 8 of the test of the second processor, which also plays about 3 s of the demo song without sound, writes no flash, and restarts the unit once at the start through its watchdog, as planned. It refuses after any other write, after one whose record names no approval, after a stop, and below a battery count of 565. After an end that starts with failed, nobody sends anything more to the unit, and the owner is told
[group('unit')]
unit-measure-cores:
    @scripts/flash-gate measure-cores

# Build and check the timing program with the optimization level s or 3 from a clean commit, run it in the RAM of the unit in download mode, start the firmware of the unit again, and print each measured cost beside the published one and the estimate. It writes no flash. If the unit hangs, a person has to switch it off and on
[group('unit')]
unit-timing LEVEL: unit-build
    @scripts/flash-gate timing "$1"

# Check with fake programs that the flash scripts refuse in every case in which they must, and that no failed check or failed write leads to another write or a restart
[group('unit')]
flash-gate-self-test:
    @scripts/once tree scripts/self-test-flash-gate
