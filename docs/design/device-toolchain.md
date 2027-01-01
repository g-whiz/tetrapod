# Device Toolchain

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-31 |
| Applies to | The pinned compiler, the emulator checks, and the crates that they build |

## Abstract

Milestone M2 proves that a pinned community toolchain builds Rust images that boot in the emulator, play a correct tone, log, and compute the same DSP results as the host. This document specifies how the toolchain is pinned and installed, which crates the milestone adds, what the two checks accept, and how CI runs them. The milestone itself produces no package that can be flashed, and its checks prove nothing about the chip.

## 1. Introduction

The owner approved milestone M2 of `docs/design/roadmap.md` and decided on Rust with pinned versions of the community toolchain (OD-1 in Section 3 of `docs/design/architecture.md`). Everything else in this document is a proposal by the project's agents within that milestone, except where it cites an owner decision.

The facts and measurements behind the design are in `docs/research/rust-toolchain.md`. Its Section 2.4 holds this project's own measurements, which come from a trial on a computer, called the trial in this document, from a CI run, and from the images of this repository.

M2 builds raw images for the emulator only, and none of its recipes can find, open, or flash a unit. The recovery core (`docs/design/recovery-core.md`), the package, and the build gate come after M2 and before M4 (Section 3 of `docs/design/roadmap.md`). Section 4 of `docs/design/flash-gate.md` specifies the `.fwsc` package, which is the format that M-Flasher installs.

One third-party package does reach the disk. fm1-emu has the submodule `fm1-sid`, pinned by commit, and Cargo checks it out with the repository. The checkout lies in the ignored directory `.toolchain/` and contains the file `web/sidplayer.fwsc`. Its firmware is under GPL-3.0-only. No recipe builds the submodule or uses the package, and nobody flashes it.

## 2. Terminology

- pin: A version or git revision, with the SHA-256 of each downloaded archive.
- pin file: `scripts/device-pins.bash`, which holds the URL and the SHA-256 of the three archives: the Rust fork, the LLVM fork, and Cargo.
- raw image: The bytes of the application, with no package around them.
- runner: The host tool `tools/vave-emulator-runner`, which boots a raw image in the emulator (Section 5).
- DSP test image: The raw image of the binary `vave-dsp-check` (Section 4).
- marker: A fixed text in the log. One marker precedes the DSP results, and another tells the runner that they are complete.
- kernel: A small function that computes a fixed set of results for the DSP check.

Section 2 of `docs/design/architecture.md` defines portable crate and hardware crate.

## 3. Toolchain

### 3.1. Pins

The pin file pins the three archives. The `Cargo.toml` and `Cargo.lock` of the root workspace pin `fm1`, and those of the runner pin fm1-emu:

| Part | Pin | Use |
| --- | --- | --- |
| Rust fork | `pi32v2-1.100.1-2` | Compiler |
| LLVM fork | `pi32v2-23.1.8-3` | Linker, C compiler, archiver, and `llvm-objcopy` |
| Cargo | 1.100.1, the official archive | Builds the images, because the Rust fork contains no Cargo |
| `fm1` | Git revision `d498a7d` | Board support, linked into the images |
| fm1-emu | Git revision `c782d1e` | Emulator library for the runner |

Cargo is pinned because building `core` needs unstable flags, which another release may change. The runner is an ordinary host program, so the host's stable Rust builds it.

The pin file does not repeat the git revisions. The device recipes run Cargo with `--locked`, so Cargo stops when a manifest and its `Cargo.lock` disagree.

The two forks are the pair that fm1-rust documents as tested. The hashes are committed to the repository. A `SHA256SUMS` file fetched beside an archive is not trusted for this, because whoever replaces the archive can replace that file too.

`fm1` comes from git and not from crates.io. Version 0.2.7 on crates.io also played the tone in the trial, but it has an older audio interface and gives the application 240 KiB of RAM by default instead of 496 KiB.

The two `Cargo.lock` files, of the workspace and of the runner, pin all other crates. A change to a pin is a reviewed commit of its own (DEP-5 in `docs/rust-coding-standards.md`), because new compiler output can break code that has not changed. It also changes the dependency hash of the recovery core (Section 9.1 of `docs/design/device-access.md`).

### 3.2. Installation

The recipe `toolchain-install` installs the toolchain into `.toolchain/<key>/` in the main checkout, where the key is derived from the hashes of the three archives. Git ignores the directory. A worktree finds it through the common git directory, so all worktrees share one copy, and branches with different pins do not disturb each other. The two forks take about 725 MB, and Cargo, the archives, and the fetched crates come on top.

The recipe works in this order:

1. Download each archive into `.toolchain/downloads/`, unless it is already there.
2. Compare its SHA-256 with the pin file. Stop if a new download differs. Download a stored archive again if it differs.
3. Unpack the archives into a temporary directory, and check that the compiler, the linker, and Cargo start.
4. Rename the finished directory to its final name.
5. Fetch the crates and git repositories of the workspace, the runner, and the standard library into `.toolchain/cargo/`.
6. Create an empty ready file in `.toolchain/cargo/`. Its name is derived from the hashes of the three archives and from the contents of both `Cargo.lock` files.
7. Build the packager `fm1-cli` of fm1-rust, and move it to `.toolchain/<key>/packager-<revision>/`. Its revision is the one that `Cargo.lock` pins for `fm1`, and its own lock file pins its dependencies.

The recipe skips steps 1 to 4 when the toolchain is already installed, steps 5 and 6 when the ready file and the packager exist, and step 7 when the packager exists. A download fails when no connection forms within 30 s or when it stays below 1 KiB/s for 30 s, and the recipe retries it at most three times.

The other device recipes stop unless both the toolchain and the ready file exist. An interrupted installation therefore never looks complete, and `just toolchain-install` has to run again after either `Cargo.lock` changes. A lock lets only one installation run at a time, so running the recipe twice, or from two worktrees at once, is safe.

Nothing outside `.toolchain/` changes. The recipes pass the paths of the compiler and the linker to each command. The alternative, `rustup toolchain link`, was rejected because it changes the global Rust installation.

The other device recipes run Cargo offline. `emulator-page-build` and `unit-build` are the exceptions. They use the pinned Rust release of the host, fetch it and missing crates, and `emulator-page-build` also fetches the emulator.

### 3.3. Compiler Settings

| Setting | Value | Reason |
| --- | --- | --- |
| Merging of equal ends of blocks | Off, through `-Cllvm-args=-enable-tail-merge=false`, in all code except the recovery core | It can make a branch read the wrong register (Section 2.2 of `docs/research/rust-toolchain.md`). The option costs 8,192 bytes in the release build, and as many in the test build with `vave-canvas` at 3. By the estimate of `just device-cost`, the slowest song needs 0.08% more cycles, and the most expensive small kernel 4% more (both measured at `53d84c8b6` on 2026-12-31). The core is built with merging, because only so does it keep the bytes that worked on the unit. None of its branches reads such a register. |
| Machine verifier | Always on, through `-Cllvm-args=-verify-machineinstrs` | It finds some invalid machine code of a young backend. In the trial the image was the same with and without it. |
| `-machine-outliner-reruns` | Never used | LLVM 23.1.8-3 has a known miscompilation with it |
| Profile | Fat LTO, one codegen unit, `panic = "abort"` | The settings that the trial measured |
| Level of outside crates, `vave-firmware`, `vave-kernels`, `vave-project`, `vave-ram-timing`, `vave-recovery`, `vave-recovery-core`, `vave-seq`, and `vave-ui` | `opt-level = "s"` | Flash is limited |
| Level of every other crate, also of one that does not exist yet | `opt-level = 3` | A new crate then needs no entry in the profile, which the dependency hash covers. The sound engine does not fit into the time of a block at `"s"` (Section 5.5 of `docs/design/benchmark.md`) |
| Level of `vave-canvas`, except in the three test builds | `opt-level = 3`, as above | At `"s"`, the slowest step of the overview in the first scene needed 12.4% of a block instead of 7.9% (Section 3.2 of `docs/design/interface-code.md`) |
| Level of `vave-canvas` in `vave-firmware-test`, `vave-firmware-store-read`, and `vave-firmware-store-sector` | `opt-level = "s"` | At 3, the code of the test build in the flash could grow by only 11,660 bytes and not by the 16 KiB of Section 3.5. At `"s"`, it is 17,010 bytes. Nothing in the test build measures the drawing |
| Level of `vave-app`, `vave-demo`, and `vave-panel` in `vave-firmware`, `vave-firmware-test`, and `vave-firmware-emulator` | `opt-level = "s"` | Only so does the test build fit into a package. It takes 16 KiB less. In the release build, smaller functions also take less RAM. At 3, the compiler turned the divisions by constants in `vave-demo` into 39 products of 64 bits, and one of them stood beside a load of 16 bits (counted in the build with the simple sounds). Such products can fail on the chip (Section 9 of `docs/research/hardware.md`). |
| Warnings | Denied, including those of the linker | A linker message can hide a broken image |
| Settings from outside | Environment variables that start with `CARGO` or `RUST`, and Cargo configuration files outside `.toolchain/cargo/`, have no effect. A configuration file in that directory stops the build. | They would change an image, and the repository would not show it |
| `core` | Built from source for the target `pi32v2-none` of fm1-rust | The verifier then also checks `core` |

