# Flash Gate

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-31 |
| Applies to | The programs that package a build, check it, write it to the unit, and talk to the unit |

## Abstract

The flash gate turns a linked build into a package, checks that package, and writes it to the unit. The emulator checks run on the development computer. The Raspberry Pi 2 checks its own state, compares the hash of the package, and runs M-Flasher. This document specifies the programs, the attestation file, the settings outside the repository, the bootstrap mode, the host tool for messages, and the tests that need no unit.

## 1. Introduction

Everything in this document is a proposal, except where it cites an owner decision. `docs/design/device-access.md` holds the requirements: Section 5 the conditions, Section 6 the permissions, Section 8 the checks, and Section 9 the recovery functions. This document says how the programs of Section 3 meet them.

One run builds, checks, and writes. It exports the current commit with `git archive` into the directory `target/flash/run/`, which it empties first and which only one run can use at a time. One commit gives the same image there, in each worktree, and in CI, so the checks of the other two hold for the image that is flashed (Section 3.4 of `docs/design/device-toolchain.md`). Everything is built there with empty target directories, and the scripts of the export run the checks, so a stale result cannot let a package through. A run shares these things with earlier ones: the pinned device toolchain, the crates that `toolchain-install` fetched (Section 5.1), the Rust release and the Cargo settings of the user, which build `vave-unit` and the emulator runner, a recent battery count, and for `flash-approved` the stamp of Section 5.2.

The parts that do not need each other run side by side:

- Both images are built at the same time, the test build in a second copy of the export, `target/flash/run/test-source/`, because Cargo lets only one build use a target directory. `device-build` reads no stamp in either copy. Meanwhile the run builds `vave-unit`, and builds and checks the RAM reader, which also builds the emulator runner.
- The emulator checks of the images run beside each other and beside the checks that read the linked files. They still start after the check of the package, and on the application in it.
- `flash-gate` waits for each of these programs and reads its status and its output. The first refusal in the fixed order of the checks ends the run. At its end, also after a signal, the run stops every program that still runs. It kills one that needs more than 5 s and names it. It deletes the copies only when none of these programs is left.

On the development computer, which other work kept busy, `just flash-check` took 266 s for the test build and 443 s for the release build when each part waited for the one before. With this order, two runs for the test build took 231 s and 315 s, and two for the release build took 196 s and 219 s (measured by this project on 2026-12-31). The slowest run waited 65 s for places in the emulator, and its recovery scenarios then got 4 threads in place of 8.

A build in the worktree is not safe, because Cargo compares the times of files and keeps two target directories for the image and for the lint. This project tried it on 2026-12-24: flash code in `tone.rs`, a build that was interrupted before the lint, and the old file put back with its old time. The next build in the worktree kept the image with the flash code, and its record showed none.

## 2. Terminology

Section 3 of `docs/design/device-access.md` defines the unit, download mode, the kinds of build, bootstrap session, and attestation. Section 2 of `docs/design/device-toolchain.md` defines the runner and the raw image.

- gate: The programs of Section 3 that decide whether a package may be written.
- package: A `.fwsc` file, the format that M-Flasher installs.
- development computer: The x86-64 computer with the device toolchain.
- plan: The list of sectors that M-Flasher prints before it writes.
- write marker: A file on the Raspberry Pi 2 that exists while a write is incomplete (Section 8.3).

## 3. Programs

| Program | Language | Runs on | Task |
| --- | --- | --- | --- |
| `scripts/device-package` | Shell | Development computer | Makes the package (Section 4) |
| `scripts/check-package` | Shell | Development computer | Compares the application in the package with the linked file (Section 4.3) |
| `scripts/build-record`, `scripts/expand-crate`, and `scripts/check-build-record` | Python | Development computer | Record what a build consists of, and refuse what the two hashes do not cover (Section 5.1) |
| `scripts/check-crates` | Python | Development computer | Compares the files of the outside crates with the pinned ones (Section 5.1) |
| `scripts/flash-gate` | Shell | Development computer | Runs the checks, copies the files to the Raspberry Pi 2, and starts the write |
| `scripts/flash-confirm` | Shell | Development computer | Asks the owner at the keyboard (Section 7) |
| `scripts/flash-attest` | Shell | Development computer | Writes the attestation from the results on the Raspberry Pi 2 and the owner's answers (Section 6.2) |
| `scripts/flash-forget-failure` | Shell | Development computer | Clears a stored failure of a recovery function, or the stop of a session, for the owner (Sections 7.2 and 7.3) |
| `scripts/flash-unit` | Shell | Raspberry Pi 2 | Checks that computer, runs M-Flasher (Section 8), proves the recovery functions (Section 7.2), carries out the steps of the test of CPU1 (Sections 7.3 and 7.5), and runs the timing program (Section 8 of `docs/design/ram-timing.md`) |
| Check `package` of `tools/vave-emulator-runner` | Rust | Development computer | Parses the package and extracts the application |
| `crates/vave-unit` | Rust | Raspberry Pi 2 | Sends messages, and decodes answers and records (Section 9) |
| `tools/ram-reader/` | Assembly | The unit, from RAM | Answers reads of the records (Section 10) |

`scripts/flash-common.bash` holds what `flash-gate`, `flash-confirm`, `flash-attest`, and `flash-forget-failure` share. The scripts call the Raspberry Pi 2 the recovery computer. The recipes are `flash-check IMAGE`, `flash IMAGE`, `flash-approved IMAGE PACKAGE_SHA256`, `flash-bootstrap`, `flash-bootstrap-unattended PACKAGE_SHA256`, `flash-repeat`, `flash-attest`, `flash-forget-failure`, `unit-power on|off`, `unit COMMAND`, `unit-restart`, `unit-prove NAME`, `unit-step NUMBER`, `unit-step-unattended NUMBER`, `unit-measure-cores`, and `unit-timing LEVEL`.

`flash-check` makes only the checks of the build and the package, and it prints the two hashes of the recovery core and the features. It contacts neither the Raspberry Pi 2 nor the unit, and it reads neither the settings nor the attestation, so that it also works before a bootstrap session. After a complete success it writes the stamp of Section 5.2.

`IMAGE` is `vave-firmware-test`, `vave-firmware-store-read`, `vave-firmware-store-sector`, `vave-firmware-store`, `vave-firmware-load`, or `vave-firmware`. The second one is the test build that also reads the flash chip, and the third one can also write one sector of the project area (Section 7.1 of `docs/design/flash-storage.md`). Each of the two takes the place of the test build in every check of the gate, also in those with two builds. The fourth one is audible, saves projects, and takes the place of the release build. The fifth one is the same with the measurement of its load, and passes the same checks. The gate refuses every other image, because the emulator log writes to a register that reports faults on the chip.

## 4. Package

### 4.1. Making It

The packager is `fm1-cli` of fm1-rust, at the revision that pins `fm1`. Its source is in the git checkout of the device toolchain, but its dependencies are not. `toolchain-install` therefore builds it too, with `--locked`, and with `--no-default-features` to leave out its USB commands.

The only input is the linked file `target/device/IMAGE.elf`. The packager writes a `.bin` and a `.fwsc` beside its input and would replace the raw image, so `scripts/device-package` first copies the file to a directory of its own. The program is called `fm1`, and the script runs this command:

```sh
fm1 package /tmp/package/vave-firmware-test.elf --product-id FM-1_902
```

M-Flasher installs a package only if the identity names the connected model before the underscore [MF-OPS]. The release build has the identity `FM-1_901`, the default of the packager, and the three test builds have `FM-1_902`. M-Flasher prints the identity in its plan, so the plan shows which build it would write. The SHA-256 of the package stays the check that decides (Section 8.2).

With `--app-only`, the packager refuses an application that reaches beyond physical `0x93000` and a file with separate assets [CLI-RUN]. The script therefore leaves this option out for every build, because each of them holds data in the section `.fm1_assets` behind the code (Section 5 of `docs/design/device-toolchain.md`). The code of each build may therefore reach beyond `0x93000` too. Code and data together have to end before `0xC4000`, because the linker gives them no more room. The written range has to end at `0xE8000` at the latest, which `flash-gate` and `check-package` check for every build. Both take this limit from `scripts/application-area-end.txt`, so it stands in one place. The pinned packager stops earlier and refuses a file whose code and data end beyond `0xE0000`.

### 4.2. Content

The package holds a header with the identity, and one entry, `flash.bin`. It has no `VM` or `USR` record and no signature. In `flash.bin`, `0x00000..0x04000` holds only `FF` in place of the boot area. The records `app_area_head`, `app.bin`, and `assets.bin` start at `0x04000`, and the application starts at `0x04120`. Both are scrambled with the chip key `0x980F`, and the end is filled to a whole sector [CLI-FWSC].

The third record holds the breaks in the release build and the table of the measurements in the test build. It starts at the first sector behind the application, is scrambled with the same key, and has a CRC of its own. The unused bytes in front of and behind it are `FF` in the flash.

M-Flasher takes only the part from `0x04000` to the end of `flash.bin`, and writes the sectors that differ. Its command `firmware` never writes the boot area. Before the first write it saves a backup [MF-OPS].

No vendor code is in the package. The program `fm1` itself embeds the first 16 KiB of stock V15, which it uses only with `--firmware-hub` [CLI-HUB]. The gate never passes that option. The program stays in `.toolchain/` and the package in `target/`, which git ignores, and `.gitignore` also has the entry `*.fwsc`.

### 4.3. Unpacking and Running It

The runner has the check `package PACKAGE OUTPUT`. Its parser shares no code with `fm1-cli`, because an error in the packager would otherwise pass its own check. The parser of fm1-emu does not fit, because it needs a boot area [EMU-FWSC].

The check accepts only the shape of Section 4.2, and it accounts for every byte: a byte belongs to the application, or it has the one value that the format allows there. It refuses a second entry, a further record other than `assets.bin` at the first sector behind the application, a wrong CRC, a boot area with a byte other than `FF`, and an image that ends beyond the application area or inside a sector. It accepts only the two identities of Section 4.1. It also refuses an application that holds the address of the log register, because only an image for the emulator writes there.

The check prints the identity and the written range, and it extracts the application. `flash-gate` refuses with `the package names another build` if the identity is not that of the requested image.

`scripts/check-package` also compares the application with the linked file. The packager fills the gaps between load segments with `FF`, but the linker leaves zeros between the sections inside one segment. No single value of `llvm-objcopy --gap-fill` therefore gives the bytes of the package.

The script extracts the linked file twice, with `0x00` and with `0xFF` in the gaps. It refuses an application of another length or with a byte that differs from both extracts. Each byte of a section must then be equal, and a byte in a gap is one of the two fill values. The checks that read the linked file therefore hold for the package too.

`just device-package IMAGE` builds, packs, and checks one image. It leaves the package and its application in `target/device/package/` only if the check passes, and it removes an earlier package of any image first.

The gate then runs every emulator check on the extracted application, with all recovery and clock scenarios, unless a stamp stands for them (Section 5.2). `just check-device-package-image` leaves out the scenarios that do not boot this application. The scenarios need a release build and a test build. The one that is not packaged takes part as a raw image, so no second package exists that someone could flash by mistake.

## 5. Checks

