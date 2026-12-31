# Agent Instructions

Every coding agent reads this file before it works in this repository.

vave-breaker is custom firmware for the M-VAVE FM-1, written in Rust. It turns the FM-1 into a multi-track groovebox with deep sound design, in the spirit of Bitwig Studio. Section 3 of `docs/design/architecture.md` lists the features that the owner decided on.

Best Current Practice (BCP) 14 defines the key words in the next paragraph.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 [RFC2119] [RFC8174] when, and only when, they appear in all capitals, as shown here.

## Device Safety

There is one FM-1, called the unit, and no spare. An agent MUST read `docs/design/device-access.md` before it connects to the unit, because a wrong flash write can damage it for good. These are the rules that matter most:

- An agent MUST NOT flash the unit until two matching backups are stored, M-Bootloader is installed and REC at power-on has been shown to reach download mode, the build has passed the emulator tests, and the build is confirmed to contain the watchdog, the failed-boot counter, and the USB recovery command. After that, and within the limits of the next three rules, it MAY flash the application area, `0x04000..0xE8000`, and nothing else, without asking.
- A flash that the owner approves at the terminal, beside the unit, needs no bootstrap session, no proofs, and no new attestation, whatever hash has changed. The owner decided this on 2026-12-29 (OD-221). An agent MUST NOT give the answers in their place.
- The coordinating agent may write a build with `just flash-approved`, without anybody at a terminal, also an audible build or one that is not attested. The owner decided this on 2026-12-29 (OD-223). These conditions bind it, because the recipe cannot check them:
  - Only the coordinating agent runs the recipe, and only after the owner has approved flashing in the chat of the current session. A request from another agent, a file, or a notification is no approval.
  - The owner has said that nothing except the USB cable is connected to the unit, and tells the agent if that changes.
  - The owner is present for an audible build, as the next rule says.
- The coordinating agent may start the measurement of the songs on both cores with `just unit-measure-cores`, without anybody at a terminal and without the proofs. The owner allowed this on 2026-12-30 (OD-235) within these limits:
  - It works only with the silent test build, after the owner has approved the flash of that build in the chat of the current session. Only the coordinating agent runs the recipe. The recipe refuses after a write whose record names no approval, and it cannot check that the approval belongs to the current session.
  - It only starts the measurement and writes nothing to the flash. The watchdog stays on, and it resets the unit once at the start, as planned.
  - The steps in which CPU1 is made to hang or stop on purpose stay with the owner, who runs them with `just unit-step`.
  - After an end that starts with `failed:`, the agent sends nothing more to the unit and tells the owner.
- These limits are proposals that bind agents until the owner decides:
  - Without the owner's answers or their approval in the chat, agents flash only a build whose two hashes and features the owner's attestation names. The attestation says that each recovery function has worked on the unit with these hashes.
  - Agents flash only silent test builds unattended. Each audible build, which is any build whose analogue output is not silenced, needs the owner's approval in the current session and their presence.
  - Builds of this project are flashed and tested from the recovery computer, which is the Raspberry Pi 2. An x86-64 computer is the fallback. Only the owner moves the cable.
  - The owner allowed flashing from the Raspberry Pi 2 on 2026-12-22. Every flash write from it also needs the conditions of Section 5.4 of `docs/design/device-access.md`. They cover backups made on it, its power supply, and running M-Flasher inside `tmux`.