The compiler also has a built-in target, `pi32v2-unknown-none`, with a prebuilt `core`. It built faster and passed the same tests in the trial. It was rejected for now because the project's verifier flag does not check that `core`, and fm1-rust does not use this route.

The verifier itself crashes now and then while it builds `core` (Section 2.2 of `docs/research/rust-toolchain.md`). Such a crash fails the build. No recipe retries it silently, because a retry would also hide a real finding.

### 3.4. Raw Image

`just device-build IMAGE` links one image and extracts its raw bytes with `llvm-objcopy` into `target/device/IMAGE.bin`. The image is one of these:

| Image | Binary and feature |
| --- | --- |
| `vave-firmware` | The firmware with its default features, a release build |
| `vave-firmware-test` | The firmware with `recovery-test`, a test build |
| `vave-firmware-store-read` | The firmware with `recovery-test` and `store-read`, a test build that reads the flash chip at its start (Section 7.1 of `docs/design/flash-storage.md`) |
| `vave-firmware-store-sector` | The same with `store-sector`, a test build that can write one sector |
| `vave-firmware-store` | The firmware with `store`, an audible build that saves projects |
| `vave-firmware-load` | The same with `load-report`, which also measures the time of its blocks and counts its pictures, with the real sound. Nobody plays it. |
| `vave-firmware-emulator` | The firmware with `emulator-log` |
| `vave-dsp-check` | The binary `vave-dsp-check` with `emulator-log` |
| `vave-prototype` | The binary `vave-prototype` with `emulator-prototype`, for the emulator only (`docs/design/interface-code.md`) |
| `vave-drawing-cost` | The binary `vave-drawing-cost` with `emulator-prototype`, which draws each screen of the interface for `just device-drawing-cost`, for the emulator only |
| `vave-store-check` | The package `vave-store-check` with `emulator-log`, for the emulator only (`docs/design/flash-storage.md`) |

For the first six images, the recipe also writes `target/device/IMAGE.record`, which lists the crates, the features, and the files with unsafe code of the image. For that, the compiler checks the code a second time during the build (Section 5.1 of `docs/design/flash-gate.md`).

One commit gives the same image in each directory, also with the toolchain in another place. A worktree, the copy of the flash gate, and CI therefore check and flash the same bytes. For commit `7e726369d`, both images had the same SHA-256 on a development computer and in CI (measured by this project on 2026-12-30). The run of the flash gate is inferred, because it builds with the same script.

Only one path had entered the images. Cargo mixes the path of `RUSTC_WORKSPACE_WRAPPER` into the metadata value of each crate of the workspace. That value is a part of every symbol name, and the order of the functions follows from the names. `device-build` therefore passes `expand-crate` as a plain name, which Cargo finds in `PATH`.

`just check-device-same-image` builds both images of the firmware once more in another directory, with a copy of the toolchain, and compares them. It also prints their SHA-256, so that the results of two computers can be compared.

Two other solutions were rejected. `--remap-path-prefix` left the metadata values different (measured), because it changes only the paths in the text of an image, and the images hold none. A mount namespace or one fixed directory for all builds needs permissions that not every computer grants, or lets only one worktree build at a time.

The recipe links the program `vave-recovery-core` first and writes it to `target/device/vave-recovery-core.bin`. The build of the firmware embeds these bytes.

A build leaves the file `target/device/IMAGE.stamp`. It holds a hash of everything in the checkout that a build can read, which is `Cargo.toml`, `Cargo.lock`, `crates/`, `assets/`, and `scripts/`, with the names of the toolchain and of the fetched crates, the variables whose names start with `VAVE_`, and the SHA-256 of each result. The options of the compiler are in `scripts/`. If all of these still agree, the next call does nothing and ends after 0.3 s (measured by this project on 2026-12-31). A flash builds in a new copy of the commit, which has no stamp, and the script reads none there.

`just device-check` compiles both images only as far as the errors and warnings of the compiler need it. It does not link, so it finds neither a missing function for the code in RAM nor an image that is too large.

Builds in one worktree take a lock and run one at a time. The first six images come from the same binary name, so a second build could otherwise replace the binary before the first one has copied it.

The image tool `fm1-cli` of fm1-rust was rejected for raw images, because its command `fm1 package --app-only` also writes a `.fwsc` package, and only `just device-package` may make one. The flash gate uses it as the packager for that reason (Section 4.1 of `docs/design/flash-gate.md`). The bytes from `llvm-objcopy` equalled those from `fm1-cli` for both images of the trial.

### 3.5. Code in RAM

The instruction cache is smaller than the code of the sound engine (Section 5.6 of `docs/design/benchmark.md`), so the firmware copies the functions that cause the most misses into RAM at the start. Each build has a list of them in `crates/vave-firmware/`:

- `ram-code.txt` for the test build, which times the songs of the engine
- `ram-code-release.txt` for the release build and `vave-firmware-emulator`, which play the engine through `vave-demo` and draw the interface
- `ram-code-store-sector.txt` for `vave-firmware-store-sector`. It is the list of the test build without the functions that render the metal sounds and the reverb and start a sound of the kit, because the routine that writes a sector needs their room. Nothing times the songs in this build.

These rules apply to all of them:

- The dependency hash does not cover the lists (OD-198 in Section 3 of `docs/design/architecture.md`), so a new list needs no bootstrap session. The hash covers the files that limit it: `build.rs`, `check-ram-code`, `stack-depth-code`, and `pi32v2_code.py`.
- `build.rs` accepts only a regular file, and only lines that start with the name of `vave-dsp`, `vave-mod`, `vave-seq`, `vave-engine`, `vave-demo`, `vave-canvas`, or `vave-ui` and hold nothing but letters, digits, underscores, and stars.
- Each function has a section of its own, whose name ends in the mangled name of the function. `build.rs` turns each line of the list into a pattern for these names and writes a linker script. This works after link-time optimization, and the portable crates need no attribute. A star in a line stands for what changes between builds, such as the hash of a crate.
- The script puts the functions into the section `.ram_code` behind `.data` and defines symbols for its place in RAM and in the flash. The start-up code of `fm1` copies only `.data` [BSP-LD], so it leaves these functions alone.
- `ram_code::load` of `vave-firmware` copies the section once the watchdog, the clock switch, the service interrupt, and the display have started, and before the first call of the engine. It then compares the copy with the flash. If they differ, the main loop stops, and the watchdog resets the unit (Section 14 of `docs/design/recovery-core.md`). `load` returns a token, and the function that sets the engine up takes it, so the compiler rejects an engine that starts without the copy.
- `load` first reads the two windows of addresses from which CPU0 may run code. felucca-bsp gives their registers, `0x01EEE380` to `0x01EEE38C`, and says that a fetch outside both raises an exception (`chip/fm1_guard.h` at 5e54988, code, Medium). Another FM-1 had both windows open over `0x00000000..0x07FFFFFF` in a program that the ROM had started, as the comment of fm1-emu says. No source says what M-Bootloader 3.1 leaves. The build writes none of these registers and stores what it found in a record in RAM (Section 10 of `docs/design/recovery-core.md`). If neither window holds the whole section, `load` copies nothing, and the image runs without the instrument (Section 5.4 of `docs/design/instrument.md`).
- The script comes before that of `fm1`, because the linker gives a section to the first pattern that fits.
- A line can also name a table in a static, because each one has a section of its own too. The checks count it as a function.
- The code may take 92 KiB, and it has to leave 4 KiB free below the stacks of CPU0. The stacks of CPU1 lie elsewhere (Section 5.9 of `docs/design/benchmark.md`). `build.rs` sets both limits, and the link fails beyond either one. `just check-device-ram-code` prints the number and the bytes of the functions in RAM. A change that makes a listed function larger can stop the link. A line with a small gain then has to go. The compiler decides in each image anew which functions it puts into their callers, so the functions of the list that both images need are marked `#[inline(never)]`.
- The limit of 92 KiB is the row for code in the split of Section 7.1 of `docs/design/architecture.md`. The release build has more free RAM than that, because only the test build holds the memory of the measurement. The voices, the projects, and the drum kits of the planned firmware take this room, so the limit is the same for both builds. The list of the release build comes from a recording of the scenes with three effects and four modulators on each track, once with the default effects and once with the most expensive settings, in which every chop is stretched (Section 8.2 of `docs/design/instrument.md`). The recording is from 2026-12-31, with a limit of 90,112 bytes, so that new features find at least 4 KiB of room. The scenes play no sine and no noise, so the functions that prepare them stay in the flash. The list of the test build comes from a new recording of its songs on 2026-12-31, with a limit of 93,184 bytes. 13 functions that `ram-code-propose` named at that time are not in it, because they were only neighbours of functions that run often. The recipe no longer names such functions. The filters of the decoders are not in it, because their table in RAM did not lower the load of a scene (calculated).
- A call reaches 4 MiB in each direction [BSP-LD]. The script puts the section 96 KiB below the stack of the interrupts, which is as high as the largest section and the reserve allow. Its first function reaches the first 380 KiB of the flash, and a function that lies higher in the section reaches further by its distance from the start. Only the code counts, because constants are loaded by their address. Below `.data`, where the section began before, it reached 258 KiB, and a build with the options of the effects did not link. The linker reports a call that reaches too far.
- The functions lie in RAM in the order of the list. The functions of the compiler that copy and fill memory lie behind all other code that calls connect with the code in RAM, so the functions that call them have to come last in the list. `just ram-code-order IMAGE` prints the list in the order with the most room. `just check-device-ram-code` prints by how much the code in the flash of each build may grow before a call reaches too far, and fails when the release build has less than 16 KiB left. For the test build, it only prints the room, because nobody plays this build and the link fails by itself when a call reaches too far. A reserve would only stop a branch earlier.
- The test build has more code than the release build, mostly because it also holds the small cases and the measurement of the songs. `table.ld` puts the code of the small cases and of `vave-canvas` into the section `.far_text`, behind the constants. In the test build, no call connects this code with the code in RAM, so its place does not count, and all other code lies lower. If such a call appears later, `ram-code-reach` counts it, and the link fails when it reaches too far.
- The place in the flash is a second limit. Code, constants, and the breaks or the table have to end before `0x020C0000` (Section 5).