The rows are those of Section 8.1 of `docs/design/device-access.md`, in the same order, with one more each for the pinned crates, the code in RAM, and the saved projects. "Dev" is the development computer, and "Pi" is the Raspberry Pi 2. Each message follows `refused: `, and the program then exits with status 1. A check also refuses if its program is missing or fails for another reason.

| Check | Where, and which program | Message |
| --- | --- | --- |
| Two backups | Pi, `flash-unit` hashes both files. `flash-gate` passes the attested values. | `backup N does not match the attestation` |
| M-Bootloader and REC | Dev, `flash-gate` | `the attestation names no M-Bootloader test` |
| Emulator tests | Dev, runner: `sound`, `silence`, and `recovery` | `the emulator check NAME failed`, or `the emulator check NAME did not say that it passed` |
| Recovery functions | Dev, runner: `recovery` | `the emulator check recovery failed` |
| Proven recovery core, or the owner's answers | Dev, `recovery-hashes` and `flash-gate`, not in bootstrap mode | `not attested, so the build needs the owner at a terminal: the core hash, the dependency hash`, with only what differs, `this test build needs the owner at a terminal`, or `no date for FUNCTION` for a damaged attestation |
| No failed recovery function | Pi, `flash-unit`, in every mode | `NAME has failed on the unit with this recovery core` |
| Covered code | Dev, `check-build-record`, in every mode | `the recovery hashes do not cover the build`, or `the features of the build cannot be read` |
| Features | Dev, `flash-gate`, the kind in every mode and the attested ones not in bootstrap mode | `the features are not those of IMAGE`, or the message `not attested` of the row above with `the feature NAME` |
| Parameters | Dev, runner: `recovery-block` | `the parameters are not those of this build` |
| Clean commit and toolchain | Dev, `flash-gate` with git and `device-toolchain.bash` | `the worktree has changes`, `the commit cannot be exported`, or `the pinned toolchain cannot be used` |
| Pinned crates | Dev, `check-crates`, in every mode and before `unit-timing` | `a crate is not the pinned one` |
| Application area | Dev, runner: `package`. Pi, `flash-unit` with the plan. | `the package check failed`, `the package writes outside the application area`, or `the end of the application area cannot be read` |
| Only the store is written | Dev, runner: `recovery` compares the flash after each scenario | `the image wrote to flash` |
| Saved projects, only for `vave-firmware-store` and `vave-firmware-load` | Dev, runner: `saving` | `the emulator check saving failed`, or `the emulator check saving did not say that it passed` |
| Flash routine | Dev, `check-flash-code` | `the image holds flash code` |
| 320 MHz | Dev, runner: `recovery` and `recovery-block`, and `check-clock-code` | `the clock check failed` |
| Code in RAM of both builds | Dev, `check-ram-code` with the lists of the exported commit, in every mode that builds the firmware | `the check of the code in RAM failed` |
| Silent test build | Dev, runner: `silence` | `the analogue output is not silent` |
| Audible build | Dev, runner: `sound`, then `flash-confirm` | `an audible build needs the owner at a terminal` |
| Battery | Pi, `vave-unit status`, or the owner's answer from `flash-confirm` | `the battery count is below 565` or `no battery count from the last 10 minutes`, each with the last count and its age |
| Conditions of the Raspberry Pi 2 | Pi, `flash-unit` | `undervoltage since the 5 V was switched off`, `undervoltage now`, `the 5 V is still on`, or `not in tmux with a terminal` |
| One unit | Pi, `flash-unit` with `lsusb` and `m-flasher find` | `found N units in download mode, expected 1` |
| Same package | Pi, `flash-unit` with `sha256sum` | `the package is not the one that passed` |

On the Raspberry Pi 2, the errors that programs print go to a file of the attempt. A refusal there shows the last five lines of that file and the directory of the attempt. If the unit is in download mode, it also shows the next step, `just unit-restart`.

For `flash-approved`, a valid stamp stands for the runs of `silence`, `sound`, `recovery-block`, and `recovery` in every row, and for that of `saving` with `vave-firmware-store` and `vave-firmware-load` (Section 5.2).

Three rows are weaker than the requirement for now. A test build is silent and the firmware has no USB audio, so `sound` runs on the release build of the same commit instead. The builds without a store save nothing, so for them the flash code check and the unchanged flash replace the test with a known pattern. For `vave-firmware-store` and `vave-firmware-load`, the check `saving` makes this test. The toolchain archives are checked when they are unpacked, and nothing checks the unpacked compiler, standard library, LLVM tools, Cargo, and packager again.

The gate shows each line of a check when the check prints it. A check that waits in the queue of the emulator runs (Section 8.2 of `docs/design/device-toolchain.md`) says so at once.

The age limit of 10 minutes is a choice of this project.

The row "One unit" includes a wait. If `lsusb` shows exactly one unit, `flash-unit` waits up to about 15 s until M-Flasher lists it, and only then counts. M-Flasher finds a unit through a device that Linux makes about 1 s after the unit appears on USB (Section 4.9 of `docs/research/device-safety.md`). Two units refuse at once. The check directly before the write does not wait, because a unit that vanished after the plan may have started again.

The unit charges between sessions with the 5 V of the USB ports on, and that always logs undervoltage on this Raspberry Pi 2 (measured by this project on 2026-12-22). `flash-unit` therefore switches the 5 V off itself, waits 15 s, and counts undervoltage events only after that (step 1 of Section 8.2).

The kernel log of that computer reports the start of an event as `Undervoltage detected!` and its end as `Voltage normalised`. The account that runs `flash-unit` reads this log without `sudo`.

### 5.1. What the Hashes Must Cover

An attestation speaks of two hashes, and the emulator checks run for a limited time. Code that no hash covers and that acts late would therefore pass both. This project tried it on 2026-12-24. Code in a file that was not on the dependency list erased a sector of the store after 2,000,000,000 blocks of audio. Both hashes stayed the same, and every check of the gate at that time accepted the image.

Safe Rust cannot reach a register, except through the safe functions of the crates below `fm1`. The gate therefore refuses a build unless its unsafe code and its access to these crates are covered:

| Part of the build | Rule | Checked by |
| --- | --- | --- |
| Unsafe code of the workspace | It involves only files on the dependency list. For a macro of the workspace, that means the file of the macro and each file in which it is used. For a macro of an outside crate, it means the file in which it is used. | `check-build-record` |
| Foreign items and libraries | A block of foreign items and an attribute `link` count as unsafe code in each edition, also when a macro writes them. No crate of the workspace brings a native library. | `expand-crate` and `check-build-record` |
| Edition | Each crate of the workspace has the edition of the workspace, whose manifest is in the dependency hash. | `check-build-record` |
| Python files in `scripts/` | None has the name of a module of the standard library, and none is compiled. The checks of the gate load `pi32v2_code.py` by its path and search no other module in this directory. | `check-build-record` |
| Nightly features of the workspace | A file that turns one on is on the dependency list. The build allows all of them, and some, such as `custom_mir`, write to memory without unsafe code. | `check-build-record` |
| Crates from outside the workspace | Each one, with its version, features, and checksum or revision, is in the dependency hash, whether or not it holds unsafe code. A new crate or another version changes the hash. | `recovery-build-inputs`, and `check-build-record` compares the crates that Cargo compiled |
| Files of these crates | They are the ones that `Cargo.lock` pins, for the emulator runner too. Cargo compares a crate with its checksum only when it unpacks it. | `check-crates` |
| Settings of Cargo | `CARGO_HOME` of the toolchain and `/.cargo` hold no `config` or `config.toml`, which could name other crates or another profile. Cargo runs in `/`, so it reads no such file of the repository. | `device-toolchain.bash`, for every build |
| Access to the crates below `fm1`, such as `wl82-pac` | No crate of the workspace names one as its own dependency, and only `vave-firmware` names `fm1`. | `recovery-build-inputs`, which gives no hash otherwise |
| Build scripts and procedural macros of the workspace | A build script is on the dependency list, and there is no procedural macro. | `check-build-record` |
| Features | The image names those of `vave-firmware` that Cargo turned on, and the attestation names each one. No other crate of the workspace has a feature turned on, except `measurement` of `vave-app`, which a build has exactly when it has `recovery-test`, `load-report` of `vave-app`, which a build has exactly when it has `recovery-test` or its own `load-report`, and those of `vave-hal`: a build has `flash-read` exactly when it has `store-read`, and `flash-sector` exactly when it has `store-sector`. A build with `store` has all three features of the driver. The images with the driver of the flash have exactly the features that belong to their names, and every other image has neither `load-report` nor one that begins with `store`. A build that somebody plays therefore holds no measurement behind these features. | `check-build-record` and `flash-gate` |
| Recovery core | The core hash covers its bytes. | `recovery-hashes` |
| Code that runs from RAM | Only functions of the crates of the sound and of the screen. The two lists of them are on no hash (OD-198 in Section 3 of `docs/design/architecture.md`), and the files that limit it are on the dependency list. | `build.rs`, and `check-ram-code`, which `device-build` runs before a build replaces the one of before (Section 3.5 of `docs/design/device-toolchain.md`) |

For the five builds of the firmware that the gate checks, `device-build` writes `target/device/IMAGE.record` from the JSON messages of Cargo. During the build of the image, it lets the compiler check the same code once more, in another target directory, with `--force-warn=unsafe_code` and `--force-warn=unstable_features`. The lint `unsafe_code` then reports each place, also below an `#[expect]`, and it covers `global_asm!`, `no_mangle`, and `link_section`. The image itself is built without this option, because the option turns the error for unexpected unsafe code into a warning. The rejected alternative was a search of the source text, which macros and other spellings escape.

The lint does not report unsafe code that a macro of an outside crate brings into a file (tried by this project). During the build of the image, `expand-crate` therefore lets the compiler expand the macros of each crate of the workspace with `-Zunpretty=expanded`, with the same variables as for the image. Another run has other ones, and `env!` in an `include!` could name another file there. `expand-crate` looks for `unsafe`, for the attributes and the macro that place code or symbols, and for foreign items. Cargo keeps its answers and repeats them for a crate that it does not compile again, also in a copy of the checkout, so the names are relative to the root of the workspace. After a change to `expand-crate`, `device-build` empties the target directory, because Cargo would repeat the old answers. It names the file of the module and the files of all modules around it, and each of them has to be on the dependency list. The expanded text does not show whether a module had a file of its own, so a guess could name the wrong one. It also refuses a `#[path]` that it cannot follow. Two forms do not count, because the derives of the standard library write them, and source text needs a nightly feature for them: the marker `TrivialClone`, and an arm that cannot be reached.

`check-crates` compares each file of an outside crate. For a crate of the registry, the archive must have the checksum of the lock file, and the unpacked files must be those of the archive. For a git checkout, each file must have the hash that the pinned revision names. An added file counts as a change, because Cargo would run a new `build.rs`.

The build script of `vave-firmware` writes the names of the features into the image, as `VBFL` and up to 92 characters from `0x02000320` on. `check-build-record` compares them with the record. Because the package holds the bytes of the linked file (Section 4.3), a package tells its features too.