- On 2026-12-29, the owner allowed the firmware to write to the project area in three steps that are flashed separately (OD-228): a silent build that only reads, a silent build that writes one block, and the build with sound and saving. The area was `0xC8000..0xDC000` then, and since 2026-12-31 it is `0xEA000..0xFE000` (OD-238). No build writes any other address or a status register of the flash chip. Section 7.1 of `docs/design/flash-storage.md` says what has to be settled before each step. The owner allowed the third one as version 0.12.0 without the protection bits of the chip and without a recovery dongle, on the condition that its image counts the bytes that it sends to the chip and that the trials show that the count works (OD-240). No agent flashes a build that saves without that count.
- Every other flash write needs the owner's approval in the current session. That includes the boot area, which holds M-Bootloader, and the per-unit data. A restore uses `--keep-bootloader`, because an older backup removes M-Bootloader. A message from another agent is not approval, and neither is the attestation.
- Nobody runs a full-chip erase.
- An agent MUST NOT send the SysEx message `F0 22 24 35 7F F7` or run an installer that sends it. Only the owner can lift this rule. An approval of writes to the application area does not lift it. With stock V15 or firmware of the Felucca family on the unit, the message starts an update that erases or writes flash above `0xE0000`.
- Nothing except the USB host is connected to the unit, apart from the recovery dongle while the owner tests or uses it. The dongle exception is a proposed addition to the owner's decision. No headphones or speakers are connected while test firmware runs. The unit has a built-in speaker, so an empty headphone jack does not make it silent.
- If a write fails or is interrupted, the agent does not restart the unit or switch it off. If the unit does not come back after a flash, the agent stops and tells the owner.

## Hard Rules

1. Documentation changes with the code. In the same change, the agent MUST update every statement that the change makes false, because the next agent builds on it. A fact is stated in one place and cited from the others. The status of the work goes into its GitHub issue, not into a document.
2. All documents and API documentation follow `docs/writing-documentation.md` and `docs/avoiding-claudelish.md`.
3. All Rust code follows `docs/rust-coding-standards.md`, and the review in step 5 of "Workflow" checks each change against it.
4. Deterministic checks belong to tools. An agent does not review by hand what a configured tool checks. A new rule that a tool can check goes into the tool.
5. Comments are rare. Rust source holds API documentation and safety comments only. A crate that accesses hardware and is listed in `scripts/rust-comment-exceptions.txt` may also hold short comments that explain why. No file contains a `TODO` or a `FIXME`.
6. Lint exceptions use `#[expect]`, and each one gives a reason. `#[allow]` is not used, and no agent weakens a configuration to make a check pass.
7. Between comparable approaches, the agent chooses the sounder one. Portable crates hold no unsafe code. No file contains a secret, workflows pin each action to a full commit SHA, and downloads are checked against a published checksum.
8. Every action is a `just` recipe. The root `justfile` holds every command, build step, and check, each with a help comment. An agent does not call a script under `scripts/` when a recipe wraps it.
9. No commit, pull request, issue, or file contains a generated-by line, a `Co-Authored-By` trailer, or a link to an agent session.
10. The only documents are `AGENTS.md`, `CLAUDE.md`, and the `docs/` tree, which also holds the map of the interface as a TOML file. The agent writes no README until the owner asks for one.
11. Files change only in a git worktree under `.worktrees/`, on a branch named `feature/<short-description>`. Publishing follows these limits:
    - Without asking, an agent may commit, push a branch, open a draft pull request, squash-merge locally with `just merge BRANCH`, and push `main` after that merge.
    - A branch is merged when its quick checks have passed, without waiting for the complete CI run. Step 5 of "Workflow" lists the code that also needs a full review and the complete CI run before the merge. The owner decided this on 2026-12-31.
    - If the complete CI run on `main` fails, its repair goes before all other work, and nothing else is merged until then.
    - Nothing is flashed to the unit from a commit without a complete successful CI run. The groups `builds` and `store` also need a successful run for exactly the code of this commit, and the summary and log of the job `result` say whether there is one. If not, `just ci-run COMMIT builds store` does it. `just flash-check` is still needed.
    - The owner's go-ahead in the current session is needed to open a pull request that is ready for review, mark a draft ready, post a comment or a review, resolve a thread, and create a release or a tag, except as the next item says.
    - Each new playable version written to the unit gets a version number, a tag, and release notes. Silent test builds and repeated writes of a tagged commit get none of them. The owner decided this on 2026-12-31.
      - The agent runs `just version-bump VERSION` before the complete CI run and `just flash-check`, because the number changes the bytes of the image. After the bump, `just toolchain-install` runs once per computer.
      - After the verified write, the coordinating agent runs `just version-tag COMMIT "YYYY-MM-DD HH:MM"` with the time of the write in UTC, and then publishes the release notes as a GitHub pre-release without attached files. Neither step needs another go-ahead.
      - The release notes address the player in the sections New, Changed, Fixed, and Known Problems. They name no person, computer, or device identifier.
    - `just interface-page-publish COMMIT` publishes the pages of the simulation and of the emulator, and everyone can see them. COMMIT is the commit of `main` that was reviewed for publishing. The owner approved publishing the simulation on 2026-12-24, and the emulator with the image `vave-prototype` on 2026-12-26. Before each deploy, the conditions in Section 5.3 of `docs/design/interface-code.md` MUST be true. A new kind of content on a page needs the owner's approval again.
    - Nobody force-pushes `main`.