The link fails if a line of the list fits no function, or if the code is larger than one of its limits. The pattern of a line can also fit functions of other crates, such as one of `core` for a type of the engine. `check-ram-code` therefore looks at the linked image. `device-build` runs it on each build of `vave-firmware` before it replaces the one of before, unless the list names no function, as for a new recording. The flash gate runs it once more on each image that it builds, with the lists of the exported commit, and `just check-device-ram-code` runs it for both builds, and then checks the room named above. `check-ram-code` fails in these cases:

- The list is no regular file, or a line does not have the form that `build.rs` accepts.
- A function that fits a line, or a copy of it that the compiler made, lies outside the section.
- The section holds a function that no line names, or one that another crate than these seven defines. The default method of a trait counts as one of another crate, because its name starts with the type and not with the trait.
- The section holds a function whose name contains `vave-firmware`, `vave-recovery`, `vave-panel`, `fm1`, or a crate below it, for example as the type of a parameter.
- The section holds bytes that belong to no function.
- A path from the start of the image reaches a function in the section before it reaches `load`.
- `load`, the service interrupt, the interrupt of TIMER5 that `fm1` installs, the exception handler, or any other function that returns from an interrupt can reach a function in the section or lies in it. They can run while the copy is incomplete.

A path includes calls, jumps, and functions that end with a jump into another one.

A list has to be chosen again when functions in it are split, renamed, or get another size. For the release build, the three recipes for it take `vave-firmware` as their last argument:

1. Leave only the comments in the list. A line for a function that is gone would stop the link.
2. Run `just ram-code-record RECORDING`, and the runner writes down the lines of code that the build runs in the emulator. The test build times its songs, in the time that the chip needs by the model of its caches. The release build plays its four scenes on the overview twice, with both setups named above. Its time leaves out the missing lines, because it would draw nothing without code in RAM. `scripts/ram-code-choice --help` describes the form.
3. Run `just ram-code-propose RECORDING BYTES`, which prints the lines for the list. It proposes no tables.
4. Put the lines into the list, run `just ram-code-order`, and replace the list by what it prints. If the build does not link in the first order, move the functions that the linker names to the end.
5. Run `just check-device-ram-code`. `just song-times-model` shows the gain in the test build, and `just check-device-scenes` that in the release build.

`just ram-code-propose-self-test` checks the choice with small recordings, and the order and the room with small programs that do not exist and with the present test build. `just ram-code-propose` sends the recording through the model of the instruction cache. In ten steps, it adds the functions that save the most cycles for each byte in the slowest block of each song, or in all of each scene. The code between two blocks of a song also goes through the cache. A line of the list is the name of a function with stars for what the compiler can change. The recording says which instructions ran, and a line of the cache counts only for the functions of which an instruction in it ran. A function with the attribute `#[cold]` is never proposed, because the compiler puts it into a section that the script of the linker does not see. The source of the crates says which functions have it. A large function can be missing in a proposal although it runs often, because it stays in the cache once the rest is in RAM.

No check sees that the compiler has put a copy of a small function into its caller in flash. Only the model of the cache shows this, with `just song-times-model`.

The recovery functions do not depend on this copy (Section 14 of `docs/design/recovery-core.md`).

The copy needs no flush of the instruction cache. Confidence is Medium, because no source says it and only this evidence supports it:

- The caches of the chip belong to the code and constants in the flash. Code in SRAM ran without a miss in the measurements of this project (Section 2.2 of `docs/research/hardware.md`).
- The start-up code of `fm1` copies `.data` from the flash into RAM, clears `.bss`, and calls `main` with no flush in between [BSP-LD]. The clock switch of this firmware lies in `.data`. It has run on the unit right after that copy, also after resets by the watchdog and without a power cycle (Section 2.3 of `docs/research/hardware.md`).
- No firmware that was searched flushes an instruction cache. felucca-bsp and four others flush lines of the data cache after they have written to the flash.

This does not prove it for a changed program at the same address. The code of the clock switch was the same in each of these starts, so an old line in a cache would not have shown. `load` runs before any function of the section, so within one start no old line can exist. Only a start without a power cycle after another build could meet one. `csync` separates the copy from what follows. Section 8.1 of `docs/design/instrument.md` repeats the first run after such a restart.

Three alternatives were rejected:

- The attribute `link_section` in the portable crates. It counts as unsafe code, which these crates do not hold.
- A pattern for `.data` in the linker statement `OVERWRITE_SECTIONS`. The linker then computed a wrong address for the copy in the flash, and only a check in the script of `fm1` noticed it.
- Let the start-up code of `fm1` copy the section together with `.data`. It needs no unsafe code, but the watchdog then starts 4 ms later, a fault in the copy happens before the recovery core runs, and 19 scenarios of `just check-device-recovery` failed (emulator).

## 4. Crates

| Crate | Kind | Content |
| --- | --- | --- |
| `vave-dsp` | Portable | The project's DSP code: the parameter ramp, the stereo gain, the functions `sine`, `exp2`, `tan`, and `log2`, and the components that `docs/design/benchmark.md` specifies. The kernels run all of them. |
| `vave-kernels` | Portable | The kernels of Section 7, the full load, the cases, the statistics, and the records of the benchmark (`docs/design/benchmark.md`), and what an image and the runner must agree on about the log: `LOG_REGISTER`, `RESULTS_START`, and `RESULTS_END` |
| `vave-firmware` | Hardware | The firmware binary, which runs the instrument (`docs/design/instrument.md`) and embeds the recovery core, and the second binary `vave-dsp-check`, which runs the kernels as target code and emits the results. A third binary, `vave-prototype`, runs the interface, and a fourth one, `vave-drawing-cost`, draws its screens. |
| `vave-ram-timing` | Portable library, hardware program | The cases and results of the timing program, and the program `ram-timing` that runs in RAM in download mode (`docs/design/ram-timing.md`) |
| `tools/vave-emulator-runner` | Host tool | Section 5. It has its own workspace, which keeps the emulator's dependencies out of the firmware's lockfile. |

`docs/design/recovery-core.md` specifies `vave-recovery` and `vave-recovery-core`, and `docs/design/instrument.md` specifies `vave-app` and `vave-panel`. `docs/design/flash-storage.md` specifies `vave-hal`, which holds only the driver of the store so far, and `vave-store-check`. The other crates that access hardware are the recovery core, which must not share code with the firmware, and `vave-ram-timing`, which uses five registers and must not use `fm1`, because that crate takes over the whole chip. `vave-firmware` depends on `fm1` directly until `vave-hal` holds the interface to it.

`vave-dsp-check` is in the package `vave-firmware` because all binaries write to the emulator's log through the same module. That module holds unsafe code, a volatile write to a register, and a second package would need a copy of it or a crate for it. The binary requires the feature `emulator-log`, so a default build leaves it out. The same feature makes `vave-firmware` itself depend on `vave-kernels`. `vave-app` depends on it only in the test build, for the measurement of Section 3.2 of `docs/design/instrument.md`.

The memory that the binary lends to the kernels is too large for the stack. It lies in a static of the crate `static_cell`, which lends it once and needs no unsafe code here. `vave-firmware` uses this crate for the block of the audio output too.

The kernels are in a crate of their own so that both sides compile the same source. Two copies could differ, and the check would then compare two programs.

The root `deny.toml` allows the git source of `fm1`, and allows MIT, Apache-2.0, and MPL-2.0 only for the crates that need them. The owner allows these licences for reuse (OD-3). Path dependencies between the project's crates name a version, because `deny.toml` bans wildcards.

The runner cannot inherit from the root workspace, so it has its own `deny.toml` and a copy of the lint tables in its `Cargo.toml`. `check-lint-tables`, which is part of `just check`, reports every lint that differs between the two workspaces. Nothing compares the settings that the two `deny.toml` files share.

## 5. Emulator Runner

The runner uses `fm1-soc`, the library of fm1-emu, with its just-in-time (JIT) compiler. It boots a raw image and captures the audio and the log. For the recovery scenarios it also acts as the USB host, presses keys, and lets the image run over resets (Section 11.1 of `docs/design/recovery-core.md`).

| Event | Result |
| --- | --- |
| The DSP test image writes the end marker | The runner stops, and the check judges the capture |
| 10 s of emulated time pass first | Failure |
| The emulated CPU faults | Failure |
| Less than 1 KiB of a stack is still unused | Failure |

The checks that run one instruction at a time look at the registers of the chip again only after the image has used one, an event has come, or an exception was raised. This changes no result. Everything that the model of the flash chip answers or takes counts as such a use, and so does each access while it watches the image.