`check-flash-code` is a further net and no proof. In `vave-firmware-store-read`, it asks for the reading routine of `vave-hal` exactly once, allows the addresses of the registers only in it, and still refuses the routine that writes. In `vave-firmware-store-sector`, in `vave-firmware-store`, and in `vave-firmware-load`, it asks for both routines under the same rules (Section 5.1 of `docs/design/flash-storage.md`). Section 5.9 of `docs/design/benchmark.md` gives the one exception for registers: `read_flash_setting` of the test build may load `0x40200` and `0x40204`. The check finds the storage routine of `fm1` and direct constants: an address of a register of SPI0 (`0x11C00..0x11D00`) or of the flash controller (`0x40200..0x40400`) in an instruction or in an aligned word, if it is divisible by 4, and a direct call or jump out of the image. It does not find an address that code computes, also not from a base and an offset. The table of a jump can hold such a word by chance, as the disassembly of a build of `vave-prototype` showed. The leading words of such a table that are addresses in the image therefore do not count as instructions. Two entries of a table of halfwords, which follows the instruction `tbh`, can look like an address too, as in a build of the test firmware on 2026-12-30. Such a table ends where its lowest target begins, and a word that lies whole in one does not count. No source gives the addresses of the functions of the ROM that write flash, so it cannot look for them, and it finds only a direct call.

These gaps remain:

- A list of functions for RAM can leave a build slow, or make its main loop depend on code in RAM that a stray write can damage. The recovery functions do not depend on that code (Section 14 of `docs/design/recovery-core.md`).
- `check-ram-code` trusts the names of the functions in the linked file. It accepts no default method of a trait, because such a name does not start with the crate that defines the trait.
- A listed file can offer a safe function that does something unsafe, or turn on a nightly feature for its whole crate. Its text is in the hash, so the comparison with the attestation covers it, but a new use of it in another file changes no hash. A review has to look at this.
- A fault in the compiler, or a fault of listed unsafe code that safe code triggers, can write anywhere.

These programs of the gate are on no hash, so a change to one of them needs no new attestation, and a review has to look at it:

- `flash-gate` with `flash-common.bash`, which decides which checks run.
- `check-flash-code`, `flash-constants`, `flash-commands`, and `held-address`.
- The emulator runner in `tools/vave-emulator-runner/` with the script `emulator-runner`.
- `check-clock-code`, `device-package`, and `check-package`.
- What runs on the Raspberry Pi 2, and `flash-confirm`, `flash-attest`, and `flash-forget-failure`.

`build-record`, `expand-crate`, `check-build-record`, `check-crates`, `check-ram-code`, `stack-depth-code`, `pi32v2_code.py`, `device-build`, `device-toolchain.bash`, `recovery-hashes`, and `recovery-build-inputs` are on the dependency list themselves. After a change to one of them, unattended flashing needs a new bootstrap session. Changes of these programs that are known to be needed therefore have to be on `main` before a session.

### 5.2. Stamp of a Passed Check

The coordinating agent runs `just flash-check IMAGE`, and then `just flash-approved` with the SHA-256 that it printed. Both ran the same emulator scenarios on the same bytes. The owner decided on 2026-12-30 that `flash-approved` may leave the second run out (OD-231 in Section 3 of `docs/design/architecture.md`). For a new playable version, `just version-bump` comes before `flash-check` (Hard Rule 11 in `AGENTS.md`).

After every check has passed, `flash-check` writes `target/flash/passed-IMAGE`. This file is the stamp. It holds:

| Value | Meaning |
| --- | --- |
| `commit`, `image` | What was checked |
| `package_sha256` | The package |
| `release_sha256`, `test_sha256`, `core_sha256` | The three images that the scenarios boot or read |
| `runner_sha256` | The built emulator runner |
| `source_sha256` | All files of the exported commit with their names, among them every script |
| `toolchain_sha256` | The file with the toolchain pins |
| `checks` | `silence`, `sound`, `recovery-block`, and `recovery`, which are the checks that a stamp can replace, and for `vave-firmware-store` and `vave-firmware-load` also `saving` |
| `checked_at` | The time |

`flash-approved` still builds everything again in its own copy of the commit, and calculates every value again from what it built. It leaves out these checks only if all values are equal and the stamp is at most 24 hours old. Otherwise, all of them run, and the output names the first reason, for example `every emulator check runs, because the stamp has another value runner_sha256`. A stamp that is missing, incomplete, or from the future counts as different.

- All other checks run in every case. These are the checks of the package, the crates, the build record, the flash code, the clock code, the code in RAM, and the RAM reader.
- The backups, the battery limit, the limits of the addresses, and the comparison after the write do not change.
- `flash`, `flash-bootstrap`, `flash-bootstrap-unattended`, and `flash-repeat` do not read the stamp.
- `flash-check` runs these checks each time, also with a valid stamp.
- Each run that builds deletes the stamps of all images before it does anything that can fail. A run that fails therefore leaves none, and only the image of the last `flash-check` has one. `flash-approved` reads its own stamp first, so a stamp serves one write or one attempt.
- No value of the stamp shows the environment. The gate therefore removes every variable that could change what a check does. These are `FM1_*`, which the emulator reads, `CI`, and `CARGO_TARGET_*_RUNNER`. `scripts/emulator-runner` removes `FM1_*` for every other run too.
- The stamp appears in one step, because the gate writes another file and renames it.
- It lies in `target/` of one worktree, so another worktree does not see it, and git ignores it.

The comparison of the runner needs a build that gives the same bytes each time. Two builds in the same directory did (measured by this project on 2026-12-30).

The stamp guards against a mix-up and not against someone who writes a false one (Section 13).

## 6. Files Outside the Repository

### 6.1. Settings

The repository is public, so host names and paths are in the file `vave-breaker/device.conf` below `XDG_CONFIG_HOME`, or below `~/.config` if that variable is not set. Each line has the form `name = value`. All of these names are required:

- `host`: the name for `ssh`.
- `host_directory`: a work directory that survives a restart.
- `host_backup_1` and `host_backup_2`: the two backups.
- `host_backup_directory`: the directory for automatic backups.
- `host_m_flasher` and `m_flasher_sha256`: M-Flasher and its SHA-256.
- `uhubctl_location` and `uhubctl_port`: the hub and the port that switch the 5 V, `1-1` and `2` on the Raspberry Pi 2.
- `attestation`: the path of the file of Section 6.2.

A missing file refuses with its path and the list of names. A missing, empty, repeated, or unknown name refuses, for example with `the setting host is missing`, and there are no defaults.

The scripts never execute the file. A value may hold only letters, digits, and `. _ / @ -`, because it becomes part of a command for `ssh`. Paths are absolute, `host` does not start with a hyphen, and the attestation lies outside the repository.

### 6.2. Attestation

The attestation is a text file in the same format. Section 8.2 of `docs/design/device-access.md` says what each part records. Hashes have 64 hexadecimal digits, and dates have the form 2026-01-31.

- Part 1: `backup_1_sha256`, `backup_2_sha256`, `flash_chip` and `m_bootloader_version` as M-Flasher prints them, and the date `rec_at_power_on`.
- Part 2: `core_hash`, `dependency_hash`, `features` with the names of the features of the build in the session, separated by commas, `watchdog`, `failed_boot_counter`, `usb_recovery_command`, `keep_alive_timer`, and `rec_button`, which are the dates of the proofs of Section 7.2, and `permission` with the text `unattended flashing of test builds with these hashes`.

The gate accepts the first part alone or both parts. It refuses an incomplete part, an unknown name, a date in the future, and any other text for the permission.

The owner writes the file by running `just flash-attest`, which collects every value that a program can supply:

- The SHA-256 of the backups comes from the Raspberry Pi 2, which compares the two files first.
- The flash chip and the version of M-Bootloader come from the output of `m-flasher info`, so nobody types them. If one unit is in download mode, the recipe waits until M-Flasher lists it (Section 5), switches the 5 V off, stores the records of the unit (Section 10), runs that command, and stores its output in `host_directory`. It first builds `vave-unit` and the RAM reader and copies them to the Raspberry Pi 2. If the records cannot be read, it says so and goes on. Otherwise it uses the stored output, and it refuses if there is none. If the connection ends meanwhile, it writes no attestation and says that the 5 V may be off and that the same command can be repeated.
- The owner types the date `rec_at_power_on`. If the current attestation names the same chip and the same M-Bootloader, its date is used.
- The two hashes, the features, and the five dates of the second part come from the proofs of Section 7.2. The recipe refuses if a proof is missing, if a function has failed with these hashes, or if the proofs differ in their commit or their hashes. It also needs a clean worktree, builds the current commit, and refuses with `the current commit has another recovery core than the bootstrap session` if the hashes differ.

The recipe asks whether to add the second part. It then shows the whole file, with the commit of the bootstrap session, before it asks whether to write it, and it asks once more before it replaces an attestation. If the owner answers `no` to the question about the second part, the new file holds the first part alone, so the permission ends.

The file has mode 0444, and the gate refuses another mode. The recipe reads the answers from the keyboard in the same way as `flash-confirm` (Section 7).

The file is a plain file. File ownership cannot protect it, because the agents' account has administrator rights on both computers. The rule that agents never write it (Section 8.2 of `docs/design/device-access.md`) protects it, which fits the threat model of an accident (Section 13).

## 7. Modes and the Owner's Confirmation

### 7.1. Questions

`just flash IMAGE` is the normal mode, and `just flash-bootstrap` is the bootstrap mode, which takes only the test build. It leaves out the row "Proven recovery core, or the owner's answers", as Section 5.2 of `docs/design/device-access.md` allows, and nothing else. `just flash-bootstrap-unattended` is the same mode without a person (Section 7.4). A build with a feature that no session has seen gets its entry in the attestation in this way, so the owner sees the names of the features before the answer.

After the checks on the development computer, `flash-confirm` shows the commit, the kind of build, the features, the written range, and the SHA-256 of the package. The owner then answers in this order, and any other answer refuses:

1. The first eight digits of this SHA-256.
2. `yes`, to confirm that they are at the unit and approve this flash.
3. `yes`, to confirm that nothing except the USB cable is connected to the unit.
4. Only without a recent battery count, as with stock V15: `yes`, to confirm that the battery is charged.

The normal mode asks the same in these cases:

- For an audible build.
- For a test build whose core hash, dependency hash, or features the attestation does not name (owner decision, Section 5.2 of `docs/design/device-access.md`). `flash-gate` prints one line before the questions, for example `not attested, so the owner decides: the core hash, the dependency hash`. An audible build gets the same line. Without a terminal, the gate refuses such a build before the emulator checks.

For any other test build, the normal mode asks only about the battery, and only if a recent count is missing. Apart from `just flash-approved`, and from the one session of Section 7.4, whose permission is used, no other build is written without the owner's answers. The battery question shows the last stored count and its age, so an old low count is visible. A recent count below 565 refuses, and no answer replaces it.

The script reads `/dev/tty` and ignores standard input, so a pipe cannot answer, and a shell without a controlling terminal refuses. This assumes that the shell tool of an agent has no such terminal. The script also refuses inside `tmux`, `screen`, and `herdr`, because another process can type into them, and it asks for a plain terminal window.

The script discards what was typed before a question appears. No option or environment variable replaces an answer. An agent that opens a pseudo-terminal on purpose can still answer. SAFE-16 forbids that, and no program here can detect it.

