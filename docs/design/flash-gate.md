# Flash Gate

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-22 |
| Applies to | The programs that package a build, check it, write it to the unit, and talk to the unit |

## Abstract

The flash gate turns a linked build into a package, checks that package, and writes it to the unit. The emulator checks run on the development computer. The Raspberry Pi 2 checks its own state, compares the hash of the package, and runs M-Flasher. This document specifies the programs, the attestation file, the settings outside the repository, the bootstrap mode, the host tool for messages, and the tests that need no unit.

## 1. Introduction

Everything in this document is a proposal, except where it cites an owner decision. `docs/design/device-access.md` holds the requirements: Section 5 the conditions, Section 6 the permissions, Section 8 the checks, and Section 9 the recovery functions. This document says how programs are to meet them. Of the new programs and recipes of Section 3, only `crates/vave-unit` exists.

One run builds, checks, and writes. It reuses nothing from an earlier run except a recent battery count, so a stale result cannot let a package through.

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
| `scripts/flash-gate` | Shell | Development computer | Runs the checks in order, copies the files to the Raspberry Pi 2, and starts the write |
| `scripts/flash-confirm` | Shell | Development computer | Asks the owner at the keyboard (Section 7) |
| `scripts/flash-unit` | Shell | Raspberry Pi 2 | Checks that computer and runs M-Flasher (Section 8) |
| New check `package` of `tools/vave-emulator-runner` | Rust | Development computer | Parses the package and extracts the application |
| `crates/vave-unit` | Rust | Raspberry Pi 2 | Sends messages, and decodes answers and records (Section 9) |
| `tools/ram-reader/` | Assembly | The unit, from RAM | Answers reads of the records (Section 10) |

The new recipes are `flash-check IMAGE`, which contacts neither the Raspberry Pi 2 nor the unit, `flash IMAGE`, `flash-bootstrap`, `flash-repeat`, `flash-attest`, and `unit COMMAND`. `IMAGE` is `vave-firmware-test` or `vave-firmware`. The gate refuses every other image, because the emulator log writes to a register that reports faults on the chip.

## 4. Package

### 4.1. Making It

The packager is `fm1-cli` of fm1-rust, at the revision that pins `fm1`. Its source is in the git checkout of the device toolchain, but its dependencies are not. `toolchain-install` is therefore to build it too, with `--locked`, and with `--no-default-features` to leave out its USB commands. The only input is the linked file `target/device/IMAGE.elf`. The packager writes a `.bin` and a `.fwsc` beside its input and would replace the raw image, so the script first copies the file to a directory of its own. The program is called `fm1`, and this is the planned command:

```sh
fm1 package /tmp/package/vave-firmware-test.elf --app-only --product-id FM-1_901
```

M-Flasher installs a package only if the identity names the connected model before the underscore [MF-OPS]. `FM-1_901` is the default of the packager. With `--app-only`, the packager refuses an application that reaches beyond physical `0x93000` and a file with separate assets [CLI-RUN]. A later build with samples needs another option and a change to this section.

### 4.2. Content

The package holds a header with the identity, and one entry, `flash.bin`. It has no resource, no `VM` or `USR` record, and no signature. In `flash.bin`, `0x00000..0x04000` holds only `FF` in place of the boot area. The records `app_area_head` and `app.bin` start at `0x04000`, and the application starts at `0x04120`. Both are scrambled with the chip key `0x980F`, and the end is filled to a whole sector [CLI-FWSC].

M-Flasher takes only the part from `0x04000` to the end of `flash.bin`, and writes the sectors that differ. This command never writes the boot area. Before the first write it saves a backup [MF-OPS]. No vendor code is in the package. The program `fm1` itself embeds the first 16 KiB of stock V15, which it uses only with `--firmware-hub` [CLI-HUB]. The gate never passes that option. The program stays in `.toolchain/` and the package in `target/`, which git ignores, and `.gitignore` also gets the entry `*.fwsc`.

### 4.3. Unpacking and Running It

The runner gets the check `package PACKAGE OUTPUT`. Its parser shares no code with `fm1-cli`, because an error in the packager would otherwise pass its own check. The parser of fm1-emu does not fit, because it needs a boot area [EMU-FWSC]. The check accepts only the shape of Section 4.2. It refuses a second entry, a further record, a wrong CRC, a boot area with another byte than `FF`, and an image that ends beyond `0xDC000` or inside a sector. It prints the written range and extracts the application.