Link-time optimization of the runner saved 7% of a scene but made each build about 40 s longer (both measured by this project on 2026-12-31, on the development computer). Nearly every job of CI builds the runner, so the runner does not use it.

The runner takes no snapshot of a started image, so each scene and each scenario runs its start and its set-up again. The processors and the devices of fm1-emu cannot be copied, and their fields are private. A snapshot therefore needs a patched copy of three of its crates, or a copy of the whole process, which needs unsafe code.

The time limit does not apply to the sound check, the silence check, the check of `vave-prototype`, and the recovery scenarios, which have limits of their own.

The images have one stack for the main code and one for the interrupts directly below it (Section 7.1 of `docs/design/architecture.md`). They replace the two stacks of 8 KiB that the linker script of `fm1` sets [BSP-LD]. If the main code needs more than its stack, the next interrupt overwrites the variables of the function that runs. This gives wrong results without a fault, and only if an interrupt comes at the wrong moment, so an unrelated change to the code can hide or show it. A comparison of results is therefore no reliable test for it.

The linker script of `fm1` gives an image at most 585,440 bytes, or 884,448 bytes if the image sets the symbol `__fm1_assets_xip_end` [BSP-LD]. `vave-dsp-check` and `vave-prototype`, which never leave the emulator, set it to `0x020D8000`, which is `0xDC000` in the flash and the most that this script allows. This is 48 KiB before the end of the application area. The prototype needs more than the first limit because all of its crates are built for speed. `vave-dsp-check` holds every kernel, and needs more since the sound engine is built at `opt-level = 3`. The packager has the first limit only for an application without separate data [CLI-RUN].

`vave-firmware` sets the symbol to `0x020C0000`, so the code and the data behind it share 786,144 bytes in the release build and in the test build. The breaks take 180,096 of them in the release build. `just device-size` prints the flash and the static RAM of each image. In the release build, the free flash is the first limit for further code, because the code in RAM reaches further (Section 3.5).

These further measures were tried in the release build. None is used, because the room is enough:

| Measure | Code saved | Cost |
| --- | --- | --- |
| `vave-ui` or `vave-firmware` at `opt-level = "z"` | None, the code grows | - |
| `vave-canvas` at `opt-level = "s"` | About 6 KB | Slower pictures |
| `vave-mod` at `opt-level = "s"` | About 6 KB | Slower modulators in each block |
| `vave-engine` at `opt-level = "s"` | About 20 KB | Slower sound in each block |

The savings come from linked images. The costs in cycles were not measured.

The recorded breaks lie behind the code. `breaks.ld` of `vave-firmware` puts them into the section `.fm1_assets`, which is the documented way of fm1-rust for data in flash [BSP-ASSETS]. These are its properties:

- The section is a read-only segment of its own. It starts at the first sector of 4 KiB behind the last byte that the image loads from flash, which includes the code for RAM. The packager requires this place.
- The script finds the static with the breaks by its name, so no code needs an attribute with `unsafe`. The link fails if the section does not have the size of `assets/breaks/breaks.bin`, or if it reaches `0x020C0000`, which is `0xC4000` in the flash. Section 7.2 of `docs/design/architecture.md` proposes other limits for later. Code and breaks together may therefore take 786,144 bytes.
- Nothing changes on the chip. The flash controller shows the flash from `0x4000` on at `0x02000000`, without a gap and for all of the application area. The symbol `__fm1_assets_xip_end` changes only the length of a region in the linker script. Code and breaks are read through the same caches as before. The register for the start of the window, `0x4020C`, has to hold `0x4000`, which the driver of `fm1` for the flash checks and never writes (`fm1/src/storage/chip/ram.rs`). The images of this project do not touch it.
- The package gets a second record, `assets.bin`, beside `app.bin` in the same `flash.bin`. `device-package` leaves out `--app-only` for the release build and for the test build. M-Flasher writes `flash.bin` from `0x4000` to its end and checks the CRC of both records before that. It refuses a package only if it reaches the factory data of the unit from `0xFF000` on, and has no limit for the application at `0x93000` ([FLASHER-32], `src/ops.rs` and `src/formats.rs` at 428481d, code).
- The test build has no breaks. `table.ld` puts the table of 36,864 bytes that its small cases read into the same section, as the breaks of the release build. The link fails if the table is missing or if it reaches `0x020C0000`. The test build has not run on the unit in this form.
- `check-package` accepts this second record only directly behind the application, with the right CRC and with erased bytes around it. It still accounts for every byte of the file and still refuses a package that ends beyond `0xE8000`.

The release build of commit `7d7a40aad`, which ends at `0x9D000`, is the first image of this project beyond `0x93000` that has run on the unit (observed on 2026-12-29).

The runner accepts an image that keeps the stack pointers it found at power-on, or one whose stacks lie where `crates/vave-firmware/stacks.ld` puts them. It rejects every other place, because it cannot tell which bytes to check there. It checks the stacks in two ways:

- It fills both stacks with a pattern before an image starts. An image that has changed any of the last 1,024 bytes of a stack is rejected. The runner looks at these bytes each time it stops the image, which includes the moment before each reset, unless nothing has written to them since the last look. It marks them in the way in which the emulator marks code in RAM, so the emulator counts these writes.
- It compares the stack pointer with the same limit. In `just device-cost` and `just check-device-cost-table`, which run `vave-dsp-check` one instruction at a time, it does this after every instruction. In all other runs it does this only when the emulator returns from the machine code that it compiled.

A frame that skips the last 1,024 bytes without a write to them is therefore certain to be found only in `vave-dsp-check`, by `just check-device-cost-table`. The other runs may miss it. A function that builds a large value on its way into a static holds one or more copies on the stack, so it must not call the code that renders.

`just check-device-stack-depth` looks at the release build and the test build without running them. It follows every path through the code and through the recovery core in it, and adds up the frames of all functions that can be active at the same time. It fails in these cases:

- Less than 1,024 bytes of a stack would stay unused. On the stack of the interrupts, all interrupt entries count together, because interrupts of different priorities can nest. The check knows these entries by their return from an interrupt.
- The program of CPU1 needs more than its stack of 11,264 bytes, less the guard of 256 bytes. Its entry follows the same rules as the other two.
- The entry for exceptions, `vave_exception_entry`, is missing or uses the stack. It never returns, and the stack pointer may be the fault that it handles. If it lies in RAM, because the image turns the flash window off, it may not call the recovery core, which lies behind the window.
- A function can call itself, or does not leave the stack as it found it.
- A call or a jump leads to an address in a register that the check cannot find, and `scripts/stack-depth-code` does not list the call.

The labels of the interface use the formatting code of `core`, which calls functions through their addresses. The check lists the functions of `core` that do this. For each of their calls it takes the deepest formatter or writer whose address is anywhere in the image. In the same way, it lists the function of `vave-app` that calls the clock through its address. The list also holds the number of functions that each call can lead to, which the check prints. It rejects an image with another number, because a pattern can miss a function whose name has changed.

The check prints the largest sum for each of the three stacks. In the test build, the sum for the main stack comes from the set-up of the instrument, whose interface has a temporary copy there. The start values of the songs are copied from the flash to their place instead, because their copy on the stack left only 132 bytes above the reserve. `just check-device-sound` and `just check-device-silence` print how much of each stack their run in the emulator used. `vave-dsp-check` is not part of this check.

`just check-device-frame-sizes` looks at `vave-dsp-check` and fails if a function of `vave-dsp`, `vave-mod`, `vave-seq`, or `vave-engine` has a frame above 2,048 bytes, which is the limit of Section 11.1 of `docs/design/engine.md`. It follows the paths through each function as `just check-device-stack-depth` does, and a frame is the most that the function itself takes on one of them. A function that ends with a jump into another one also gets the frame of that one, if it is larger. The check does not see the functions of the engine that the compiler puts into those of a kernel.

The USB driver of `fm1` needs two parts of the chip that the emulator leaves out (Section 4 of `docs/research/rust-toolchain.md`). The runner puts them on the emulated bus, with the behaviour that the driver expects [BSP-COPY]:

- The memory-copy unit at `0x41300`. A copy is done at once and never fails.
- The CRC that the USB unit stores after received data. The runner adds it when the driver copies a receive buffer.

fm1-emu does not know two instructions of the test build: the sum of two products `r1_r0 += r2.h,r2.l *|* r3.h,r3.l (ssat)`, and `r1_r0 = copex(r1_r0) (16)`. The runner computes them itself, only in the form with these registers. It gives the results that the test build expects, so a run says nothing about how the chip carries them out.

For the recovery scenarios the bus also imitates the waiting time and the faults of the bridge to the power domain, the access key, the write limit, and the core reset (Section 11.1 of `docs/design/recovery-core.md`).

At each reset, the runner stops TIMER4 and keeps its count, as the unit does (Section 2.6 of `docs/research/hardware.md`). fm1-emu would clear the count.

No source settles how the chip treats CPU1 in some cases, and the unit has answered a few of them as in the column "Off" (Section 2.6 of `docs/research/hardware.md`). The runner has options, which are all off by default:

| Option | Off | On |
| --- | --- | --- |
| The image may start CPU1, which is on for both firmware images | The runner rejects the image | CPU1 begins at the address in `0x01C7FFF8` when the image clears the hold bit after it has set the run bit, while bit 3 of `0x10008` is set. A start without one of these, or a second one after the same reset, is a failure. |
| CPU1 runs through resets | Each reset holds CPU1 | A CPU1 that is not held goes on with its registers |
| Faults of CPU1 reach CPU0 | Only CPU1 takes the exception | CPU0 takes it too, if it has enabled it |
| CPU1 misses its faults | CPU1 takes the exception | CPU1 goes on after the instruction |
| CPU1 never starts | A start works | A start has no effect |
| CPU1 ignores the hold | The hold bit stops CPU1 | The bit reads back, and CPU1 runs on |
| Restored windows stop CPU1 | CPU1 runs on | CPU1 stops when the image restores the limits of the program counter |
| CPU1 stops after a number of instructions | It never stops | It stops for good |
| The bootloader holds CPU1 | It does not | It holds a CPU1 that ran on through a reset, some instructions later |
| Work of CPU1 shares the RAM | CPU1 writes only to its own places | It may also write to the memory below its own code, which is `.bss` with the engine, and to the main stack of CPU0, on which the jobs lie. This is on for both firmware images. |

CPU1 takes an exception through the vector at `0x01C7FE04`, which both processors share, with its cause in `0x01EEF2D4`. No instruction after the faulting one runs. If the vector is empty, the runner fails. The scenarios of the recovery core use the options.

The runner judges every write of CPU1. A program of the image may write only to the mailbox at `0x01C7F700..0x01C7F708` and `0x01C7F70C..0x01C7F720`. The real worker may also write to its stacks at `0x01C7C100..0x01C7EF00`, to two words behind them, and to the registers that check its stack pointer. Any other write fails the run, among them each write to the flash controller, the clock, the power domain, and the records. The program of the image that waits for work runs compiled. Compiled code writes to RAM directly, so the runner marks each word of RAM outside these places, and a compiled write to a marked word goes through the emulated bus, which judges it. It also marks the last 1,024 bytes of the main stack, so that the emulator counts each write there. The small programs run without the compiler. Tests of the runner cover each forbidden range and a compiled loop that leaves its place.

For the image `vave-store-check`, the runner replaces the flash chip, SPI0, the flash controller, and the window of the store (Section 6.2 of `docs/design/flash-storage.md`).

For the clock switch, the runner also supplies the clock registers of the V15 bootloader and the expected ticks for its emulated clock, for the sound check and the silence check too (Sections 3.4 and 5.1 of `docs/design/clock-and-status.md`).

The alternative was the constructor of `fm1` that uses no memory-copy unit. It was rejected because the tests would then exercise a different USB path from the one that is flashed.

Two alternatives were rejected:

- The released `fm1-emu` program needs 15 to 18 s for each emulated second, prints only the first 20 log lines, and refuses a package without a boot area.
- The simulator of pi32v2-isa needs 72 s for the DSP results that the library computes in 0.04 s. It remains useful as an occasional second opinion.

`just device-cost` uses `vave-dsp-check` for an estimate. The runner steps through the image one instruction at a time, decodes each instruction with the table of pi32v2-isa in `fm1-isa`, and adds its cost and its waits. It charges each instruction by the address at which the processor stood before it, and it refuses an image that runs an instruction whose cost it does not know. The words between the stages of a block show to which stage an instruction belongs. The output gives the stages of the slowest block of each kernel. The column `largest` holds the largest calibrated cost of each stage in any block, and their sum, because a stage can cost more in another block than in the slowest one. For both decoders of `vave-dsp`, it also gives the cost of each frame at two speeds, less that of the kernel `empty`. For each function of the project store, it gives the slowest call, the sum of all calls, and the stack below the caller. Section 5.5 of `docs/design/benchmark.md` holds the results. The recipe prints figures and judges nothing. `just check-device-cost-table`, which is part of `just check-device`, makes the same run and fails if a cost in the table of the engine lies more than 2% below its estimate or too far above it.

`just device-drawing-cost` uses `vave-drawing-cost` in the same way for the time that the screens need (Section 3.2 of `docs/design/interface-code.md`). The image marks in its log where each step of a picture begins and ends. The recipe fails if a step needs more than the limit in that section, so `just check-device` runs it.

The log goes through the debug-message register at `0x1EEE244`, which the emulator turns into text [EMU-SOC]. On the chip this register reports the cause of a fault [BSP-IRQ]. The code that writes it is therefore compiled only with the Cargo feature `emulator-log`, which is off by default. The images `vave-firmware-emulator`, `vave-dsp-check`, `vave-prototype`, and `vave-drawing-cost` turn it on, and `vave-firmware` does not. Logging over USB MIDI also worked in the trial and is the route for a real unit, but it needs an emulated USB connection.

The command `ram-reader` of the runner boots no image. It calls the RAM reader of `tools/ram-reader/`, the program that answers the command `FD61` in download mode, as the ROM does according to Section 10 of the specification of M-Bootloader [MBOOT-SPEC]. The runner supplies the three parameter words, the send function, and command blocks with the layout that M-Flasher uses [MF-USB]. Any access outside the memory that the program may use is a failure. `check-device-ram-reader` also disassembles the program and follows every path through it, because the runner sees only the paths that its commands take. These checks cannot show that the ROM of a unit keeps to that specification.

The commands `ram-timing`, `ram-timing-executed`, `ram-timing-report`, `ram-timing-estimate`, and `ram-timing-arguments` serve the timing program in the same way (Sections 7 to 9 of `docs/design/ram-timing.md`).

## 6. Sound Check and Silence Check

The checks `sound` and `silence` run a script on a firmware image: they press keys, turn a knob, set MASTER, ask for the status, and judge the picture, the lights, and the sound of each step. Section 8 of `docs/design/instrument.md` names what they check.

The image must be silent before the first key is pressed. This includes the muted start that HW-8 in `docs/rust-coding-standards.md` requires. It has two parts, in this order:

1. The two DMA buffers of `fm1`. At the pinned revision, `fm1` fills both with zeros and drives the data line of the converter low before it starts the output. It raises the line only once the output sends silence [BSP-AUDIO].
2. The first block that `vave-firmware` hands over, which is silent too.

`check-device-sound` checks two images. `check-device-scenes` checks the time that the scenes need in the second one (Section 8.2 of `docs/design/instrument.md`). `vave-firmware-emulator` must also log the line that names its start. `vave-firmware` must log nothing, and its bytes must not contain the address of the log register. The search skips the recovery core, which is the same in every image and uses this register and two beside it.

`check-device-silence` checks `vave-firmware-test` with the same script. The image must obey it, play only silent frames, and log nothing. Its bytes must not contain the address of the log register.

`check-device-self-test` runs the checks on images that they must reject, such as a truncated one, one with another start-up of the display, and each build in place of the other.

## 7. DSP Comparison

The host and the target run the same kernels with the same inputs, and every result must match bit for bit. The check allows no tolerance, because a small tolerance would also accept a small code generation error. The trial showed that none is needed.

| Kernel | Covers |
| --- | --- |
| Ramp of `vave-dsp` | Existing project code, with a ramp of 65,535 steps |
| Biquad filter, 3 settings | Feedback in `f32` |
| `sine` of `vave-dsp` | Phase arithmetic and an `f32` polynomial |
| `exp2` of `vave-dsp` | Exponent arithmetic, an `f32` polynomial, and special values as inputs |
| Track of `vave-mod` | All modulators, curves, note values, and macros, with connections, lanes, and a jump in the song, over 300 control ticks |
| Song of `vave-seq` | 3,000 random edits, 1,600 calls of the history that edit, end steps, undo, and redo, tuned notes, and 400 blocks of the clock and of every lane, with changes of tempo. Then 200 random splits of notes, and the events and the status of 600 blocks with random clips, scenes, commands, launches that are taken back, and live notes, of 96 blocks with a full song, and of 2 x 48 blocks in which the tempo and the lanes change. Songs with repeats on almost every pulse follow (Section 12 of `docs/design/sequencer.md`). |
| Project of `vave-project` | A project with full lists that is encoded, loaded, and encoded again, 20 copies with a wrong bit, and 80 with a wrong byte and corrected checksums |
| Project store of `vave-project` | A usual project and the largest one, each saved, checked, and loaded with a flash in RAM. Saves, deletions, and loads with a failing flash and damaged copies. |
| `tan` and `log2` of `vave-dsp` | Division, conversions through the bits of an `f32`, and special values |
| Empty kernel | The noise and the silence that every component gets as input |
| Each component of the sound engine | Blocks at full scale, of subnormal numbers, and of silence. The reverb runs for 100 blocks and gives one digest for each, because its moving diffusers reach the output late. Section 3.4 of `docs/design/benchmark.md` says how one joins. |
| Full load of the benchmark, the share of each core, and the modulation cases | A digest of each block, and a word after each stage of it |
| Saturating integer arithmetic | 16-bit and 32-bit edge cases |
| 64-bit integer arithmetic | Multiply, divide, shift, and multiply-accumulate among 16-bit and 32-bit loads |
| `f32` on raw bit patterns | Arithmetic, conversions, and software `f64` |
| Decay through subnormals | Results near zero |
| NaN results, and minimum and maximum of zeros | Special values |

There are two exceptions to the raw comparison:

- The kernels emit every NaN as the fixed pattern `0x7FC00000` on both sides, because the target returns `0x7F800001` where the host returns other patterns. A NaN on one side only is still a difference.
- The NaN kernel drops the sign of the minimum and the maximum of a positive and a negative zero, because Rust leaves that sign unspecified.