`just flash-approved IMAGE PACKAGE_SHA256` is the normal mode without questions, for the coordinating agent after the owner's approval in the chat (OD-223, Section 5.2 of `docs/design/device-access.md`). It differs from `just flash` in these points:

- The argument is the whole SHA-256 that `just flash-check IMAGE` printed for the same commit in the same worktree. Another package refuses with `the package of this commit has another SHA-256 than the argument` before any contact.
- Without a recent battery count it refuses, and no answer replaces the count.
- The list of expected values holds `owner = chat`, and the output of the gate and of `flash-unit` says that nobody answered at a terminal.
- `just flash-repeat` needs the owner's answers after such a write, also for an attested test build.

### 7.2. Bootstrap Session

`just unit-prove NAME` triggers one function of Section 5.2 of `docs/design/device-access.md` and checks the result without a person. An agent may run it during the session while the owner is present. `flash-unit` runs `vave-unit prove NAME`, which decides whether the unit did what it must do, and then checks the boot record where the unit ended in download mode:

| `NAME` | Trigger | Proof |
| --- | --- | --- |
| `watchdog` | The command that stops the main loop, once the count is 0 | Within 60 s the unit answers after a new start. P33 register `0x12` names the watchdog, and the count in the boot record is 1. |
| `failed-starts` | The command that makes the next three starts fail, once the count is 0 | The unit is in download mode within 90 s, with reason 2 in the boot record |
| `usb-recovery` | The command that holds the main loop for 4 s, and 200 ms later the `7D` message | The unit leaves USB before the 4 s are over, and it is in download mode within 20 s after them, with reason 1 |
| `keep-alive` | No message after the one that the program sends at the start | The unit leaves USB 300 s after that message, with a tolerance of 10 s on both sides. It is in download mode within 20 s after it left, with reason 3. |
| `rec` | A person switches the unit off, holds REC, and switches it on, once the count is 0 | The unit leaves USB within 240 s and is in download mode within 60 s after it left. The boot record is lost, or it is unchanged, with the same reason as before and the count 0. |

- The limits are choices of this project. The 240 s for `rec` are below the 300 s after which the keep-alive timer would also lead to download mode, and the program sends a keep-alive message at the start.
- The limits are those of `vave-unit` and end when the unit appears on USB. The wait for M-Flasher (Section 5) comes after them and does not extend them. If the script then cannot read the records, it tries once more after 1 s.
- The steps `watchdog`, `failed-starts`, and `rec` first send keep-alive messages until the count is 0, which takes up to 30 s after a start. A test build clears the count only when 30 s have passed and it has answered such a message (Section 6 of `docs/design/recovery-core.md`). The first answer can therefore show a count that changes right after it, and a comparison with that count would be wrong.
- REC at power-on reaches download mode through M-Bootloader, which starts no code of this project. The boot record then stays as it was, or the RAM loses it while the unit is off. Any other change of the record in the step `rec` comes from a start of the firmware or from the core, so it is no proof. Four quick starts without REC also lead to download mode, but through the core, which stores reason 2.
- If the record already holds reason 2, 4, 5, or 6 before the step `rec`, an unchanged record could not show whether the core stored that reason again. `vave-unit` then refuses before the action, and `usb-recovery` or `keep-alive` has to come first. Reasons 1 and 3 need a message or 300 s, so starts without REC cannot give them. In the order of the steps below, the reason is 3.
- The core still answers while the main loop is stopped. An answer therefore counts as one of a new start only after the unit has left USB, or after its uptime has gone back.
- The count of 1 after the reset shows that the RAM kept the record. The core enters download mode at once if a watchdog reset leaves no valid record.
- The output of the watchdog step holds both reset causes and the count, before and after the reset. Section 4.9 of `docs/research/device-safety.md` holds the first measurements.
- `watchdog` comes first, and the other names refuse without its proof.
- `watchdog`, `failed-starts`, `usb-recovery`, and `keep-alive` need no person. `rec` does.
- Every name refuses unless the last write was a verified write of a bootstrap session. Any later write ends this as soon as it starts, and a new bootstrap session deletes the proofs of the one before.
- The recipe switches the 5 V off, ends the `tmux` session that sends keep-alive messages, and refuses while a write is incomplete. It also refuses while `just unit keep-alive` runs elsewhere. If the connection of that command has ended, its program ends by itself within 60 s.
- The recipe builds and copies nothing. It runs `flash-unit`, `vave-unit`, and the RAM reader from the run directory of the bootstrap session on the Raspberry Pi 2. `just flash-bootstrap` copied them there after its checks, and the file `bootstrap` holds the SHA-256 of each. The recipe compares all three before it triggers anything, and it refuses if one has changed.
- A commit, an edit, or a build in the worktree therefore cannot change what a step does on the Raspberry Pi 2 or what counts as a proof. `just unit-restart` and `just unit-power` do not touch these programs either. Three things from outside the session still have an effect. `flash-gate` in the worktree starts the step and asks for the path of the session's programs, so an edit there can keep a step from starting. The settings file names the computer and M-Flasher. `just unit-restart` uses the programs of the worktree, but it stores no proof.
- The check does not depend on the SSH connection. If the connection ends, the check goes on, and its result counts.
- A proof is a file in `host_directory` with the commit, the two hashes, the features, the date, and the directory with the output. After the four steps that end in download mode, the recipe restarts the unit.

If there is no proof, the recipe distinguishes three cases:

- The function failed. The unit did not reset, did not reach download mode in time, or reported a wrong cause or count. This includes a count that does not return to 0 within 60 s before the trigger of `watchdog`, `failed-starts`, or `rec`, because the core has to clear it after a completed exchange. The watchdog step also fails if it ends in download mode. A unit in download mode that M-Flasher does not list within the wait of Section 5, or a second unit, counts as a failure too. The message is `NAME is not proven` with the reason, and the session ends.
- The check could not be made, because nothing had triggered the function yet. Examples are a unit that was not found, a unit that disappeared before the trigger, a program that did not start, a boot record that could not show whether REC works, and a person who did not switch the unit off. The message is `the check of NAME could not be made, so nothing is stored, and it can be repeated`. If the unit is in download mode, `just unit-restart` comes first.
- REC was not held. In the step `rec` the unit left USB and started its firmware normally, which means that it stayed on USB for 5 s, or until the 60 s were over. It also counts as such a start if the unit reached download mode but the count in the boot record is not 0. The message is `the unit started normally, so REC was not held`, with the number of the attempt and the attempts that are left. The recipe tells the person to repeat the step, and to keep REC held for about 3 s after switching the unit on. Such a start is counted but not stored as a failure, because it cannot give a false proof, and `flash-attest` refuses without the proof. The third such start in a session counts as a failed function.

If the unit does not come back on USB in the step `rec`, the function counts as failed at once. The message gives the steps of Section 5.2 of `docs/design/device-access.md`: leave everything connected, then switch the unit off, hold REC, and switch it on, once. If the unit still does not appear on USB, stop, and do not try anything else.

If it is unclear which case applies, the function counts as failed. This covers every error after the trigger, such as a boot record that cannot be read in two attempts, and an end of the script that nobody expected. The script therefore stores the failure before the trigger and removes it only after a proof or in the last two cases. If it cannot store the failure, for example on a full disk, it refuses and triggers nothing.

A failure is a file in `host_directory` whose name holds the two hashes. While it exists, `unit-prove` refuses every further step for these hashes, `flash-attest` refuses the second part, and `flash-unit` refuses to write a build that has them, whether or not the owner is at the terminal. Only the one repetition of an incomplete write stays possible. A corrected build has another hash. It needs a new bootstrap session before agents flash it unattended.

Only the owner can clear a stored failure, by running `just flash-forget-failure`. This is for a failure that something else caused, such as a program that broke off. Agents never run it (Section 8.2 of `docs/design/device-access.md`). The recipe reads the answers in the same way as `flash-confirm` (Section 7.1), and it has these steps:

1. It shows every stored failure with its code, the function, the reason, the time, and the commit. It warns that the recovery function may really be broken.
2. The owner types the code of one failure, which is the start of the SHA-256 of its file, and then `yes`.
3. It deletes the failure, all proofs of the same build, and the note that this build is on the unit in a bootstrap session. The whole session then starts again with `just flash-bootstrap`.

The session has these steps. The owner does steps 1 to 4, 9, and 10, and an agent may run the others. Section 7.4 describes the one session without the owner:

1. Switch the unit off. Hold REC, switch the unit on, and keep REC held for about 3 s. The screen stays dark, and the unit is now in download mode.
2. Run `just flash-attest` in a plain terminal window, and answer its questions in this order. It ends with a line that starts with `flash-attest: wrote`.
   1. If it asks for the date of the REC test, type it in the form 2026-01-31.
   2. Type `no` when it asks about the second part.
   3. Read the file that it shows. Type `yes` if every line is true.
3. Run `just flash-bootstrap` in a plain terminal window. After the checks it shows the build and the SHA-256 of the package, and it asks these questions:
   1. Type the first eight digits of the SHA-256.
   2. Type `yes` if you are at the unit and approve this flash.
   3. Type `yes` if nothing except the USB cable is connected to the unit.
   4. If it asks about the battery, because there is no recent count, type `yes` only if the battery is charged.
4. Stay at the unit, and wait for the line `done: the package is written and the unit answers`.
5. Run `just unit-prove watchdog`. Wait for the line that ends with `watchdog is proven`.
6. Run `just unit-prove failed-starts`. Wait for `failed-starts is proven` and then `the unit answers`.
7. Run `just unit-prove usb-recovery`. Wait for `usb-recovery is proven` and then `the unit answers`.
8. Run `just unit-prove keep-alive`, which takes 5 minutes. Wait for `keep-alive is proven` and then `the unit answers`.
9. Run `just unit-prove rec`, or let the agent start it.
   1. Wait for the line that starts with `action`. Then switch the unit off within 240 s.
   2. Within 60 s after that, hold REC, switch the unit on, and keep REC held for about 3 s. Then release REC. The script soon restarts the unit, and a unit that starts while REC is still held enters download mode again.
   3. Wait for `rec is proven` and then `the unit answers`.
10. Run `just flash-attest` again in a plain terminal window, and answer its questions in this order. It ends with a line that starts with `flash-attest: wrote`.
    1. Type `yes` when it asks about the second part.
    2. Compare the file that it shows with the results of the session. Type `yes` if every line is true and you give the permission that the file names.
    3. Type `yes` to replace the current attestation.

If a step does not end as described, its message says what to do next:

| Step | Message | What to do |
| --- | --- | --- |
| 2, 3, 5 to 10 | Starts with `refused:` | The step wrote nothing and triggered nothing. Do what the message says, then repeat the step. If the message says that a function `has failed on the unit`, stop, because the session has ended. |
| 3 and 4 | Starts with `failed:` or `unknown:`, in any other case | Leave the unit switched on and connected, and do not restart it. Follow the lines that the recipe prints (Section 8.3). |
| 5 to 9 | `the check of NAME could not be made` | Nothing is stored, and the proofs of the earlier steps stay. If the message names `just unit-restart`, run it first. If it asks for another proof before `rec`, repeat that step. Then repeat the step that ended. |
| 5 to 9 | `NAME is not proven` | The session ends. Do no further step, except the ones that the message names for a unit that did not come back in step 9. |
| 4 | `the write is verified, but the firmware did not start and the unit is in download mode` | The unit holds the build of the session. Tell the agent, which reads the records that the recipe printed. If they show no fault of the build, run `just unit-restart`. After `the unit answers`, go on with step 5, because no function is proven yet. |
| 9 | `rec is proven, but the firmware did not start and the unit is in download mode` | The proof is stored. If REC was still held when the script restarted the unit, release it and run `just unit-restart`. After `the unit answers`, go on with step 10. If REC was not held, or if the restart fails, follow the next row. |
| 5 to 9 | `NAME is proven, but`, in any other case | The proof is stored, but the unit did not start again. Do no further step, and leave the unit as it is until the cause is known. |
| 5 to 9 | `the connection ended` | The check goes on alone on the Raspberry Pi 2, and its result counts. Repeat the same command in a few minutes. Until the check has ended, the command refuses with `another session uses the unit`. |
| 9 | `the unit started normally, so REC was not held` | Repeat step 9, and hold REC before you switch the unit on. The third such start ends the session. |

Between the steps the unit gets no keep-alive messages except those that `unit-prove` sends. If a pause is longer than 300 s, the unit enters download mode. Run `just unit-restart` to start the build again, and wait for `the unit answers`.

The unit charges only while the 5 V of the USB ports is on. Steps 2, 3, and 5 to 9 switch it off, and no step switches it on, so the unit runs on its battery from step 2 on. To charge the unit during a pause or after step 10, run `just unit-power on`. The next step that needs the 5 V off switches it off again.

### 7.3. Steps of the Test of CPU1

`just unit-step NUMBER` carries out one step of Section 5.9 of `docs/design/benchmark.md`, with the numbers 1, 3, 4, 5, 8, 7, and 9. The owner runs it in a plain terminal window beside the unit and types the number of the step again. Without a terminal, or inside `tmux`, it refuses.

Before it sends anything, `flash-unit` checks these conditions:

- The unit holds the build of a bootstrap session, and the programs of that session are unchanged (Section 7.2). A step uses these programs and not those of the worktree.
- `watchdog`, `failed-starts`, `usb-recovery`, and `keep-alive` are proven in this session, and no failure of a recovery function is stored. `rec` and the attestation may be missing.
- The step before it has passed in this session. The order is 1, 3, 4, 5, 8, 7. A new bootstrap session deletes these results. A step that has passed is not carried out again.
- No stop exists.

`flash-unit` then stores the stop, which is the file `stopped` in `host_directory`, before anything reaches the unit. Only a step that passes removes it. Every other end leaves it, also a lost connection, a full disk, or an end of the script that nobody expected. There is one exception. If the unit is in download mode before the command, as after a pause of 300 s, nothing was sent. In a session with the owner, the step then refuses and removes the stop. While it exists, every write, every restart, every proof, every step but 9, and every message refuses. The reason is that CPU1 may still run. The owner lifts it with `just flash-forget-failure`, which deletes no proof then, or with step 9.

The recovery computer runs the `flash-unit` of the calling worktree, and an older one does not know the file `stopped`. A stop therefore also creates a write marker (Section 8.3) with the line `session = stopped`, which has the form of a repeated write that failed. Every version refuses a write, a repetition, a restart, a proof, `flash-attest`, `test`, and `download-mode` while it exists. The marker of a real write stays as it is, and the marker of a stop goes with the stop. During the write of a session without the owner, it takes the place of the marker of the write as soon as the write is verified. If an older `flash-forget-failure` has lifted the stop, the next command of the present version that looks for an incomplete write removes the marker. `status`, `wait`, and `keep-alive` do not look for one. An older version still sends `status`, `wait`, and `keep-alive` during a stop.

`flash-unit` then runs `vave-unit step NUMBER`, which waits until the count of starts is 0, sends the command, sends keep-alive messages meanwhile, and judges the result. It also asks before the command, during step 5, and after each step whether a hold of CPU1 has failed, and a failed hold stops the step. It keeps the output in the directory of the attempt.

- After step 5, the same command carries out step 6. `vave-unit` sends the `7D` message while CPU1 works. `flash-unit` then reads the records, and reads the counter at `0x01C7F700` twice, 2 s apart. If the records cannot be read, it tries once more. The step passes only with reason 1, a CPU1 that ran before the hold, no failed hold, and two equal readings. After that, the command restarts the unit.
- Step 9 sends no command. The recipe switches the 5 V of the USB ports off, because the RAM was seen to lose its contents only without it. The owner switches the unit off for at least 10 s when the program asks for it, and the program checks the next start.
- If the unit does not answer for 60 s, or is in download mode without a request, the step is stopped and undecided. An error of the computer or a lost device counts as no answer, and every other error after the command as undecided. The command sends nothing more and prints what the owner has to do.
- After step 8, `vave-unit` collects the 90 reports by their numbers. After 2 minutes it sends no further request, so the collection ends within 3 minutes. It asks only for the status, once for each report, and sends a keep-alive message before the first one and then every 10 s. If the number in an answer is not the one after the last, a line before the answer says so (Section 9.1). It also does so when both cores computed something else than one core, or when CPU1 was late, and the step then fails with status 15. A lower uptime than before shows that the unit has started again and lost the times, which also ends the step with status 15. If some reports are still missing at the end, it ends with status 17. The step has then passed and leaves no stop, but its result is not stored, so the same command carries it out again.
- After a stop, the owner starts a new session with these steps. The gate accepts the unit while it runs and in download mode:
  1. Run `just flash-forget-failure` beside the unit, type the code of the entry with `name = session`, and then `yes`. Step 9 lifts a stop too, but only while the firmware runs, and it takes longer.
  2. If the unit is in download mode, run `just unit-restart`. This gives a battery count for the next flash, but it is not necessary.
  3. Go on from step 3 of Section 7.2. A new session deletes the proofs and the results of all steps.
- If the connection ends, the step goes on alone. Nobody repeats it before reading `step.txt` in the directory of the attempt.

No step writes to the flash or stores a proof.

### 7.4. Session Without the Owner

Section 5.2 of `docs/design/device-access.md` permits one bootstrap session without the owner and gives its limits. `just flash-bootstrap-unattended PACKAGE_SHA256` begins it. The recipe makes every check of `just flash-bootstrap` and differs in these points:

- The argument takes the place of the answers. It is the whole SHA-256 that `just flash-check vave-firmware-test` printed for the same commit in the same worktree, and the recipe refuses any other package. It does not ask whether only the USB cable is connected, so the agent has to know that from the owner.
- The unit must have told a battery count of at least 565 in the last 10 minutes. No answer replaces it.
- It writes only the test build. The image is fixed, and `flash-unit` refuses another kind too.
- If the unit is in download mode already, it refuses without a valid boot record that names no failed hold, because nobody would then know whether CPU1 is held.
- The output and the stored session say that the session ran unattended, with the date of the permission.
- The file `unattended-2026-12-28` in `host_directory` marks the permission as used before the write begins, so a second session refuses. `just flash-repeat` stays possible after an incomplete write only if the owner lifts the stop.

The recipes know from the stored session that nobody is there. In such a session, these rules apply:

- `just unit-step-unattended NUMBER` carries out steps 1, 3, 4, 5, 8, and 7, with the conditions of Section 7.3. Its argument takes the place of the typed number. It refuses if the build comes from any other session.
- `just unit test NAME` allows only `play-demo`, `stop-masked`, and `time-instructions`, after the four proofs. `stop-masked` causes the same reset as the proof `watchdog`. After the proof `rec`, for which the owner has come back, it allows every test command.
- The write, the four proofs, and `unit-restart` store the stop as a step does. A unit that has not come back or answers wrongly 60 s after a restart leaves it too. A port in use, several units, or an error of the computer in `just unit wait` leaves none. Neither does a unit in download mode, because it gets there by itself after 300 s without a message.
- A proof that triggered nothing leaves the stop as well, so nobody repeats it.
- `unit-restart` starts the unit only if the boot record holds reason 1 or 3 and no failed hold. Another reason means that a recovery function acted without a request. This rule does not apply after the owner has lifted a stop, until the firmware has answered a restart, `wait`, `status`, `test`, or `keep-alive`, or until a guarded command or step 9. It also does not apply once `rec` is proven. The owner is then there, and the RAM can have lost the record while the unit was off.
- After a stop, nobody sends keep-alive messages, so the unit enters download mode after 300 s if CPU0 still works.

The commands come in this order. The songs run from RAM twice, before and after a reset by the watchdog (check U2 in Section 8.1 of `docs/design/instrument.md`). While they run for about 4 minutes, `just unit keep-alive` sends messages. It takes reports too, so it has to end before the agent collects them with `just unit status`, 109 for the songs and 7 for `time-instructions` (Section 3.2 there). The reports of `time-instructions` hide those of the songs until the next start, so these come first:

```sh
just flash-check vave-firmware-test
just unit status
just flash-bootstrap-unattended PACKAGE_SHA256
just unit-prove watchdog
just unit-prove failed-starts
just unit-prove usb-recovery
just unit-prove keep-alive
just unit status
just unit test play-demo
just unit test play-demo
just unit status
just unit test stop-masked
just unit wait
just unit status
just unit test play-demo
just unit test play-demo
just unit status
just unit test time-instructions
just unit status
just unit-step-unattended 1
just unit-step-unattended 3
just unit-step-unattended 4
just unit-step-unattended 5
just unit-step-unattended 8
just unit-step-unattended 7
```

The owner ends the session with `just unit-prove rec`, `just unit-step 9`, and `just flash-attest`, in this order. An agent writes no attestation, and until then no later build is flashed unattended.

### 7.5. Measurement of Both Cores With Nobody at a Terminal

`just unit-measure-cores` carries out step 8 of Section 7.3 alone. Section 5.2 of `docs/design/device-access.md` gives the permission and its limits (OD-235). The recipe takes no argument, so it can start no other step. The step also plays about 3 s of the demo song without sound, before its songs (Section 5.9 of `docs/design/benchmark.md`). It needs neither the four proofs nor the steps before it, because the firmware does not ask for them.

The answers of the unit name no build (Section 12, question 3). `flash-unit` therefore finds the last write by the files that each write leaves in `runs` on the Raspberry Pi 2: `expected`, `started`, and `result`. A write from any worktree and of an earlier version of the gate leaves them too. The last write is the one whose `started` has the latest time. The record shows whether the owner approved the write, and only the session of the approval cannot be checked. Before the command reaches the unit, `flash-unit` refuses in these cases, and leaves no stop:

| Case | Reason |
| --- | --- |
| Another session uses the unit, a write is incomplete, or a stop exists | As for every step |
| No write has begun from this computer, or the result of the last one does not start with `done:` | Nobody knows which build runs. A write that was verified but whose unit did not answer afterwards counts here too. |
| The last write was not that of the test build | Only the test build is silent and knows the step |
| The record of the last write holds neither `owner = chat` nor `owner = yes` | The permission needs the owner's approval of the write. `just flash` stores `owner = no` for an attested test build that nobody approved, and so does its repetition without answers. |
| The last write belongs to a bootstrap session, or the file `bootstrap` exists | Its steps have an order, and only `just unit-step` and `just unit-step-unattended` keep it |
| The unit is in download mode, does not answer, or does not say `test_build = yes` | The record and the unit do not agree |
| The uptime is longer than the time since the last write began | The unit then did not start after that write |
| The battery count is below 565, or the unit does not tell it | As for a write. No answer replaces the count. |
| `vave-unit` ends with a status from 3 to 10 before it has sent the command | Nothing has started, so the stop that was stored for the command goes too |
| Another program than the `tmux` session `vave-keep-alive` sends keep-alive messages | Two programs cannot read the answers at the same time |