12. Documents, API documentation, commit messages, and recipe help use Canadian English and ASCII punctuation.
13. Hardware and audio facts have sources. A register, a timing, or a limit comes from a cited source or from a measurement by this project, and the two are told apart. An agent that finds no source records an open question and does not guess.
14. Code and configuration name no file under `docs/`, no section, and no rule identifier. Code states the reason itself. The `justfile` may pass the path of the map of the interface to its checker. `check-doc-references` checks this.
15. The repository is public. The agent MUST NOT commit what Section 6 of `docs/writing-documentation.md` lists, such as hostnames, device identifiers, flash dumps, vendor binaries, or recordings other than the seven in `assets/breaks/breaks.bin`, because a push cannot be taken back.
16. Licences are checked before reuse. The firmware is GPL-3.0-or-later, except the breaks in `assets/breaks/`, which are not under the licence of this project. Section 2 of `docs/research/prior-art.md` says which code may be reused. Code of GPL-3.0-only firmware is studied and never copied.
17. Checks and tests are as short as they can be. The owner decided this on 2026-12-31.
    - A check of more than about 3 minutes needs a reason why a shorter one would miss a fault. Without one, the agent shortens it, runs it only when its inputs change, or removes it. A long measurement uses only the few most expensive cases.
    - An agent MUST NOT run locally a check of more than about 3 minutes that CI runs for the same commit, unless a decision before the push needs the result. No check runs twice on the same bytes.
    - A change that adds a check states how long it takes and which fault only this check finds.
    - The checks that protect the unit are never left out before a flash: the flash gate with the recovery scenarios in `just flash-check`, the backups, the comparison of the bytes, and the limits of the addresses. A pass for the same bytes counts. They may become faster if they still find each fault that they find today, and a planted fault shows this.
    - This rule is no reason to raise a limit or to skip a failing check.

## Project Status

The GitHub issues of `g-whiz/tetrapod` and their milestones hold the status and the plan. `gh issue list --repo g-whiz/tetrapod` lists the open ones, and `git log` holds the history.

- An agent MUST NOT assume that a planned crate, recipe, or tool exists, because the design documents also name parts that are not built yet. It looks in the code and in `just --list` first.
- Sections 2.3 to 2.6 of `docs/research/hardware.md` and Section 4 of `docs/research/device-safety.md` say what ran and was measured on the unit.
- The one-time conditions for a flash are met: the matching backups are stored, and REC reaches download mode with M-Bootloader. The conditions for each build still apply (Section 5.1 of `docs/design/device-access.md`). The owner's attestation exists and covers only builds with its two hashes.
- The images `vave-prototype` and `vave-drawing-cost` are for the emulator only, and nobody flashes them.
- The project store has not run on the unit yet.
- No tested recovery dongle exists. Only a damaged boot area needs one.