A test of the runner flips one bit in a result of each kernel in turn and passes only if the comparison rejects each one.

`check-device-dsp` is a quick check, because no other quick check compares the results of the device compiler with those of the host. In CI, its build takes 22 s and the comparison 4 s (`scripts/ci-times.txt`). Until 2026-12-31 it ran only in the complete set, so a change was merged with which `vave-dsp-check` refused every project that it had stored, while all tests on the host passed.

The chip can get a multiply with a 64-bit result wrong (Section 9 of `docs/research/hardware.md`), and the emulator cannot show that. `check-device-dsp` therefore also rejects the image if a function multiplies or divides 64-bit numbers. The functions of the compiler and the kernel for 64-bit arithmetic are exceptions. The check sees only code that a kernel uses.

`check-device-wide-math` reads the release build and the test build in the same way. Before 2026-12-29, no recipe did, and the release build of commit `7d7a40aad` ran on the unit with seven such multiplies. All were inlined, and none was in the code of the sound engine:

| Function | Source of the multiply | Loads beside it |
| --- | --- | --- |
| `Canvas::border`, twice, and `Canvas::rounded` | A division by 6 | 32 bits, from the stack |
| `Canvas::stripes` | `saturating_mul` | Two of 16 bits, right after it |
| `Canvas::sprite`, twice in `content` | `skip` on `chunks_exact` | 32 bits, from the stack |
| `create_app` | The parser of `core` for a `u32` | 8 bits, three instructions before it, once at each start |

`stripes` had the form that crashed in the tests of felucca-bsp. The fault can leave a register one bit off (Section 9 of `docs/research/hardware.md`). The source does not say which register, so a multiply with an unused result may do harm too (inferred). No fault on the unit has been traced to these seven. New code has to avoid `checked_mul`, `saturating_mul`, a division by a constant that is no power of 2, and `skip` on `chunks_exact`, or limit the operands first.

The check makes one more exception, for the loops `instructions::whole` and `mixed::wide_sum` of `vave_kernels::probe`. They time this multiply. Only the test build holds them, runs them on request, and uses none of their results. `vave-prototype` and `vave-drawing-cost` still hold such multiplies and are not checked, because they never leave the emulator.

The check does not see the recovery core, whose bytes lie in both images without symbols. The core has two such multiplies, both in `tick` and from `saturating_mul(1000)` in `crates/vave-recovery/src/parameters.rs`. A load of 16 bits stands before the first one. They stay until the rename of the project (OD-53), which changes the core anyway, so that the core hash changes only once.

The fix is to limit the seconds before a plain multiplication (proposal): `if seconds > u32::MAX / 1000 { u32::MAX } else { seconds * 1000 }`, in one function for both places. In a trial on 2026-12-29, the core then held no such multiply, took 3,312 bytes in place of 3,332, and passed the host tests of `vave-recovery`. The change also has to build the core so that `check-device-wide-math` can read it as a file of its own.

`check-device-panic-calls` counts the calls in the release build that end in a panic, and fails when there are more than the limit in the `justfile`. Each one is a check that the compiler could not leave out, although nothing can go wrong there. A change that needs one more has to show the compiler its range instead (TYPE-10 of `docs/rust-coding-standards.md`), and a change that removes some lowers the limit. It takes 2 seconds after the build, and no other check finds such code. It does not see a `get` that returns a fallback, which takes room too, and it does not see the recovery core. The check prints the present number. On 2026-12-31, a build in which no such check and no fallback of a `get` was left was about 8 KiB smaller, which is the most that can be gained (measured with the sections of both images).

## 8. Recipes and CI

`just check` runs on the host. `just check-device` needs the device toolchain and holds these checks:

- The Clippy, rustdoc, `check-feature-docs`, and tests of the runner.
- The builds of the images, and the checks of Sections 6 and 7.
- Those of Section 11 of `docs/design/recovery-core.md`, Section 5 of `docs/design/clock-and-status.md`, Section 4 of `docs/design/interface-code.md`, and Section 4 of `docs/design/flash-gate.md`, with their self-tests.
- The comparison of the images from two directories (Section 3.4), the stacks, and the time to draw (Section 5).

`just check-long` holds the slow checks whose faults can wait for the run on `main`. Among them are the tests of the RAM reader and of the timing program, the measurements in the test build, and the long tests of the host.

`just check-daily` holds the long versions of checks that the groups above do in a shorter form. A late block or a slow drawing that only they find is noticed up to a day after the merge:

- Every scene in every setup, where the group `device` plays only the slowest scene of the most expensive setup, with turning knobs on one page in place of all of them.
- Every scene and sound in the check of the time to draw, where that group draws the slowest scene.
- 23 wrong names for the code in RAM, where `just check-build-tests` tries 5.

It also holds three checks that find little: the report of the coverage, which has no limit that could fail, the release build with the log of the emulator, which nobody flashes, and the build `vave-firmware-load`, which `just check-device-load` builds, packs, and runs in about 3 minutes.

CI has two stages. `scripts/ci_plan.py` divides the checks into groups:

| Stage | Group | Contents | When |
| --- | --- | --- | --- |
| Quick | `quick` | `just check-code`, and `just check-device-builds`, which builds both images for the unit, checks them without the emulator, and runs Clippy on the runner, and `just check-device-short`, which holds the checks of the kernels and of the image of the interface, and the self-test of the recovery hashes | Every push that changes code |
| Complete | `device` | `just check-device-images`, which plays the images in the emulator for minutes | Each push to `main`, and a branch that changed more than harmless files since it left `main` |
| Complete | `recovery` | The packages with the recovery scenarios, and one scenario for each recovery function on images that must fail | As above |
| Complete | `self-tests` | `just check-self-tests` | As above |
| Complete | `scripts` | `just check-script-tests`, the self-tests of the flash gate, of `just merge`, and of the queue in Section 8.2 | As above, if more than `crates/`, `assets/`, and `tools/emulator-page/` has changed since the last run. The job hides these directories, so a test that reads them fails |
| Complete | `builds` | `just check-build-tests`, the self-tests of the scripts that build and record an image, and the check that a build gives the same image in every directory | As above, if more than the sources of the crates without access to hardware and of the runner, `assets/`, and `tools/emulator-page/` has changed since the last run |
| Complete | `store` | `just check-store`, the searches of the project store with 1 and 2 projects, and its long tests with faults of the flash | As above, if more than the sources of the other crates and of the tools and `assets/` has changed since the last run |
| Complete | `long` | `just check-long` | As above |
| Complete | `daily` | `just check-daily` | Once a day, at 03:17 UTC, if `main` has changed since the last such run in more than documents, and in a run that a person starts |

The two steps `just check-documents` and `just check-advisories` run for every push, in the job `documents`.

A branch is merged after the quick stage, and the complete set follows on `main`. A file is harmless if a change to it can neither damage the unit nor lose a project. `HARMLESS` in `scripts/ci_plan.py` lists them:

- The documents, the map of the interface, `assets/`, and `tools/emulator-page/`.
- The sources of the portable crates for sound and screen, apart from the two files of `vave-demo` that save and open projects, and the programs of `vave-firmware` that run only in the emulator.
- The `justfile`, the workflows, the configuration of the check tools, and the scripts that only check, test, or draw something.
- The tests of the emulator runner, and its parts for sound, screens, and times.

Every other file needs the complete set before the merge. Among these are the recovery core, the firmware, the linker scripts, the lists of the code in RAM, the project store, the manifests, and the scripts and parts of the runner with which the flash gate checks an image. A new crate, script, or part of the runner counts as one of them until somebody adds it to the list.

On `main`, one complete set runs and at most one waits. A newer push replaces the waiting one. GitHub runs 20 jobs of the free plan at the same time [GH-LIMITS]. The complete set of a push to `main` runs at most 8 jobs at once, and that of a branch or of the daily run at most 8, or 6 if another complete set runs or waits at that moment, or 2 if there are more of them. Beside `main` and one branch that starts after it, 6 places are therefore free for quick stages, which take 3 each. Each further branch with a complete set takes 2 of these. GitHub starts jobs in the order in which they become ready, so the few jobs of the branches also keep the line before `main` short.

A complete set of a push to `main` that has started is never cancelled by a later push. However often somebody merges, one set after the other therefore reaches its end. `just merge` cancels the unfinished runs of the branch that it has merged.

`just ci-shard plan` prints the jobs and their checks. The plan follows from `scripts/ci-times.txt`, which holds the measured seconds and processors of each check and each build. `just ci-times RUN` writes this file from the logs of a run. A check without a time counts as 120 s on all processors. The plan puts checks that use the same image into one job, and takes one more job as long as a group misses its target time. Each job builds what its checks need, one after the other. A check starts as soon as its own images are built, beside the other checks and builds. If a build fails, the checks that need it do not run, and the job fails. Its summary lists the time of each check, with a mark at those above 3 minutes.

Each recovery scenario runs once for each distinct image that it boots, on the application in the package, because these bytes reach the unit. The raw image differs from them only in the gaps between sections, which `scripts/check-package` proves for each package (Section 4.3 of `docs/design/flash-gate.md`), so no scenario has to run on it. The owner decided on 2026-12-30 that the package checks do not repeat the scenarios on the raw image (OD-231). One case still boots a raw image. The scenario that boots both builds runs in both package checks, each time with the other build as a raw image. `just check-device-recovery` runs all of them on both raw images, as a shortcut without a package while someone changes the recovery core.