The gate also extracts the bytes of the linked file with `llvm-objcopy --gap-fill=0xff` and compares them with the application. The pinned `llvm-objcopy` supports `--gap-fill` for ELF input and binary output. If the bytes are equal, the checks that read the linked file hold for the package too. Every emulator check then runs on the extracted application, with all recovery and clock scenarios. These need a release build and a test build. The one that is not packaged takes part as a raw image, so no second package exists that someone could flash by mistake.

## 5. Checks

The rows are those of Section 8.1 of `docs/design/device-access.md`, in the same order. "Dev" is the development computer, and "Pi" is the Raspberry Pi 2. Each message follows `refused: `, and the program then exits with status 1. A program that is missing or that fails for another reason also refuses.

| Check | Where, and which program | Message |
| --- | --- | --- |
| Two backups | Pi, `flash-unit` hashes both files. `flash-gate` passes the attested values. | `backup N does not match the attestation` |
| M-Bootloader and REC | Dev, `flash-gate` | `the attestation names no M-Bootloader test` |
| Emulator tests | Dev, runner: `tone`, `silence`, and `recovery` | `the emulator check NAME failed` |
| Recovery functions | Dev, runner: `recovery` | `the emulator check recovery failed` |
| Proven recovery core | Dev, `recovery-hashes` and `flash-gate`, not in bootstrap mode | `the core hash is not attested`, `the dependency hash is not attested`, or `no date for FUNCTION` |
| Parameters | Dev, runner: `recovery-block` | `the parameters are not those of this build` |
| Clean commit and toolchain | Dev, `flash-gate` with git and `device-toolchain.bash` | `the worktree has changes`, or `the pinned toolchain is not installed` |
| Application area | Dev, runner: `package`. Pi, `flash-unit` with the plan. | `the package writes outside 0x04000..0xDC000` |
| Only the store is written | Dev, runner: `recovery` compares the flash after each scenario | `the image wrote to flash` |
| Flash routine | Dev, `check-flash-code` | `the image holds flash code` |
| 320 MHz | Dev, runner: `recovery` and `recovery-block`, and `check-clock-code` | `the clock check failed` |
| Silent test build | Dev, runner: `silence` | `the analogue output is not silent` |
| Audible build | Dev, runner: `tone`, then `flash-confirm` | `an audible build needs the owner at a terminal` |
| Battery | Pi, `vave-unit status`, or the owner's answer from `flash-confirm` | `no battery count of at least 565 in the last 10 minutes` |
| Conditions of the Raspberry Pi 2 | Pi, `flash-unit` | `undervoltage since the 5 V was switched off`, `undervoltage now`, `the 5 V is still on`, or `not in tmux with a terminal` |
| REC before a release build | Dev, `flash-gate` | `no date for the REC trigger` |
| One unit | Pi, `flash-unit` with `lsusb` and `m-flasher find` | `found N units in download mode, expected 1` |
| Same package | Pi, `flash-unit` with `sha256sum` | `the package is not the one that passed` |

Three rows are weaker than the requirement for now. A test build is silent and the firmware has no USB audio, so `tone` runs on the release build of the same commit instead. The firmware saves nothing, so the flash code check and the unchanged flash replace the test with a known pattern until a build has a store. The toolchain archives are checked when they are unpacked, and nothing checks the unpacked files again.

The age limit of 10 minutes is a choice of this project.

The unit charges between sessions with the 5 V of the USB ports on, and that always logs undervoltage on this Raspberry Pi 2 (measured by this project on 2026-12-22). `flash-unit` therefore switches the 5 V off itself, waits 15 s, and counts undervoltage events only after that (step 1 of Section 8.2). The kernel log of that computer reports the start of an event as `Undervoltage detected!` and its end as `Voltage normalised`. The account that runs `flash-unit` reads this log without `sudo`.

## 6. Files Outside the Repository

### 6.1. Settings