These checks do not find a write from another computer to the same unit. If such a write installed another test build, the recipe would name the wrong commit.

`flash-unit` then ends the `tmux` session `vave-keep-alive`, stores the stop of Section 7.3, and runs `vave-unit step 8` with the program that came with the build. The firmware begins the step with one planned reset by the watchdog, about 11 s after the command, as every step does. The unit therefore leaves USB and starts again once in each measurement. `vave-unit` sends the keep-alive messages meanwhile. It stops waiting after 60 s without an answer, or after 20 minutes in all. The recipe does not switch the 5 V.

If the step passes, `flash-unit` removes the stop, and starts the `tmux` session again if it ran before. `flash-gate` copies `step.txt` to `target/cores/` in the worktree and prints the table of `just core-times`. CPU1 is held until the next start of the unit, so the test build then renders on CPU0 alone. After any other end, the session does not start again, and `flash-unit` says so if it had ended it.

These other ends exist:

| End | State of the unit | What follows |
| --- | --- | --- |
| `refused:` | It got at most requests, and it runs or is in download mode, as the message says | The agent may remove the reason and run the recipe again |
| `failed:` with a status of `vave-unit` | The message says it: the unit answers, it reports a fault from before the start, or nobody knows | The stop stays, and no message reaches the unit. Only the owner lifts it (Section 7.3). |
| `failed: the connection failed or ended` | Unknown. A measurement that has begun goes on alone. | Nobody repeats it before reading `messages`, `errors.txt`, and `step.txt` on the Raspberry Pi 2. A directory from before the call says nothing about it. |
| `failed: the measurement has passed, but` | The unit answers | No stop exists. The answers are in the place that the message names. |

Status 17, with which some times are missing, leaves a stop here, unlike in Section 7.3. Nobody is at the unit, and the recipe repeats nothing by itself.

## 8. Write

### 8.1. Handover

`flash-gate` copies the package, `flash-unit`, `vave-unit`, the RAM reader, and a list of expected values to a new directory on the Raspberry Pi 2 with `scp`. The programs come from the export of the commit, and it compares the worktree with the commit once more before the copy, because whoever changed it meanwhile probably does not mean this commit. The list holds the commit, the two hashes, the features, the identity and the SHA-256 of the package, the end of the written range, the attested values, the mode, and the answer about the battery.

The script then starts `flash-unit` in a new `tmux` session through `ssh` and polls for a result file. A dropped connection ends only the polling, because `tmux` sessions on the Raspberry Pi 2 survived the end of the SSH session in a test by this project on 2026-12-22.

The polling ends after 20 minutes, which is far longer than a write takes (a choice of this project). If no result has come by then, or if the session is gone and left no result, `flash-gate` ends the attempt. For that, `flash-unit cancel` stores a mark on the Raspberry Pi 2, waits up to 5 s for the lock, and stores a refusal if the attempt has not begun to write.

`flash-unit` looks for that mark after it has taken the lock and again right before `--yes`, so a start that arrives late writes nothing. Only an answer that starts with `refused: ` says that nothing was written and nothing will be. If the attempt may have begun, or if nobody answers, the message starts with `unknown: ` and the exit status is 3.

### 8.2. Steps

`flash-unit` holds a lock, so that only one session uses the unit, and it refuses if the write marker exists. M-Flasher inherits the lock, so the lock holds while M-Flasher runs, even if the script dies. Its steps are:

1. Check the terminal, `tmux`, and the hashes of the package, of M-Flasher, and of both backups. Switch the 5 V of the USB ports off with `uhubctl`, check that it is off, and wait 15 s. The count of undervoltage events starts at the last line that the kernel log holds at the end of the wait. From then on, any undervoltage event in the kernel log refuses, and so does any of bits 0 to 3 that is set in the value from `vcgencmd get_throttled`. A log that no longer reaches back to that line refuses too.
2. Check the battery count or the owner's answer. If the unit is already in download mode, the last stored count applies, and the script waits until M-Flasher lists the unit (Section 5) and then reads and stores the records (Section 10). If they cannot be read, it says so and goes on. If they say that a hold of CPU1 has failed, it refuses. If the unit is not in download mode, `vave-unit` asks for the count. In both modes, the script then ends the `tmux` session `vave-keep-alive`, and it takes the lock of the keep-alive program or refuses, so that no message for the old build reaches the new one. Only then does `vave-unit` send the `7D` message. The unit has 20 s to appear on USB in download mode (a choice of this project).
3. Wait until M-Flasher lists the unit (Section 5), in addition to the 20 s. Then count the units in download mode. If the script sent the `7D` message, it reads the records now. It refuses unless the boot record is valid, holds reason 1, and has no mark of a failed hold, because a CPU1 that runs could disturb the write. The message tells the owner to switch the unit off for at least 10 s and to start it with REC held.
4. Run `m-flasher firmware PACKAGE` without `--yes`, with standard input from `/dev/null` and the output in a file. M-Flasher prints its plan, reads no `yes`, and writes nothing [MF-CLI].
5. Check the output. The plan itself does not name the flash chip. The chip is in the earlier lines `Flash chip ...` and `flash`, and M-Bootloader is in the line `bootloader`, and all three must equal the attested values. The title names the identity of the requested build, its range is the one from the development computer, every listed sector lies in it, and it lists no resource. The script holds a list of the lines that M-Flasher 0.13.0 prints before the plan and in it, and any other line refuses, also in the error output. The only accepted warning says that the installed firmware keeps its data in other places, which can appear over V15.
6. Check the hashes, the 5 V, the undervoltage conditions of step 1, and the number of units again, this time without the wait. Look for the mark of Section 8.1, and create the write marker with the SHA-256 of the package.
7. Run the same command with `--yes` on the terminal of `tmux`. `tmux pipe-pane` copies the text to a file, so the output of M-Flasher itself is neither piped nor redirected. If the last line has not reached the file after 5 s, the write counts as not verified, and the message says so.

### 8.3. Success and Failure

The write has succeeded when M-Flasher exits with status 0 and a line of its text starts with `Done: everything written` or `Nothing to write:`. Status 0 alone is not enough, because M-Flasher also exits with 0 after `Nothing written.`, when its question was declined. With `--yes`, it exits with 0 only after it has verified every range [MF-OPS].

After a successful write the script removes the marker, runs `m-flasher restart`, and stores the result. In bootstrap mode it first deletes the proofs of the session before and records that the unit holds the build of this one. This depends on the verified write alone, so it also holds if the restart fails. The proofs of Section 7.2 are needed in either case. After the verified write of a new playable version, the coordinating agent runs `just version-tag` (Hard Rule 11 in `AGENTS.md`).

After every write, whether it succeeded or not, the script waits 3 s and reads the kernel log again. The wait is needed because the driver looks at the supply only every 2 s [RPI-HWMON]. If the write failed, an undervoltage event goes into the write marker. A log that cannot be read, or that does not reach back to the start of the write, counts as an event. If the write was verified, the event is only a warning.

The script leaves the 5 V off and says so. `just unit-power on` switches it on again. That recipe refuses while the marker exists or another session holds the lock. If the SSH connection fails, `unit-power` and `flash-forget-failure` say with `failed:` that the outcome is unknown.

The exit status of `restart` does not show that the build runs. M-Flasher recognizes a unit by names such as `FM-1` [MF-MIDI], and this firmware is called `vave-breaker`. `m-flasher info` therefore prints `firmware unknown` for it, which is no failure, and `m-flasher restart` waits 60 s and then exits with 0 [MF-CLI].

`vave-unit wait` runs beside `m-flasher restart` and decides. If the unit answers the status request, it has returned. If it is in download mode, the build has failed, unless REC was held at the restart. The script then waits until M-Flasher lists the unit (Section 5) and reads the records. If neither happens within 60 s, the script stops and says that the owner has to be told.

`vave-unit wait` starts only after M-Flasher has printed `Sent the restart` or has ended. It lists the units in download mode at its start, each with its USB device number, and takes a unit that was not in this list for one that has come back. A unit that gets a new number while M-Flasher still connects would therefore look like a failed start.

M-Flasher is never ended before it has sent the restart, because the unit would then stay in download mode. It goes on when the script or its terminal ends, and it holds the lock as long as it runs. If it has neither sent the restart nor ended after 30 s, the script stops with `M-Flasher has not sent the restart within 30 s`. It neither restarts the unit nor switches it off, and it says that nothing may be changed and that the owner has to be told. Until M-Flasher ends, every other command answers `another session uses the unit`. The same rules hold for the restarts of `just unit-restart` and `just unit-prove`, and for the restart of `just unit-timing` before its program runs. After that program, `just unit-timing` asks for the power switch (Section 8 of `docs/design/ram-timing.md`).

`just unit-restart` does the same without a write, for a unit in download mode. It switches the 5 V off, waits until M-Flasher lists the unit (Section 5), prints the records before the restart, and refuses while the marker exists. Once it has checked this, it goes on when its SSH connection ends, so that the unit does not stay in download mode. If the unit runs a build of this project, it changes nothing and says `The unit is already running`. If other firmware such as V15 starts, the recipe fails once a write has begun from the Raspberry Pi 2, because a build of this project is then expected. Before the first write it succeeds and names the other firmware.

Two cases of `unit-restart` are open:

- After a write, a restore of V15 makes the recipe fail although V15 is then expected.
- While V15 runs, the recipe refuses with `found 0 units in download mode, expected 1` and does not say that the unit already runs.

In normal mode, keep-alive messages then start in the `tmux` session `vave-keep-alive`. They go on after a restart of the unit, as Section 7.2 describes. The script waits up to 15 s for the first answer and prints the error if none comes. In bootstrap mode none is sent, because a test build clears the failed-boot counter only after a keep-alive exchange. The first proof then has to start before the keep-alive timer ends, after 300 s.

After any other end of the write, the marker stays, and the script prints the steps of Section 5.3 of `docs/design/device-access.md`. It also does so if a signal ends it during the write. It neither restarts the unit nor tries again.

While the marker exists, every recipe that would write another package or restart the unit refuses. These include `unit test`, `unit download-mode`, `unit-restart`, and `unit-prove`. A marker that cannot be read counts as a marker.

`just flash-repeat` is the one repetition that Section 5.3 allows, and someone has to start it on purpose. It accepts only the package that the marker names, and leaves out the battery check of step 2, because nothing can read the battery in download mode. It still ends the keep-alive session and takes the lock of the keep-alive program. It reads the settings and the attestation again and needs the same permission as the first attempt: the two hashes and the features of the attestation, or the questions of Section 7.1. After a write of `just flash-approved`, it always asks these questions.

If the marker records undervoltage, `flash-repeat` refuses with `undervoltage during the write`. The marker also holds the start of the count in the kernel log, so an event counts even if the script died before it could record one. After a restart of the Raspberry Pi 2 the old log is gone, and nobody can tell whether the supply held, so the repetition then needs the owner's answers for a test build too.