The runner knows for each scenario whether it boots the release build, the test build, or both, and the scenario fails if it boots anything else. The check `recovery-release` runs those that boot the release build, and `recovery-test` those that boot the test build, so together they leave none out. A test of the runner counts them. The flash gate and `just check-device-recovery` run no selection of their own. `just flash-approved` can leave the scenarios out as a whole, when a stamp of `just flash-check` stands for them (Section 5.2 of `docs/design/flash-gate.md`).

All scenarios together need about 9 minutes of processor time, and the longest one about 30 seconds (measured by this project on 2026-12-31, on a busy development computer). Section 11.1 of `docs/design/recovery-core.md` says how the runner saves time. A new scenario asks for the full speed or for a long wait only where it needs one.

The self-test plants one fault at a time in the test build and runs one scenario for each recovery function and each way into download mode, with the check `recovery-functions`. It does not repeat all scenarios, because the others would find the same faults again. Its images have these faults:

| Image | Fault |
| --- | --- |
| `watchdog` | The core feeds the watchdog although a path has stopped |
| `audio-reports` | The core feeds the watchdog on after the audio path has stopped, but only while blocks are in time |
| `start` | The image hangs after its first answer to the host |
| `failed-starts` | The limit of failed starts is out of reach |
| `message` | The core does not know the message for download mode |
| `rec-key` | The core does not see REC |
| `hold` | The hold of CPU1 sets no bit |
| `hold-wait` | The core does not wait after the hold |
| `clock` | The image runs on after a clock switch that failed |
| `request` | The core asks the ROM for something else |
| `reset-stack` | The core runs on the last bytes of a stack before its reset |

`scripts/fixtures/recovery-failures/` holds the scenarios that have to fail for each image, with their reasons, and any other result fails the test. One scenario of the selection needs no recovery function, so it shows that the image still starts. A changed scenario of the selection can need another line there. `just recovery-failures` prints the lists from a run. It writes no file, because a person has to compare them and to decide whether each difference is right.

The test that counts the scenarios of each build runs them on an image that does nothing, and each one has to fail for a reason that the test names. Two thirds of them fail because the host finds no USB device. For this test only, the host looks for 500 ms of the emulated time and not for 1,000 ms (OD-231). The slowest of the two builds connects after 371 ms in the slowest scenario (measured in the emulator on 2026-12-30), so the limit is 1.35 times as long (calculated). It is emulated time, so a busy computer cannot change the result. The checks of real builds keep the limit of 1,000 ms.

`just check-ci-jobs`, which is part of `just check`, fails in these cases:

- `just check` or `just check-device` runs a check that no group holds, or two groups hold the same check.
- A recipe has the name of a check or of a self-test, and no group holds it. The script lists the few exceptions.
- An image that `scripts/device-package` packs has no recovery scenarios in a group. The group takes the images from the script that runs the scenarios.
- A file on the dependency list of the recovery core is harmless.
- The workflow does not decide, run, or report with exactly the expected lines, or the last job does not wait for every other one.

Each job of a stage removes the documents from the working tree (Section 8.1), and installs the device toolchain if one of its checks needs it. It restores the archives from a cache whose key is derived from the pin file, and `just toolchain-install` checks each one against its committed hash before it unpacks it.

The cache holds only the archives. A cached copy of the unpacked toolchain would be used without a check against the hashes.

The other jobs do not depend on the device toolchain, so a fault in a community release cannot block them. The compiler needs glibc 2.39 or later, and Ubuntu 24.04 has exactly 2.39. Section 2.4 of `docs/research/rust-toolchain.md` reports a run of the job on GitHub Actions.

### 8.1. Checks That CI Leaves Out

The first job of the workflow, `scope`, compares a branch with the commit at which it left `main`. If it changed only harmless files, the complete set does not run. For every other group, the job looks for a run that counts for the commit, and leaves the group out if there is one. All groups that are left run, also when GitHub does not answer. `scripts/ci-scope` holds the rules, and `just ci-scope-self-test` tests them with a program in place of `gh`.

A run counts for a group when all of these conditions hold:

- A push to this repository, the daily schedule, or a person started it, and it is less than 7 days old. Some check tools and the stable Rust release are not pinned, so an older result says less.
- Every job of the group ran in it and succeeded. Its other groups may have failed.
- It has ended. On `main`, another run on `main` that has not ended counts too, as long as no job of the group has failed. The job `result` then waits for its end and fails if a job of the group fails.
- Its commit differs from the new one only in documents. On a branch, the groups of the complete set also allow other harmless files. On `main` they do not.
- For the groups `scripts`, `builds`, and `store`, the table in Section 8 names more files that may differ, because the checks of these groups do not test them. `UNRELATED` in `scripts/ci_plan.py` lists their paths, and any other file, such as a new crate, tool, or script, starts the group. The job of `scripts` hides the files that it allows. A change of a file that `builds` or `store` allows could still break one of their checks, because both compile such files. The daily run therefore allows only documents for all three.

Each comparison is with a commit for which the group ran, so several pushes cannot add up to a change that no run has seen. The search reads the newest 100 runs, those of the same files, of the same branch, and of `main` first. It ends after the files of 8 runs, after the jobs of 25, or after a minute, because every push waits for it. For the groups `scripts`, `builds`, and `store`, it then looks for the last run on `main` that holds the group, up to 50 runs back.

Documents are `AGENTS.md`, `CLAUDE.md`, and the Markdown files under `docs/`. Any other Markdown file, a link, or an executable file is no document. Every job of a stage removes the documents first, so a check that reads one fails there. Such a check belongs into `just check-documents`.

Before a commit is written to the unit, `builds` and `store` need a run with exactly its code. The table of the job `result` says for each of them that it ran for this commit, that the other run has the same code, or that other code has changed since. In the last case, it also prints the call of `just ci-run` that is needed. A change of the version number changes the manifest, so both groups run for it without that.

`just ci-run COMMIT` starts every check for a commit of `main`, or only the groups named after it, and prints the address of the run. It uses a branch that it deletes as soon as the run exists, because `main` can move on meanwhile.

A person can start a run for the head of a branch with `gh workflow run ci.yml --ref BRANCH`, and it then does every check. With `-f groups=self-tests`, or with several names, it does only these groups. That tries a changed check before the merge, where the quick stage does not run it.

The job `result` fails if a job failed or was skipped without that decision. Its summary and its log say for each group whether it ran, or from which commit and run it counts. If a newer push replaced the complete set of a commit on `main`, the summary says so, and that set counts for no commit, also not for one whose run waited for it.

### 8.2. Queue of the Emulator Runs

A check in the emulator starts up to one thread for each processor, and several worktrees can run checks at the same time. Outside CI, `scripts/emulator-runner` therefore starts each check, and the tests of the runner, through `scripts/emulator-queue`. In CI, where the variable `CI` is set, a job has the computer for itself, and there is no queue.

Each processor is one place, except the last quarter, which stays free for builds. A run takes one place for each of its threads. The table `THREADS` in `scripts/emulator-queue` holds the numbers, and the checks that start no emulator do not wait. A run may use only the processors of its places, which also limits the threads of the recovery scenarios and of the tests.

- The runs start in the order in which they came, with one exception. While the first run waits for more places than are free, a run of one place may take one of them. If enough places for the first run are free, nobody else takes them.
- At most three runs overtake the same waiting run, so none waits forever because of them. Nobody overtakes a flash or a run of one place.
- A run that `taskset` started on a few processors waits only for these. Later runs pass it on all other places.
- `recovery-release` takes two places, because it has few scenarios.
- The runs of a flash check and of a flash go before all others that wait, and they may also use the processors for builds. The script recognizes them by the path of the copy that the flash gate works on. They do not stop a run that has started.
- Only a steady row of flashes could keep another run waiting forever.
- A file of a run without a record, for example after a full disk, stops nobody. The other runs name it once and leave that run out.
- A run that has to wait says so once, with its position in the queue and what runs now. The checks measure time in the emulator, so waiting does not count towards their limits.
- A build of the runner takes no place.
- The builds and tests for the host, which `scripts/host-cargo` starts, wait in a line of their own and start in their order. Each one waits until the last quarter of the processors is free. It takes every other free place too, unless a run of the emulator waits. While a flash waits, none starts. Most of them end after a few minutes and delay the emulator only briefly.
- A build of a device image, outside a flash, waits in the same line and takes two places, because the compiler links an image with one thread. If no run of the emulator waits, it takes the last quarter only after the other places, because these processors are often the slowest. On the development computer, they reach 3.5 GHz and the others at least 4.6 GHz (read by this project on 2026-12-31). A build that waits for another one in its worktree holds no place.
- A check runs on the files as they were when it began to wait. Before that, `scripts/emulator-queue` copies the runner and the images into `target/emulator-runner/pinned/`, into a directory with the SHA-256 of their contents as its name. The output of the check shows this path. A later run deletes the copies that no run uses, and nothing else. It writes a copy again if its contents have changed. The script refuses a directory that is not empty and holds no file `guard`, because it is no such store.
- The tests of the runner are not copied. Cargo builds them again at their start if the source has changed, so their result holds for the source at that time.

Each place is a file that a process locks with `flock`, and so is the ticket of each waiting run. The kernel releases both when the process ends, also after `kill -9`. The run keeps the locks of its places across `exec`, so the emulator holds them itself. The test processes of the runner inherit them, because they are the emulator runs, so a place stays taken until the last one of them has ended.