The repository is public, so host names and paths are in the file `vave-breaker/device.conf` below `XDG_CONFIG_HOME`, or below `~/.config` if that variable is not set. Each line has the form `name = value`. The required names are `host` (the name for `ssh`), `host_directory` (a work directory that survives a restart), `host_backup_1`, `host_backup_2`, `host_backup_directory` (for automatic backups), `host_m_flasher`, `m_flasher_sha256`, and `attestation` (the path of the file of Section 6.2).

A missing, empty, repeated, or unknown name refuses, for example with `the setting host is missing`, and there are no defaults. The scripts never execute the file. A value may hold only letters, digits, and `. _ / @ -`, because it becomes part of a command for `ssh`.

### 6.2. Attestation

The attestation is a text file in the same format. Section 8.2 of `docs/design/device-access.md` says what each part records. Hashes have 64 hexadecimal digits, and dates have the form 2026-01-31.

- Part 1: `backup_1_sha256`, `backup_2_sha256`, `flash_chip` and `m_bootloader_version` as M-Flasher prints them, and the date `rec_at_power_on`.
- Part 2: `core_hash`, `dependency_hash`, the dates `watchdog`, `failed_boot_counter`, `usb_recovery_command`, and `rec_button`, and `permission` with the text `unattended flashing of test builds with these hashes`.

The gate accepts the first part alone or both parts. It refuses an incomplete part, an unknown name, a date in the future, and any other text for the permission.

The owner writes the file by running `just flash-attest`, which should take about a minute. The recipe computes the hashes, asks for each date, and writes the file with mode 0444. It reads the answers from the keyboard in the same way as `flash-confirm` (Section 7).

The file is a plain file. File ownership cannot protect it, because the agents' account has administrator rights on both computers. The rule that agents never write it (Section 8.2 of `docs/design/device-access.md`) protects it, which fits the threat model of an accident (Section 13).

## 7. Modes and the Owner's Confirmation

`just flash IMAGE` is the normal mode, and `just flash-bootstrap` is the bootstrap mode, which takes only the test build. It leaves out the row "Proven recovery core", as Section 5.2 of `docs/design/device-access.md` allows, and nothing else.

After the checks on the development computer, `flash-confirm` shows the commit, the kind of build, the written range, and the SHA-256 of the package. The owner types the first eight digits of this SHA-256. They then type `yes` to confirm that they are at the unit and approve this flash, and `yes` again to confirm that nothing except the USB cable is connected. Without a recent battery count, as with stock V15, a third `yes` confirms that the battery is charged. Any other answer refuses. The normal mode asks the same for an audible build. For a test build it asks only about the battery, and only if a count is missing.

The script reads `/dev/tty` and ignores standard input, so a pipe cannot answer, and a shell without a controlling terminal refuses. This assumes that the shell tool of an agent has no such terminal. The script also refuses inside `tmux` and `screen`, because another process can type into them, and it discards what was typed before a question appears. No option or environment variable replaces an answer. An agent that opens a pseudo-terminal on purpose can still answer. SAFE-16 forbids that, and no program here can detect it.

## 8. Write

### 8.1. Handover

`flash-gate` copies the package, `flash-unit`, `vave-unit`, the RAM reader, and a list of expected values to a new directory on the Raspberry Pi 2 with `scp`. The list holds the SHA-256 of the package, the end of the written range, the attested values, and the answer about the battery. The script then starts `flash-unit` in a new `tmux` session through `ssh` and polls for a result file. A dropped connection ends only the polling, because `tmux` sessions on the Raspberry Pi 2 survived the end of the SSH session in a test by this project on 2026-12-22.

### 8.2. Steps

`flash-unit` holds a lock, so that only one session uses the unit, and it refuses if the write marker exists. Its steps are:

1. Check the terminal, `tmux`, and the hashes of the package, of M-Flasher, and of both backups. Switch the 5 V of the USB ports off with `uhubctl`, check that it is off, and wait 15 s. From then on, any undervoltage event in the kernel log refuses, and so does any of bits 0 to 3 of the value from `vcgencmd get_throttled` that is set.
2. Check the battery count or the owner's answer. If the unit is already in download mode, the last stored count applies, and the script reads and stores the records first (Section 10). Otherwise `vave-unit` asks for the count and then sends the `7D` message.
3. Count the units in download mode.
4. Run `m-flasher firmware PACKAGE` without `--yes`, with standard input from `/dev/null` and the output in a file. M-Flasher prints its plan, reads no `yes`, and writes nothing [MF-CLI].
5. Check the plan. It names the attested flash chip and `FM-1_901`, its range is the one from the development computer, every listed sector lies in it, and it lists no resource. The only accepted warning says that the installed firmware keeps its data in other places, which can appear over V15.
6. Check the 5 V, the undervoltage conditions of step 1, and the number of units again, and create the write marker with the SHA-256 of the package.
7. Run the same command with `--yes` on the terminal of `tmux`. `tmux pipe-pane` copies the text to a file, so the output of M-Flasher itself is neither piped nor redirected.

### 8.3. Success and Failure

The write has succeeded when M-Flasher exits with status 0 and its text contains `Done: everything written` or `Nothing to write`. With `--yes`, it exits with 0 only after it has verified every range [MF-OPS]. The script then removes the marker, runs `m-flasher restart`, and stores the result.

After every write, whether it succeeded or not, the script leaves the 5 V off and says so. A separate command switches it on again (Section 9).

The exit status of `restart` does not show that the build runs. M-Flasher recognizes a unit by names such as `FM-1` [MF-MIDI], and this firmware is called `vave-breaker`, so the command waits 60 s and then exits with 0 [MF-CLI]. `vave-unit wait` runs beside it and decides. If the unit answers the status request, it has returned. If it is in download mode, the build has failed, and the script reads the records. If neither happens within 60 s, the script stops and says that the owner has to be told.

In normal mode, keep-alive messages then start in a `tmux` window. In bootstrap mode none is sent, because a test build clears the failed-boot counter only after a keep-alive exchange. The owner then has until the keep-alive timer ends, after 300 s, to trigger the first watchdog reset.

After any other end of the write, the marker stays, and the script prints the steps of Section 5.3 of `docs/design/device-access.md`. It neither restarts the unit nor tries again. While the marker exists, every recipe that would write another package or restart the unit refuses. `just flash-repeat` is the one repetition that Section 5.3 allows, and someone has to start it on purpose. It accepts only the package that the marker names, and leaves out step 2, because nothing can read the battery in download mode. After a second failure it refuses, and only the owner removes the marker.

## 9. Host Tool

`vave-unit` runs on the Raspberry Pi 2, because the unit is connected there, and `just unit COMMAND` calls it over `ssh`. It uses the raw MIDI device of the kernel through the standard library. From `vave-recovery` it takes `MESSAGE_HEADER`, `Record`, and `Reason`. `SysExReader` of that crate holds only six bytes, so the tool has a reader of its own for the longer answers. The account on the Raspberry Pi 2 is in the groups `audio` and `plugdev` and has access to the raw MIDI device.

| Command | Effect |
| --- | --- |
| `status` | Sends the status request, and prints and stores the answer with the time |
| `keep-alive` | Sends the keep-alive message every 60 s and prints each change of the answer, until the unit leaves |
| `wait` | Waits up to 60 s for an answer to the status request or for download mode |
| `test NAME` | Sends one test command, after the unit has answered the status request |
| `download-mode` | Sends the `7D` message |
| `records FILE` | Decodes the output of the RAM reader |

The tool holds the messages of Section 6.2 of `docs/design/device-access.md` that it needs as constants, and no command takes free bytes. It refuses unless exactly one MIDI device is named `vave-breaker` or has `FM-1` in its name. The name is the USB product name in sysfs. A unit with another name than `vave-breaker` gets only the `7D` message, because Section 6.2 of that document allows the others only for builds of this project.

The tool empties its input before each request, because an old answer can wait there, and it waits 2 s for the answer. `keep-alive` opens the device only while it uses it, because the kernel lets one program at a time read it. Another command that finds the device in use tries again for 5 s.

If the unit is in download mode when `wait` starts, `wait` runs beside the restart and expects the unit to leave. Only a unit that has come back in download mode, or that is still there after 60 s, counts.

### 9.1. Output

Each line of the output has the form `name = value`, and errors go to the standard error output. A value that the unit did not supply is `unknown`, and `time` is in seconds since 1970, by the clock of the Raspberry Pi 2.