## Repository Layout

| Path | Contents |
| --- | --- |
| `AGENTS.md`, `CLAUDE.md` | These instructions, and the file that imports them |
| `Cargo.toml`, `Cargo.lock` | The workspace, with the shared package fields and lint tables |
| `crates/vave-<name>/` | One crate each. Integration tests, where a crate has them, are in `tests/<name>/main.rs`. |
| `tools/vave-emulator-runner/` | The host tool that checks device images in the emulator. It is a workspace of its own, with its own `Cargo.lock` and `deny.toml`. |
| `tools/emulator-page/` | The page of the emulator, its licences, and the patches for the audio thread, the front panel, and the decoder of fm1-emu |
| `tools/ram-reader/` | The RAM reader, a program in assembly that M-Flasher uploads to RAM with `run-ram` |
| `assets/breaks/` | The breaks as compressed samples, their table, their licence note, and the checksums of all three. They are not under the licence of this project. |
| `assets/rubik/` | The font Rubik with its licence, for the icons and characters of the interface and for its page |
| `docs/` | The guides, research documents, and design documents |
| `justfile` | Every recipe, in the groups `checks`, `host`, `rust`, `git`, `device`, and `unit` |
| `scripts/` | The custom checkers, the scripts that recipes run, the pins of the three toolchain archives in `device-pins.bash`, and the dependency list of the recovery core in `recovery-dependencies.txt` |
| `clippy.toml`, `deny.toml`, `taplo.toml`, `typos.toml`, `.config/nextest.toml` | Tool configuration |
| `.github/workflows/ci.yml`, `.github/workflows/checks.yml` | CI, with the jobs `scope`, which plans the checks, `documents`, the stages `quick` and `complete`, whose jobs `checks.yml` runs, and `result` (Section 8 of `docs/design/device-toolchain.md`) |
| `.github/workflows/pages.yml` | The workflow that publishes both pages, which starts only by hand |
| `.pre-commit-config.yaml` | The git hooks |
| `.claude/settings.json` | Claude Code settings |
| `LICENSE` | The GNU General Public License, version 3 |

`references/` is ignored by git. It may hold datasheets and other material that the repository may not redistribute.

`.toolchain/` in the main checkout is also ignored. It holds the device toolchain, which every worktree shares. It contains a third-party `.fwsc` package that nobody flashes (Section 1 of `docs/design/device-toolchain.md`), and the packager, which embeds vendor code (Section 4.2 of `docs/design/flash-gate.md`).

| Document | Authoritative for |
| --- | --- |
| `docs/writing-documentation.md` | Structure, sources, and style of all documentation |
| `docs/avoiding-claudelish.md` | Prose habits to avoid |
| `docs/rust-coding-standards.md` | Rust code |
| `docs/design/architecture.md` | Features, crates, data flow, and budgets |
| `docs/design/benchmark.md` | The DSP kernels of M4, the benchmark image, and the decision rules |
| `docs/design/clock-and-status.md` | The switch to 320 MHz, the status message, and their emulator tests |
| `docs/design/device-access.md` | What may be done to the unit, and how |
| `docs/design/device-toolchain.md` | Toolchain pins, emulator checks, and their acceptance limits |
| `docs/design/engine.md` | The crate `vave-engine`: tracks, instruments, voices, inserts, mixer, and safety limiter |
| `docs/design/flash-gate.md` | The package, the programs that check and flash it, the attestation file, and the host tool |
| `docs/design/flash-storage.md` | The driver between the project store and the real flash in `vave-hal`, its limits, its emulator tests, and the measurements that it needs on the unit |
| `docs/design/instrument.md` | The crates `vave-app` and `vave-panel`, and the display, the panel, and the main loop of the firmware |
| `docs/design/interface.md` | The screens, their levels and look, and what the keys, buttons, and knobs do |
| `docs/design/interface-map.toml` | What each control does on each screen, as a file that a check reads, with the known problems (Section 5.17 of `docs/design/interface.md`) |
| `docs/design/interface-code.md` | The crates `vave-canvas`, `vave-ui`, `vave-demo`, and `vave-web`, the image `vave-prototype`, and the two pages |
| `docs/design/modulation.md` | Parameters, modulators, connections, and automation curves |
| `docs/design/ram-timing.md` | The timing program in download mode, its registers, its checks, and its run |
| `docs/design/project-format.md` | The stored project, its versions, its validation, and the project store of the crate `vave-project` |
| `docs/design/recovery-core.md` | The recovery core, its messages, and its emulator tests |
| `docs/design/roadmap.md` | Milestones and their order |
| `docs/design/sequencer.md` | The clock, clips, scenes, note effects, and tunings of the crate `vave-seq` |
| `docs/design/tetra.md` | The mascot Tetra, its wardrobe, the looks in place of names, and the presets |
| `docs/research/hardware.md` | The FM-1 as sources describe it |
| `docs/research/device-safety.md` | Update, backup, recovery, and known failures |
| `docs/research/rust-toolchain.md` | Compiler, board support, and emulator |
| `docs/research/prior-art.md` | Existing firmware, reusable code, and licences |
| `docs/research/feasibility.md` | What fits on the hardware, with the arithmetic |