The files lie in `vave-emulator-queue` in `$XDG_RUNTIME_DIR`, in `/run/user/`, or, without both, in a directory under `/tmp` that only the user can enter. Nothing deletes them. `just emulator-queue` shows what runs and what waits.

### 8.3. Checks That Have Passed

Outside CI, `scripts/once` remembers for 7 days that a check has passed, and what it wrote. If somebody starts the check again for the same input, the script repeats the standard output and the end of the messages, and names the directory in `target/passed/` that holds all of them. It never remembers a failure. A flash works in a copy of the commit, and the script always runs the command there, so each check of a flash runs as before. Only the stamp of Section 5.2 of `docs/design/flash-gate.md` can stand for the emulator scenarios.

| Input | Checks | What it holds |
| --- | --- | --- |
| The arguments | The checks of the emulator runner that write no file | The runner and each image, by their contents |
| The tree | The Cargo commands of `scripts/host-cargo`, the tests of the runner, `just check-device-same-image`, and the self-tests that take more than about 10 s | Every file that git tracks or does not ignore, apart from the documents, the compiler, Cargo with its subcommands, and the configuration files of Cargo outside the checkout |

The key also holds the command and the variables of Cargo, the compiler, and the emulator. A result does not count if its input changed during the run, or if the script could not write all of the output. `just once-self-test` tests these rules.

## 9. What the Checks Cannot Show

- Arithmetic on the chip. The emulator computes `f32` with the floating-point unit of the host. A match shows that the compiler generated correct code, and does not show that the chip computes the same result.
- The 64-bit multiply fault (Section 9 of `docs/research/hardware.md`). The compiler emits the instruction pattern, also at `opt-level = "s"` (Section 2.4 of `docs/research/rust-toolchain.md`), and no emulator reproduces the fault. `vave-firmware` contains no 64-bit multiply outside the recovery core, which `check-device-wide-math` checks. The core has two, which this check does not see (Section 7). Device code avoids 64-bit multiplies in audio paths until M4 has measured them. Audio code that needs one can put it in a function of its own that is never inlined. felucca-bsp reports that this form ran for 8 minutes at 360 MHz without a fault. The decoder that it tested then took 7.8 ms per frame instead of 5.1 ms, which is about 53% more time (calculated). The source calls this about 50% of the speed [BSP-CPU].
- Stack use that no scenario reaches. The checks of Section 5 see only the paths that an image takes in the emulator, and only the interrupts that come there. Outside `just device-cost`, they can also miss a frame that no code writes to. `just check-device-stack-depth` closes both gaps for the release build and the test build, and not for `vave-dsp-check` or for code on CPU1.
- A muted start on the unit. The evidence for it is the source of `fm1` and the recording from the emulator (Section 6).
- Speed. `just device-cost` gives an estimate from the costs that other projects and this one measured for single instructions, and only the unit shows the true cost.
- The clock. SAFE-13 of `docs/design/device-access.md` requires 320 MHz in firmware that is flashed. No call in fm1-rust that sets the CPU clock was found, so `vave-firmware` has code of its own for it, which `docs/design/clock-and-status.md` specifies. `vave-dsp-check` leaves the clock alone. The emulator runs at a fixed rate whatever the clock registers say, so its checks can show the register writes but not the clock of the chip.
- Parts that no image uses: flash storage, the screen, and the controls apart from REC. The firmware scans the controls, but only for the battery count.
- What Section 11.4 of `docs/design/recovery-core.md` lists for the recovery core and USB.

A build that passes `check-device` therefore meets none of the conditions for flashing in Section 5 of `docs/design/device-access.md`.

## 10. Open Questions

1. How often does the open verifier crash occur in CI? It occurred neither in the CI run nor in the trial that Section 2.4 of `docs/research/rust-toolchain.md` reports.

## 11. Security Considerations

The device toolchain runs third-party code on development computers and in CI. The threats are a malicious or replaced release, and a compiler that produces wrong code. A compromised host or GitHub account is out of scope.

- The compiler, the LLVM fork, fm1-rust, and the emulator are young projects with few maintainers. Nobody here has audited them.
- A committed hash proves only that a download is unchanged since it was pinned. It does not prove that the release was honest or correct at that time.
- The hashes are checked when an archive is unpacked. Nothing checks the unpacked compiler, standard library, LLVM tools, Cargo, and packager in `.toolchain/` again after that. The flash gate compares the files of the crates with the pinned ones (Section 5.1 of `docs/design/flash-gate.md`).
- Build scripts and procedural macros run with the rights of the user. This project has read the build scripts of `fm1`, `fm1-audio`, `fm1-assets`, `wl82-hal`, `wl82-pac`, `rticx-pi32v2`, `fm1-core`, and `fm1-emu`, and the shell scripts of fm1-rust. Apart from one CI script of fm1-rust that downloads felucca-bsp, which this project does not run, they run only the pinned compiler tools, Cargo, and git. The build scripts of third-party crates and of `compiler_builtins`, and the dependencies of the packager, were not read.
- The build has no sandbox. A malicious build script can read what the user can read.
- The checkout of `fm1-sid` contains a third-party `.fwsc` package (Section 1). No tool stops M-Flasher from installing it. Section 6.1 of `docs/design/device-access.md` requires the owner's approval for any third-party package.
- `vave-firmware` links the unsafe code of `fm1` and has unsafe code of its own, for the write to the log register and for the glue of the recovery core (Section 14 of `docs/design/recovery-core.md`). `vave-kernels` is portable and holds none (OD-22).
- The firmware reads messages from the USB host (Section 14 of `docs/design/recovery-core.md`). In the emulator, the runner is that host. The runner boots only images that this repository builds. Its parser of packages treats the file as untrusted.

The remaining risk is a malicious pinned release or an unread build script. This design proposes to accept it, because upstream Rust does not support the chip. Reviewing each change of a pin limits when new code enters.

## 12. Operational Considerations

The Cargo features are `emulator-log`, `emulator-prototype`, `load-report`, `recovery-test`, `store`, `store-read`, and `store-sector` of `vave-firmware`, and `load-report` and `measurement` of `vave-app`. `recovery-test` turns on `measurement`, and `load-report` of `vave-app` is turned on by `measurement` and by the feature of the same name. All are off by default. Section 10 of `docs/design/recovery-core.md` describes `recovery-test`. The images build for `pi32v2-none`. `vave-kernels` also builds for the host, and so does `vave-firmware`, but only so that the host checks can compile it. The toolchain needs x86-64 Linux with glibc 2.39 or later, and a C linker for build scripts. The runner needs the host's stable Rust, and its checks need `cargo-nextest` and `cargo-deny`.

| Failure | Recovery |
| --- | --- |
| The toolchain is missing, or the pin file or either `Cargo.lock` has changed | Run `just toolchain-install` |
| A download stalls or fails | Run `just toolchain-install` again. It keeps the archives that are complete. |
| A manifest and its `Cargo.lock` disagree | Update the `Cargo.lock`, and run `just toolchain-install` |
| A checksum differs | Stop. Find out why the file changed before anyone edits the pin. |
| The verifier crashes | Report the failed build and compare it with the known upstream issue. A person or agent may start the build again and says so. |
| The runner reports a timeout or a CPU fault | Read the captured log. The build has failed. |
| The DSP comparison differs | Treat it as a compiler fault or a target-dependent kernel until the cause is known. Do not add a tolerance. |

## 13. References

All pages were read on 2026-12-22.

- [BSP-ASSETS] fm1-rust, `fm1-assets/README.md` and `fm1-assets/fm1-assets.ld`, at d498a7d, read on 2026-12-29, <https://github.com/fm1-rust/fm1-rust>.
- [BSP-AUDIO] fm1-rust, `fm1/src/audio.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [BSP-COPY] fm1-rust, `fm1/src/usb_midi/copied.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [BSP-CPU] felucca-bsp, `docs/CPU.md`, main, <https://github.com/hugelton/felucca-bsp>.
- [BSP-IRQ] felucca-bsp, `chip/fm1_irq.h`, main, <https://github.com/hugelton/felucca-bsp>.
- [BSP-LD] fm1-rust, `fm1/runtime/fm1.ld`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [CLI-RUN] fm1-rust, `fm1-cli/src/package.rs`, at d498a7d, read on 2026-12-29, <https://github.com/fm1-rust/fm1-rust>.
- [EMU-SOC] fm1-emu, `crates/fm1-soc/src/lib.rs`, at c782d1e, <https://github.com/joakimeriksson/fm1-emu>.
- [FLASHER-32] M-Flasher 0.13.0 with the 32-bit fixes, at 428481d, read on 2026-12-29, <https://github.com/g-whiz/m-flasher>.
- [GH-LIMITS] GitHub, "Actions limits", read on 2026-12-30, <https://docs.github.com/en/actions/reference/limits>.
- [MBOOT-SPEC] M-Bootloader, `docs/SPEC.md`, main, <https://github.com/jvitkauskas/m-bootloader>.
- [MF-USB] M-Flasher 0.13.0 with the 32-bit fixes, `src/usb.rs` and `src/jl.rs`, <https://github.com/g-whiz/m-flasher>.

`docs/research/rust-toolchain.md` lists the sources on the compiler, fm1-rust, and the emulator.