| Command | Lines |
| --- | --- |
| `status` | `time`, `clock` (`switched` or `found-switched`), `clock_mhz`, `battery` (0 to 1,023), `external_power`, `charger_enabled`, `charge_full` (`yes` or `no`), and `uptime_s` |
| `keep-alive` | One block for each change, with an empty line after it: `time`, `answer` (`received`, `none`, `damaged`, or `busy`), and after `received` also `reset_cause`, `system_reset_cause`, `boot_count`, `boot_reason`, and `boot_record_written`. The causes and the reason have a second line whose name ends in `_text`. |
| `wait` | `state` (`running` or `download-mode`), and after `running` also the lines of `status` |
| `test NAME`, `download-mode` | `sent`, with the name of the test or `download-mode` |
| `records FILE` | `boot_record`, `clock_record`, and `test_record` (`valid` or `unknown`), each followed by its content if it is valid |

`status` replaces the file `vave-breaker/status` below `XDG_STATE_HOME`, or below `~/.local/state` if that variable holds no absolute path. The file has the same lines as the output. A failed request leaves the old file, so a script compares its `time` with the clock.

### 9.2. Exit Status

| Status | Meaning |
| --- | --- |
| 0 | Done. For `wait`, the unit answered. For `records`, the file was decoded, also if no record is valid. |
| 1 | A file, the output, or the computer failed, or the dump does not have 268 bytes |
| 2 | Wrong arguments |
| 3 | No unit found |
| 4 | More than one unit found |
| 5 | No answer in time |
| 6 | An answer with impossible content |
| 7 | The unit disappeared during the command |
| 8 | The unit does not run firmware of this project |
| 9 | Another program uses the unit |
| 10 | `wait` found the unit in download mode |

`keep-alive` ends only with an error, normally with 3 or 7 when the unit leaves.

### 9.3. Build and Charging

`just unit-build` builds a static program for `armv7-unknown-linux-musleabihf` on the development computer. It needs the target from `rustup` and the linker `rust-lld`, which is part of Rust, and no C compiler. The `justfile` pins the Rust release, and `rustup` checks each download against the published SHA-256. The program has not run on the Raspberry Pi 2 yet.

A separate command of this tool, or a recipe, switches the 5 V on again with `uhubctl` to charge the unit between sessions. The battery count at which charging is needed has not been measured.

## 10. Records in Download Mode

The boot record and the clock record stay in RAM (Section 6 of `docs/design/recovery-core.md` and Section 3.6 of `docs/design/clock-and-status.md`). The flash loader of M-Flasher has no opcode that reads RAM: `FD05` reads flash, and unknown opcodes go to the ROM [MBOOT-LOADER]. The ROM has the memory read `FD07` [MBOOT-SPEC], but M-Flasher never sends it with an address. `run-ram --read` sends `FD61`, which the uploaded program has to answer [MF-JL].

The project writes a small program from the contract in [MBOOT-SPEC]. The ROM calls its first byte with a pointer to three words: the send function, the receive function, and the place for a handler. The program stores the send function, enters its handler, and returns 0. The handler gets the 31-byte command block, with the command from byte 15, and returns 1 if it has answered, or 0 to leave the command to the ROM. This handler answers only `FD61`, only for `0x01C7F000..0x01C7F800`, and in parts of at most 512 bytes. The program contains no access to the flash controller. The pinned LLVM assembles it. pi32v2-isa has a similar program under MIT-0, and that project read RAM with it on one FM-1 [ISA-RUNNER]. Its code is not copied, because OD-3 (Section 3 of `docs/design/architecture.md`) does not name that licence.

An agent may run the program (proposal, Section 6.1 of `docs/design/device-access.md`), because it only reads and is gone after a restart. This planned command reads both records and the record of the test commands:

```sh
m-flasher run-ram /tmp/unit/ram-reader.bin --addr 0x01C30000 --read 0x01C7F000:268 -o /tmp/unit/records.bin
```

The address lies above both places of the flash loader. At `0x01C28000`, `m-flasher restart` could overwrite the reader while the ROM still calls its handler [MF-JL]. The script reads the records before any command that starts the flash loader, because no measurement shows that the loader leaves this RAM alone. A flash write in the same session should work afterwards, because the loader installs its own handler (inferred).