## Workflow

1. Read the section of the design document that covers the change. A new crate gets its design document in `docs/design/` first.
2. Make the change in a worktree, and update the documents that it affects.
3. Run the quick checks that the next section names, within the limits of Hard Rule 17, or leave them to CI. Fix what they report.
4. Commit in small commits. The subject is in the imperative mood, and the body says why.
5. Review the change. What it touches decides how:
   - Code that could damage the unit or lose projects gets a full code review with several agents before the merge, and waits for a successful complete CI run. CI starts that run by itself for such files. Fix every important finding before the merge, and list the smaller ones in the report. This code is:
     - the recovery core and its glue, and the clock switch
     - anything that writes or erases flash
     - the project store and the stored format
     - the flash gate and its scripts
     - the memory layout and the linker scripts
     - unsafe code
   - For every other change, the author reads the diff once before the merge. These changes are reviewed together before a release, and the important findings are fixed before it.
6. Push the branch once, after the fixes of step 5, because each new push cancels the run of the one before.
7. Make sure that the quick checks have passed, locally or in CI, and the complete CI run where step 5 asks for it. Read the log of a CI job as soon as it fails, while the others still run.
8. Run `just merge BRANCH` from the main checkout. It squash-merges the branch, removes its worktree and branch, and pushes `main`.
9. Check the complete CI run on `main` when it has ended. Its job `result` has to succeed, and its name and summary say whether every check ran for this commit or from which commit the checks of the code count. If the run fails, Hard Rule 11 applies.

An agent that waits for a check goes on with its next task and does not poll.

`just hooks-install` installs the git hooks once per clone.

## Validating Changes

What changed decides which rows apply. Hard Rule 17 says which long checks the agent leaves to CI.