After a second failure `flash-repeat` refuses, and only the owner removes the marker, whose path the message names, once the unit holds a whole firmware.

## 9. Host Tool

`vave-unit` runs on the Raspberry Pi 2, because the unit is connected there. `just unit COMMAND` copies it there, calls it over `ssh`, and exits with its exit status. On the Raspberry Pi 2, the command runs from a copy of its own, whose SHA-256 it compares first, so another command that replaces the program does not change it. The tool uses the raw MIDI device of the kernel through the standard library. The account on the Raspberry Pi 2 is in the groups `audio` and `plugdev` and has access to that device.

The tool shares the messages, the test commands, and the record formats with the firmware through `vave-recovery`. The emulator runner keeps copies of its own, so an error in the shared definitions does not pass its checks. `SysExReader` of that crate holds only six bytes, so the tool has a reader of its own for the longer answers.

| Command | Effect |
| --- | --- |
| `status` | Sends the status request, and prints and stores the answer with the time |
| `keep-alive` | Sends the keep-alive message every 60 s and prints each answer, until the unit leaves or has started again, or nobody reads the output |
| `wait` | Waits up to 60 s for an answer to the status request or for download mode |
| `test NAME` | Sends one test command, once the status of the unit has named a test build |
| `prove NAME` | Triggers one recovery function and checks what the unit does (Section 7.2) |
| `download-mode` | Sends the `7D` message |
| `step NUMBER` | Carries out one step of the test of CPU1 and judges it (Section 7.3) |
| `records FILE` | Decodes the output of the RAM reader |

The tool holds the messages of Section 6.2 of `docs/design/device-access.md` that it needs as constants, and no command takes free bytes. It refuses unless exactly one MIDI device is named `vave-breaker` or has `FM-1` in its name. The name is the USB product name in sysfs. A unit with another name than `vave-breaker` gets only the `7D` message, because Section 6.2 of that document allows the others only for builds of this project.

The tool empties its input before each request, because an old answer can wait there, and it waits 2 s for the answer. The input counts as empty after 200 ms without a byte, or after 1 s if bytes keep coming, and sending may take 1 s. These limits are choices of this project.

`vave-unit keep-alive` ends when the unit leaves. After each answer it also asks for the status. If the uptime is more than 5 s shorter than the time since the last answer allows, the unit started again between two messages, and the program ends with status 7. A unit that does not answer the status request is taken as running.

A restarted test build then waits for messages again, and would enter download mode after 300 s. `just unit keep-alive` and the `tmux` session therefore wait with `vave-unit wait`, and send messages again once the unit answers. They end when the unit is in download mode, runs other firmware, or stays away for 60 s. They also go over only 3 restarts, because a build that crashes after more than 30 s would otherwise restart for ever and nobody would notice. After each restart, the first answer names the cause of the reset. If that first exchange fails with a missing or damaged answer or a port in use, they try it up to 3 times, 1 s apart (a choice of this project). When they end with an error, they say so and name the status of `vave-unit`. When the unit leaves once more, they end with an error, and a test build enters download mode 300 s after its next start. Restarts on purpose count too.

`keep-alive` opens the device only while it uses it, because the kernel lets one program at a time read it. Another command that finds the device in use tries again for 5 s.

`keep-alive` prints the time before every message after the first. If its SSH connection has ended, that line cannot be written, and the program ends before it sends anything. A lock on the Raspberry Pi 2 admits one keep-alive program at a time.

If the unit is in download mode when `wait` starts, `wait` runs beside the restart and expects the unit to leave. Only a unit that has come back in download mode, or that is still there after 60 s, counts.

### 9.1. Output

Each line of the output has the form `name = value`, and errors go to the standard error output. A value that the unit did not supply is `unknown`, and `time` is in seconds since 1970, by the clock of the Raspberry Pi 2.

| Command | Lines |
| --- | --- |
| `status` | `time`, `clock` (`switched` or `found-switched`), `clock_mhz`, `battery` (0 to 1,023), `external_power`, `charger_enabled`, `charge_full`, `test_build` (`yes`, `no`, or `unknown` for a build that tells no load), and `uptime_s`. A build that tells its load adds `ram_code_refused` (`yes` or `no`), `block_mean_permille`, `block_slowest_permille`, `late_blocks`, `pictures_per_s`, `display` (`yes` or `no`), `blocks`, and `values` with four numbers. Section 4.1 of `docs/design/clock-and-status.md` says which of these load values are 0 in a build that does not measure. Unless `ram_code_refused` is `yes`, `last_stop` and `last_stop_text` follow as for `records FILE` and put the fourth number into words. An exception adds `last_stop_unknown`: a fault of CPU1 may have caused it, and this start has cleared the words that would show it. An address that does not fit into the message is `0x03ffffff or above`. Any other exception also has `last_stop_check_next`. A test build adds `last_stop_measurement`, because the fourth number is a result while it measures, and `none` then does not mean that nothing stopped. |
| `keep-alive` | One block for each message, with an empty line after it: `time`, `answer` (`received`, `none`, `damaged`, `busy`, or `unchanged` if nothing differs from the block before), and after `received` also `reset_cause`, `system_reset_cause`, `boot_count`, `boot_reason`, and `boot_record_written`. The causes and the reason have a second line whose name ends in `_text`. |
| `wait` | `state` (`running` or `download-mode`), and after `running` also the lines of `status` |
| `prove NAME` | `moment = before` and the lines of a keep-alive answer, `sent`, `waiting`, or `action`, the times `answered_after_ms`, `left_after_ms`, or `arrived_after_ms`, and at the end `state = download-mode`, or for `watchdog` `moment = after` and the lines of the new answer |
| `test NAME`, `download-mode` | `sent`, with the name of the test or `download-mode` |
| `step NUMBER` | `sent`, the lines of `second_core_record` and `step_record` at the end, and for step 8 also 90 answers or more with the lines of `status`. Before an answer out of order comes `reports_skipped` with how many numbers are left out, or `report_repeated`, `report_late`, or `report_unknown` with the number that came |
| `records FILE` | `boot_record`, `clock_record`, `code_record`, `second_core_record`, `test_record`, and `step_record` (`valid` or `unknown`), each followed by its content if it is valid, `step_mark`, and `last_stop`. That of `boot_record` includes `boot_hold_failed` and `boot_found_cpu1_running`. That of `code_record` is `code_in_ram`, `code_window_0`, `code_window_1`, and `code_allowed`. That of `second_core_record` is `second_core_control`, `second_core_held`, `second_core_counter`, and `timer4_before`. That of `step_record` is `step`, `step_outcome`, `step_outcome_text`, and `step_values`. `last_stop` is `none`, `panic`, `lost interrupt`, or `exception at` with an address (Section 10 of `docs/design/recovery-core.md`), and every value except `none` has a line `last_stop_text`. An exception adds `last_stop_check_first` and `last_stop_check_next`, which say what to look at before the address is trusted. The first one is a read of the fault words of CPU1, which has to come before the next start. |

`status` replaces the file `vave-breaker/status` below `XDG_STATE_HOME`, or below `~/.local/state` if that variable holds no absolute path. The file has the same lines as the output. A failed request leaves the old file, so a script compares its `time` with the clock.

### 9.2. Exit Status

| Status | Meaning |
| --- | --- |
| 0 | Done. For `wait`, the unit answered. For `records`, the file was decoded, also if no record is valid. |
| 1 | A file, the output, or the computer failed, or the dump does not have 412 bytes |
| 2 | Wrong arguments |
| 3 | No unit found |
| 4 | More than one unit found |
| 5 | No answer in time |
| 6 | An answer with impossible content |
| 7 | The unit disappeared during the command, or started again during `keep-alive` |
| 8 | The unit does not run firmware of this project, or for `test` and `prove`, no build whose status names a test build. For `step`, also a test build without the test of CPU1. |
| 9 | Another program uses the unit |
| 10 | The unit is in download mode, for `wait` and `prove` |
| 11 | `prove` did not see what the unit must do. This includes a count that does not return to 0 before the trigger. Every other error of `prove`, except 13, means that it had not triggered the function. |
| 12 | Nobody switched the unit off for `prove rec` |
| 13 | The unit started normally during `prove rec`, so REC was not held |
| 14 | The boot record holds a reason that starts without REC could give too, so `prove rec` did not begin (Section 7.2) |
| 15 | A step of the test of CPU1 ended with a finding that stops the test |
| 16 | A step is undecided, because the unit did not answer for 60 s, was in download mode without a request, or because another error came after the command |
| 17 | A step has passed, but not all of its times arrived |

`keep-alive` ends only with an error, normally with 3 or 7 when the unit leaves.

### 9.3. Build and Charging

`just unit-build` builds a static program for `armv7-unknown-linux-musleabihf` on the development computer. It needs the target from `rustup` and the linker `rust-lld`, which is part of Rust, and no C compiler. The `justfile` pins the Rust release. The recipe installs that release only if it is missing, and `rustup` checks each download against the published SHA-256. The recipe also removes inherited Cargo and Rust settings, which could put the program elsewhere.

The program starts on the Raspberry Pi 2, and `status` exits with 8 there while the unit runs stock V15 (measured by this project on 2026-12-22).

`just unit-power on` switches the 5 V on with `uhubctl` to charge the unit between sessions, and `just unit-power off` switches it off. The battery count at which charging is needed has not been measured.

## 10. Records in Download Mode

The boot record and the clock record stay in RAM (Section 6 of `docs/design/recovery-core.md` and Section 3.6 of `docs/design/clock-and-status.md`). The flash loader of M-Flasher has no opcode that reads RAM: `FD05` reads flash, and unknown opcodes go to the ROM [MBOOT-LOADER]. The ROM has the memory read `FD07` [MBOOT-SPEC], but M-Flasher never sends it with an address. `run-ram --read` sends `FD61`, which the uploaded program has to answer [MF-JL].

The project has a small program of its own for this, `tools/ram-reader/ram-reader.S`, written from the contract in [MBOOT-SPEC]. `just ram-reader-build` writes it to `target/device/ram-reader.bin`. The pinned LLVM assembles it.

The ROM calls the first byte of the program with a pointer to three words: the send function, the receive function, and the place for a handler. The program stores the send function, enters its handler, and returns 0. It puts a `csync` on both sides of the store that enters the handler, as the program of pi32v2-isa does [ISA-RUNNER].

The handler gets the 31-byte command block, with the command from byte 15, and returns 1 if it has answered, or 0 to leave the command to the ROM. This handler answers only `FD61`, only for `0x01C7F000..0x01C7F800`, and in parts of at most 512 bytes. A zero length and a read that is only partly in this range also go to the ROM. A command for more than 2,048 bytes is therefore not answered in part.

Outside its own image the program writes only to the place for the handler and to the stack of the ROM, where it saves 20 bytes. It contains no access to the flash controller or to any other peripheral.

pi32v2-isa has a similar program under MIT-0, and that project read RAM with it on one FM-1 [ISA-RUNNER]. Its code is not copied, because OD-3 (Section 3 of `docs/design/architecture.md`) does not name that licence.