## 11. Tests Without a Unit

`just flash-gate-self-test` is to be part of `just check`. It puts fake programs first in `PATH`, among them `ssh`, `scp`, `tmux`, `m-flasher`, `vave-unit`, `lsusb`, `uhubctl`, and `vcgencmd`. The fake `m-flasher` prints the texts of the real one and logs its arguments. The gate itself has no switch for tests, so no setting turns a check off.

- One good case for each mode has to reach the write, with the expected commands in order.
- For each message of Sections 5 and 6, one bad case has to refuse with that message before `m-flasher` receives `--yes`. The test fails if a script holds a message that no case triggers.
- A write with a wrong status, a missing success text, or a lost `tmux` session must not lead to `restart` or to a new attempt.
- `flash-confirm` has to refuse with no terminal, inside `tmux`, with piped answers, and with a wrong digit. A pseudo-terminal supplies the good case.

`just check-device` is also to package both builds and run the `package` check. Its self-test changes one property of a package at a time, such as the end address, the boot area, or a CRC. Host tests of `vave-unit` use a simulated unit and clock, and cover split, old, wrong, and oversized answers, and a unit that disappears. The runner tests the RAM reader with a send function of its own, if the emulator library allows that, which has not been tried. These tests cannot show that the real M-Flasher accepts the package and prints these texts, or that the ROM accepts the reader. The first plan on the unit shows the former without a write.

## 12. Open Questions

1. Does the owner accept the questions of Section 7, which do not work inside `tmux`, and 10 minutes as the age limit for a battery count?
2. Does the owner accept that an agent may run the RAM reader (Section 10)?
3. Which message tells one build of this project from another? The answers hold no build identifier, so "the new build" in Section 5.3 of that document rests on the verified write.

## 13. Security Considerations

The threat is an accident by an agent, or a faulty build. An agent that acts against the rules is out of scope, because it can run M-Flasher directly, and so is physical access. Packages carry no signature. The SHA-256 finds a mix-up between the two computers and does not stop someone who controls either one. Nobody here has audited `fm1-cli` or M-Flasher. The parser and the plan check limit an error in the first, and only M-Flasher's own verification limits one in the second.

The settings, the attestation, the backups, the stored records, and the output of M-Flasher, which prints the identifier of the unit, stay outside the repository. The self-test uses invented values. `vave-unit` treats received bytes as untrusted and holds no unsafe code. The remaining risk is a package that passes every check and does not start, which the recovery core and M-Bootloader are expected to cover.

## 14. Operational Considerations

`vave-unit` has no Cargo features and runs on Linux, on x86-64 and on 32-bit ARM. Each write leaves a backup of 1 MiB in `host_backup_directory`, and the owner decides when to delete old ones. A write leaves the 5 V off, so the unit does not charge until someone switches it on again. A restart of the Raspberry Pi 2 also switches it on, and the next run of `flash-unit` switches it off.

## 15. References

All sources were read as code or documentation on 2026-12-22. This project has not run the package commands of M-Flasher or `run-ram` on the unit.

- [CLI-FWSC], [CLI-HUB], [CLI-RUN] fm1-rust at d498a7d, `fm1-cli/src/package/fwsc.rs`, `fm1-cli/src/package/hub.rs`, and `fm1-cli/src/package.rs`, <https://github.com/fm1-rust/fm1-rust>.
- [EMU-FWSC] fm1-emu at c782d1e, `crates/fm1-soc/src/fwsc.rs`, <https://github.com/joakimeriksson/fm1-emu>.
- [ISA-RUNNER] pi32v2-isa, `tools/hwtest/runner.S` and `hw/fm1-2026-10-24-app/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MBOOT-LOADER], [MBOOT-SPEC] M-Bootloader, `rust/src/loader.rs`, and `docs/SPEC.md`, Section 10, <https://github.com/jvitkauskas/m-bootloader>.
- [MF-CLI], [MF-JL], [MF-MIDI], [MF-OPS] M-Flasher 0.13.0 with the 32-bit fixes, `src/cli.rs`, `src/jl.rs`, `src/midi.rs`, and `src/ops.rs`, <https://github.com/g-whiz/m-flasher>.