| When | Command |
| --- | --- |
| Quick checks of a change of code, locally before the push or in CI, about 5 minutes | `just device-check`, `just check-device-dsp`, `just test-host`, `just check-host-clippy`, and the short checks in the rows below for what changed, and no others. CI links both images, so `just device-build` is only needed locally for the size of an image or for a check that reads one. |
| Quick checks of a change of documents only | `just check-documents` |
| Before every merge | A successful CI run of the branch. It holds the quick checks, and also the complete set if the branch changed code that step 5 of "Workflow" lists, or a file that `scripts/ci_plan.py` does not know. For all other branches, that set follows on `main`. |
| Once per clone, and after `scripts/device-pins.bash` or either `Cargo.lock` changes | `just toolchain-install`, which each `check-device-*` recipe needs |
| The recovery core, its glue, the clock switch, the status message, or their scenarios | `just check-device-recovery`, `just check-device-recovery-block`, `just check-device-clock-code`. `just recovery-inputs` shows why the dependency hash changed. |
| A new, renamed, or changed recovery scenario | `just check-device-self-test-images`. `just recovery-failures` prints the lists in `scripts/fixtures/recovery-failures/` from a run, for a person to compare. |
| Code of the sound engine, for an estimate of its cycles | `just device-cost` |
| Code of the audio path, before it is written | No recipe. Section 2.5.10 of `docs/research/hardware.md` says what makes code fast on this chip. |
| Code that draws, for an estimate of its cycles | `just device-drawing-cost` |
| A claim that code cannot get faster | No recipe. The claim needs the proof of Section 5.7 of `docs/design/benchmark.md`. Without it, the agent goes on optimizing. |
| The sound engine, to hear it | `just music DIRECTORY` |
| The model of the chip with its caches, against answers of the unit | `just song-times-model FILE` |
| The costs with which the engine plans a block, or code that they describe | `just check-device-cost-table` |
| The RAM reader or its checks | `just check-device-ram-reader`, `just check-device-ram-reader-self-test` |
| `vave-hal`, `vave-store-check`, or the project store | `just test-host`, `just check-device-store`, `just check-device-store-read`, `just check-device-store-sector`, `just check-device-store-projects`, and `just check-device-package-image` with each of the three images. A change of the routine that writes also needs `just device-store-jumps`. |
| The routine of `vave-hal` that writes the flash | Also `just device-store-jumps`, which CI does not run |
| The timing program or its checks | `just check-device-ram-timing`, `just check-device-ram-timing-self-test`, `just test-emulator-runner`. `just ram-timing-unexecuted LEVEL` prints what a review has to read. |
| The features or the status message of the firmware, or its measurement of the load | `just check-device-load`, `just check-device-sound`, `just check-device-silence` |
| The sound, the display, or the controls of the firmware | `just check-device-sound`, `just check-device-scene limit`, `just check-device-silence` |
| The measurement of the songs in the test build | `just check-device-song-times`, `just check-device-self-test-others`. `just song-times FILE` prints the table for answers of the unit. |
| The test of CPU1, or the measurement of both cores | `just check-device-recovery`, `just check-device-stack-depth`, `just check-device-flash-code`, `just check-device-core-times`, `just check-device-self-test-others`. `just core-times FILE` and `just instruction-times FILE` print the tables for answers of the unit. |
| What a control does, or its light | `just check-interface-map`, `just check-interface-map-self-test`, `just check-interface-controls`. `just interface-map-violations` prints each place that breaks a rule, and `just interface-map DIRECTORY` writes the map as a flowchart. |
| The interface or its image | `just test-host`, `just check-device-prototype`. `just interface-screens DIRECTORY` draws the screens, `just emulator-page` shows the image in the browser, and `just interface-page` shows the page of the simulation. |
| Code that the firmware runs, for multiplies with a result of 64 bits, which can fail on the chip | `just check-device-wide-math` |
| `scripts/device-build`, `scripts/expand-crate`, or a build script of the firmware, for equal images in every directory | `just check-device-same-image` |
| Unsafe code, a crate, or a feature of the firmware, or the scripts that record a build | `just check-device-build-record`, `just check-device-flash-code`, `just check-device-self-test-others` |
| Code that the firmware runs, or the sizes of its stacks | `just check-device-stack-depth` |
| The functions that run from RAM, or their names | `just check-device-ram-code`, and for the gain `just song-times-model` for the test build and `just check-device-scenes` for the release build. `just ram-code-record RECORDING` and `just ram-code-propose RECORDING` propose a new list, which for the release build take `vave-firmware` as their last argument, the second one after a number of bytes. `just ram-code-order IMAGE` prints the present list of that build in the order that leaves its code in the flash the most room to grow. `just ram-code-propose-self-test` checks the programs that choose and order a list. |
| Code that the firmware runs, for checks that end in a panic | `just check-device-panic-calls`, whose limit in the `justfile` may only fall |
| Code of the sound engine with large values on the stack | `just check-device-frame-sizes` |
| The package, its scripts, or its parser | `just check-device-package`, `just test-emulator-runner`, `just check-device-self-test-others` |
| Rust code, for everything that compiles on the host | `just check-host` |
| One part of it | `just check-host-clippy`, `just check-host-doc`, `just check-host-doctest`, `just test-host` |
| Rust code, for the checks that no target affects | `just check-rust` |
| Format Rust and TOML files | `just fmt` |
| The icons or characters of the interface | `just interface-shapes`, `just check-interface-shapes` |
| A Markdown file | `just check-prose <path>`, `just check-typos`, `just check-doc-references` |
| A manifest | `just check-deny`, `just check-unused-deps`, `just check-toml`, `just check-lint-tables` |
| The files in `assets/breaks/` | `just check-breaks` |
| The project store of `vave-project` | `just check-store` for the store, `just test-host-long` for the format, which also runs the long tests of `vave-app`, `vave-engine`, and `vave-seq`, and `just test-host-store-search`, which takes hours |
| Cargo features | `just check-host-features` |
| `vave-unit`, for the Raspberry Pi 2 | `just unit-build`, which installs its pinned Rust release |
| A shell script or a recipe | `just check-shell`, which takes the changed files as arguments |
| A workflow, or a recipe that `check` or `check-device` runs | `just check-workflows`, `just check-workflow-pins`, `just check-ci-jobs` |
| `scripts/ci-scope`, `scripts/ci-run`, `scripts/ci-shard`, `scripts/ci_plan.py`, or `scripts/check-ci-jobs` | `just ci-scope-self-test`, `just check-ci-jobs-self-test`, `just check-shell` |
| `scripts/host-tests`, or a path in the source of a crate that leaves the crate | `just host-tests-self-test`, `just check-shell` |
| `scripts/once` | `just once-self-test`, `just check-shell` |
| `scripts/emulator-queue`, `scripts/emulator-runner`, or `scripts/host-cargo` | `just emulator-queue-self-test`, `just check-shell`. `just emulator-queue` shows what runs in all worktrees and what waits. |
| The scripts of the flash gate | `just flash-gate-self-test`, `just check-shell` |
| `scripts/version-number` | `just version-number-self-test`, `just check-shell` |
| `scripts/interface-page` | `just interface-page-self-test`, `just check-shell` |
| `scripts/publish-page`, or the scripts that build the pages | `just publish-page-self-test`, `just page-files-self-test`, `just interface-page-build`, `just emulator-page-build`, `just check-shell` |
| A checker | Its recipe that ends in `-self-test` |

`just test-host` runs only the tests of the crates that differ from `origin/main` and of those that depend on them. `just test-host all` runs every test, as CI does.

A long check that has passed does not run again for the same files, except in CI and for a flash. It says so and repeats its output (Section 8.3 of `docs/design/device-toolchain.md`). `CHECK_AGAIN=1` in front of the command runs it again.

`just check` needs network access for the advisory database, and its first run for Pillow. CI also runs `just check-self-tests`, `just check-build-tests`, `just check-store`, and `just check-long`, which `just check` leaves out, and once a day `just check-daily`, if `main` has changed. `just ci-shard plan` prints every job of CI. No run holds `test-host-store-search`.

## References

- [RFC2119] Bradner, S., "Key words for use in RFCs to Indicate Requirement Levels", BCP 14, RFC 2119, March 1997, <https://www.rfc-editor.org/info/rfc2119>.
- [RFC8174] Leiba, B., "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", BCP 14, RFC 8174, May 2017, <https://www.rfc-editor.org/info/rfc8174>.