An agent may run the program (proposal, Section 6.1 of `docs/design/device-access.md`), because it only reads and is gone after a restart. This command reads the boot record, the clock record, the records of the core and of a test build, and the mark of a crash:

```sh
m-flasher run-ram /tmp/unit/ram-reader.bin --addr 0x01C30000 --read 0x01C7F000:412 -o /tmp/unit/records.bin
```

The program sends the 412 bytes in one part, because they are fewer than 512. After an exception, `--read 0x01C7F710:16` also shows whether CPU1 had a fault. No script makes this second read, and it has to come before the next start.

The address lies above both places of the flash loader. At `0x01C28000`, `m-flasher restart` could overwrite the reader while the ROM still calls its handler [MF-JL]. The scripts read the records before any command that starts the flash loader, because no measurement shows that the loader leaves this RAM alone. A read that takes longer than 60 s ends (a choice of this project), and the script goes on without the records. `just unit-timing` and `just unit-restart` leave the records out while a timing program may still answer in the RAM of the unit, and a flash write and `just flash-attest` refuse then (Section 8 of `docs/design/ram-timing.md`).

`unit-restart`, `unit-timing`, and `flash-attest` copy the programs that they need into the directory of the attempt and compare their SHA-256 there, because another command can replace them in `host_directory` at any time.

A flash write in the same session should work afterwards, because the loader installs its own handler (inferred). The program has run on the unit, and `m-flasher info` and `m-flasher restart` worked after it (Section 4.7 of `docs/research/device-safety.md`).

## 11. Tests Without a Unit

`just flash-gate-self-test` is part of `just check`. It runs the five scripts in a throwaway repository and puts fake programs first in `PATH`, among them `ssh`, `scp`, `tmux`, `m-flasher`, `vave-unit`, `lsusb`, `uhubctl`, `vcgencmd`, and `dmesg`. The scripts that build and check an image are fakes there too. Like Cargo, the fake build takes what an earlier one has left, and one case leaves another build and a change that git does not show. Neither may reach the package. The fake `m-flasher` prints the texts of the real one and logs its arguments. The gate itself has no switch for tests, so no setting turns a check off.

- One good case for each mode has to reach the write, with the expected commands. The emulator checks may run in any order, but before the first write.
- For each message of Sections 5 and 6, one bad case has to refuse with that message before `m-flasher` receives `--yes`. The copies of the scripts log the line of each refusal, failure, and unknown outcome, and the test fails if no case reached one of them.
- A write with a wrong status, a missing success text, or a lost `tmux` session must not lead to `restart` or to a new attempt.
- A start that arrives after the cancellation must not write, and an open outcome must not look like a refusal.
- One case runs the whole session of Section 7.2, from the first attestation to the first unattended write. `unit-prove` must store a proof only with the exit status of `vave-unit` and the reason in the boot record. A failure or an unclear end must block the rest of the session, the attestation, and another write of that recovery core, and a check that could not be made must store nothing. Two starts without REC must store nothing either, and the third must count as a failure. For `rec`, only an unchanged or lost boot record may give a proof. Other programs in the worktree must have no effect, and a changed program of the session must refuse. A check has to go on after its connection has ended, and it must trigger nothing if the failure cannot be stored.
- `flash` has to write an audible build and a test build with foreign hashes or features only after the owner's answers, also with the first part of the attestation alone. With one foreign hash, it has to refuse without a terminal, with piped answers, with variables that name the owner, inside `tmux`, and after each wrong answer. With a stored failure, it has to refuse in each case, also if the failure cannot be read.
- `flash-approved` has to write an audible build and a test build with foreign hashes, and to record `owner = chat`. It has to refuse a wrong SHA-256, a missing, old, or low battery count, a worktree with changes, a failed check, a stored failure, and an incomplete write. The repetition of its write has to refuse without the owner.
- A valid stamp of `flash-check` has to leave out exactly the checks of Section 5.2, and only for `flash-approved`. All of them have to run after a stamp that is missing, too old, from the future, incomplete, or half written, and after one from another commit, package, image, or program. A run that fails or is killed has to leave no stamp of either image. No variable of the emulator may reach a check, and a check that succeeds without its success text has to count as failed.
- A refusal has to stop the builds and the emulator checks that still run and to wait for none of them, and a signal has to stop the checks. A program that ignores the end has to be killed and named. A check that fails later than the others has to count.
- A line that a check prints has to appear before the check ends.
- `flash-attest` has to write the file only after the last `yes`, and to replace one only after another. Without a terminal, inside `tmux`, with two different backups, with a missing proof, with proofs of another build, or with a wrong value it has to refuse.
- `flash-forget-failure` has to delete the failure and every proof of its build, and nothing of another build. Without a terminal, inside `tmux` or `herdr`, with a wrong code, without the `yes`, or during a check it has to change nothing.
- A step has to refuse without the four proofs, out of order, with a stored failure, and while a stop exists. A step that does not pass has to leave the stop, and then no write, restart, proof, or message may reach the unit. Times that are incomplete leave none.
- `flash-bootstrap-unattended` has to refuse a wrong SHA-256, a missing, old, or low battery count, an audible build, and a second session. A failed proof has to end the session, and after a stop every further command has to refuse.
- `unit-measure-cores` has to send exactly one step, number 8, after a write of `flash-approved`, and to print the table. It has to refuse in each case that Section 7.5 lists, and then no step may reach the unit. A measurement that fails or ends early has to leave a stop, after which it and `unit test` refuse without any message to the unit. A failure to copy the answers or to print the table has to leave none.
- `unit-timing` has to run only a program that passed its checks, and never the command `firmware` of M-Flasher. It has to refuse while the unit holds the build of a bootstrap session, and while a failure of a recovery function is stored. After a hang it has to ask for the power switch, and otherwise the unit has to run its firmware again. Keep-alive messages that were sent before have to go on.
- Keep-alive messages have to end after 3 restarts, also for a build that is back on USB before the next message.
- `flash-confirm` has to refuse with no terminal, inside `tmux`, with piped answers, and with a wrong digit. A pseudo-terminal supplies the good case.

`just check-device-self-test` builds changed copies of the test build with the code of the trial in Section 5.1: in a module that the dependency list does not name, after 2,000,000,000 blocks and after 20, and behind a feature that is off in one build and on in the next. Further cases use a macro of a listed file, a macro of `fm1`, a file that a build script wrote, a portable crate, a nightly feature, an outside crate, a build script, and a procedural macro. `check-build-record` has to reject each one, and the two hashes have to stay the same, because the case would otherwise show nothing new. For the first two, `check-flash-code` has to reject the image too. Small programs in assembly show each kind of constant that it finds, and that it accepts the values beside them. `check-crates` runs on a small repository with one crate of each source, and it has to reject every changed, added, and missing file.

`just check-device` packages both builds, checks both packages, runs the sound, silence, recovery, and clock checks on the applications in them, and deletes the packages. Each application takes part only in the scenarios that boot it (Section 8 of `docs/design/device-toolchain.md`). The tests of the runner build packages of their own and change one property at a time, such as the end address, the boot area, or a CRC. The self-test of the device checks damages a real package and compares one with another linked file.

Host tests of `vave-unit` use a simulated unit and clock. For `prove`, a second simulated unit takes its decisions from the real `Supervisor` of the recovery core, and each step runs at several times around the moment at which the core clears its count. A person who switches this unit off and on four times without REC must not get a proof, after any of the other steps. The tests cover split, old, wrong, and oversized answers, and a unit that disappears. The runner tests the RAM reader with a send function of its own (Section 5 of `docs/design/device-toolchain.md`).

In a separate trial on 2026-12-23, the code of M-Flasher 0.13.0 installed a package of this project in a simulated flash, over V15 and over an earlier build. It printed the texts that the plan check expects, and it wrote only the listed sectors.

These tests cannot show that the unit itself accepts a package. The first bootstrap session showed it for one of 20 KiB (Section 4.9 of `docs/research/device-safety.md`).

## 12. Open Questions

1. Does the owner accept the questions of Section 7, which do not work inside `tmux`, and 10 minutes as the age limit for a battery count?
2. Does the owner accept that an agent may run the RAM reader (Section 10)?
3. Which message tells one build of this project from another? The answers hold no build identifier, so "the new build" in Section 5.3 of `docs/design/device-access.md` rests on the verified write.
4. Does the ROM need the `csync` around the store of the handler, and what does the chip do on a misaligned word load? The strict mode of `fm1-live` faults on one (Section 4 of `docs/research/rust-toolchain.md`), and the reader avoids it by reading bytes.
5. Does the owner accept the limits and the proofs of Section 7.2, and that an agent runs `unit-prove` during the session?

## 13. Security Considerations

The threat is an accident by an agent, or a faulty build. An agent that acts against the rules is out of scope, because it can run M-Flasher directly, and so is physical access. Packages carry no signature. The SHA-256 finds a mix-up between the two computers and does not stop someone who controls either one. Nobody here has audited `fm1-cli` or M-Flasher. The parser and the plan check limit an error in the first, and only M-Flasher's own verification limits one in the second.

The settings, the attestation, the backups, the stored records, and the output of M-Flasher, which prints the identifier of the unit, stay outside the repository. `flash-gate` prints only its own messages and those of the checks and of `flash-unit`. The self-test uses invented values. `vave-unit` treats received bytes as untrusted and holds no unsafe code. The remaining risk is a package that passes every check and does not start, which the recovery core and M-Bootloader are expected to cover.

## 14. Operational Considerations

`vave-unit` has no Cargo features and runs on Linux, on x86-64 and on 32-bit ARM. Each attempt leaves a directory below `host_directory`, and each write leaves a backup of 1 MiB in `host_backup_directory`. The owner decides when to delete old ones.

A write leaves the 5 V off, so the unit does not charge until someone switches it on again. A restart of the Raspberry Pi 2 also switches it on, and the next run of `flash-unit` switches it off.

## 15. References

All sources were read as code or documentation on 2026-12-22, unless an entry says otherwise.

- [CLI-FWSC], [CLI-HUB], [CLI-RUN] fm1-rust at d498a7d, `fm1-cli/src/package/fwsc.rs`, `fm1-cli/src/package/hub.rs`, and `fm1-cli/src/package.rs`, <https://github.com/fm1-rust/fm1-rust>.
- [EMU-FWSC] fm1-emu at c782d1e, `crates/fm1-soc/src/fwsc.rs`, <https://github.com/joakimeriksson/fm1-emu>.
- [ISA-RUNNER] pi32v2-isa, `tools/hwtest/runner.S` and `hw/fm1-2026-10-24-app/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MBOOT-LOADER], [MBOOT-SPEC] M-Bootloader, `rust/src/loader.rs`, and `docs/SPEC.md`, Section 10, <https://github.com/jvitkauskas/m-bootloader>.
- [MF-CLI], [MF-JL], [MF-MIDI], [MF-OPS] M-Flasher 0.13.0 with the 32-bit fixes, `src/cli.rs`, `src/jl.rs`, `src/midi.rs`, and `src/ops.rs`, <https://github.com/g-whiz/m-flasher>.
- [RPI-HWMON] Linux 6.12, `drivers/hwmon/raspberrypi-hwmon.c`, read on 2026-12-23, <https://github.com/torvalds/linux/blob/v6.12/drivers/hwmon/raspberrypi-hwmon.c>.
