# Timing Program in Download Mode

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-23 |
| Applies to | The crate `vave-ram-timing`, its checks, and the recipe `unit-timing` |

## Abstract

The timing program measures on the unit what single instructions and a few kernels of the sound engine cost, before any firmware of this project is flashed. M-Flasher uploads it to RAM in download mode, so it writes no flash. It uses five registers, returns to the ROM after each case, and is gone after a restart. This document states where the program lies, what it may touch, how that is checked, how it runs, and what its numbers show.

## 1. Introduction

Every cost in Section 5.5 of `docs/design/benchmark.md` is an estimate. The benchmark image of that document needs a bootstrap session first, because it is flashed. The timing program does not, so it can test the estimate earlier. It does not replace the benchmark image, because it runs without a cache, without CPU1, and at the clock of the ROM.

The owner allowed the program on 2026-12-23. Section 6.1 of `docs/design/device-access.md` holds the permission and its limits. Everything else here is a proposal.

Both levels of the first version have run on the unit, and Section 2.2 of `docs/research/hardware.md` holds the results. That version timed 20 short cases. This one adds the case `known-cycles`, whose length without interrupts is known. The full load, the busy load, and branches with a changing direction follow in a second stage.

## 2. Terminology

- case: One thing that the program times. The table `vave_ram_timing::CASES` lists them, and each has a command of its own.
- sample: One timed run of a case. A case takes at most 32 samples.
- level: The optimization level of the build, `s` as in the firmware, or `3`. Each level is a program of its own.
- counter: The cycle counter of CPU0 at `0x01EEE218`.
- timer: TIMER4, which counts a quarter of the 24 MHz crystal here, so 6 MHz.
- estimate: The low, the high, and the calibrated cost that the emulator runner computes for the same program, as `just device-cost` does (Section 5.5 of `docs/design/benchmark.md`).

## 3. Memory

| Range | User |
| --- | --- |
| `0x01C00000..0x01C20000` | The ROM, which has its data and stack at the lower end, and RAM that nothing here uses [MBOOT-SPEC] |
| `0x01C20000..0x01C30000` | The two places of the flash loader of M-Flasher. `m-flasher restart` uploads there [MF-JL]. |
| `0x01C30000..0x01C7FD80` | Free for a program that `run-ram` starts [MBOOT-SPEC] [MF-JL] |
| `0x01C30000..0x01C300A0` | The RAM reader, if it ran in the same session (Section 10 of `docs/design/flash-gate.md`) |
| `0x01C31000..0x01C7F000` | The timing program: its entry, the results at `0x01C31100`, code, constants, data, and a stack of 16 KiB |
| `0x01C7F000..0x01C7F10C` | The boot record, the clock record, and the record of the test commands |
| From `0x01C7FD80` | The retained area of the ROM and M-Bootloader, and the vectors [MBOOT-SPEC] |

The program does not touch the records of this project. It starts at `0x01C31000` and not at the usual `0x01C30000`, so that its upload cannot overwrite a RAM reader whose handler still answers commands. The linker script refuses a program that reaches `0x01C7F000`.

The ROM calls the program on the stack of the ROM. The entry in `src/entry.S` saves the registers there and changes to the program's own stack before any Rust code runs, because the free size of the ROM's stack is not known. It changes back for each call of the send function of the ROM.

## 4. State in Download Mode

| Part | State | Source |
| --- | --- | --- |
| Clock of CPU0 | 48 MHz from the PLL of the ROM, 192 MHz divided by 4, as this unit confirmed (Section 2.2 of `docs/research/hardware.md`). The flash loader of M-Flasher raises it to 96 MHz, and `run-ram` does not start that loader. | [MBOOT-SPEC], Section 10.4 |
| Interrupts | On, for the USB service of the ROM. The program leaves them on, so a sample can contain one. The samples of the first version show no sign of a periodic one (Section 2.2 of `docs/research/hardware.md`). The report uses the median, and the case `known-cycles` measures what interrupts add (Section 9). | [MBOOT-SPEC], Section 10.4 |
| Cache | Not used, because code and data lie in SRAM | [ISA-LLVM] measured under the same conditions |
| Floating-point unit | Works. pi32v2-isa timed `f32` instructions in download mode. | [ISA-LLVM] |
| CPU1 | Not started by the program | Section 5 |
| Watchdog | Not known. No source says whether it runs in download mode (Section 10). It did not reset this unit during either run (Section 4.8 of `docs/research/device-safety.md`). | None |

The program changes neither the clock, nor a voltage, nor the watchdog. The report computes the clock from the ratio of the counter to the timer, so a wrong assumption about the 48 MHz shows.

## 5. Registers

| Register | Use | Put back | Source |
| --- | --- | --- | --- |
| `0x10800`, `0x10804`, `0x10808` | Control, count, and period of TIMER4. The control value `0x4019` selects the crystal divided by 4 and ran on an FM-1. | Yes. If the timer already runs, the program changes nothing and uses the counter alone. | [ISA-APP3], [ISA-BLINK] |
| `0x01EEE344` | `DBG_CON`. Bits 0 to 2 let the counter run. | Yes | [ISA-PROBE] |
| `0x01EEE218` | The counter, read only | Not needed | [ISA-PROBE] |

pi32v2-isa set these bits of `DBG_CON` on an FM-1 at 96 MHz and read the counter without a fault [ISA-PROBE]. The bits may also arm fault exceptions (Section 8 of `docs/research/hardware.md`), but no fault followed on this unit at 48 MHz. If the counter stands still, the report takes the time and the ratio to the estimate from the timer and assumes 48 MHz. If both clocks run and differ by more than 1% between cases, the report says so.

The program calls one function of the ROM, the send function that the ROM passes to it. It has no address of the flash controller, the power domain, USB, audio, or CPU1.

## 6. Commands and Time Limits

The program answers `FC80` to `FC94`, one command for each case, and `FD61` for the results only. It leaves every other command to the ROM. M-Flasher and its loader use none of these case commands [MF-JL].

A command runs one case, stores its record in RAM, puts the registers back, and returns to the ROM. The answer holds the command, the number of samples, and the two medians.

No command may take more than 12 million cycles of the high estimate, which is 0.25 s at 48 MHz. The emulator check enforces it. The ROM therefore answers USB between the cases, and a watchdog with a period above 0.25 s is served as often as without the program, if the ROM serves it at all. The flash loader of M-Flasher also stays in one command while a block of flash is erased.

## 7. Checks

`just check-device-ram-timing` builds both levels and checks each one in two ways:

1. `scripts/check-ram-timing` follows every path through the code of the linked file, tables of jumps included, and compares the file with the uploaded bytes. Code that no path reaches is a failure, so no byte escapes the check. It accepts a list of instructions, which leaves out those that change interrupts, the clock, or the state of the core. Each constant in the code and the data that could be an address outside the program must be a register of Section 5 or a listed number. This covers code that no test runs.
2. The check `ram-timing` of the emulator runner calls the program as the ROM does and runs every case. Any access outside the program, the parameters, the two stacks, and the registers of Section 5 is a failure, and so is a register that is not put back, a changed register that the caller owns, a write outside the program's own data, or a command that takes too long. The runs cover stopped clocks, a timer that is in use, and commands that the program must refuse.

`just check-device-ram-timing-self-test` changes the program in several ways, such as another register or an instruction that turns interrupts off, and each changed program must be rejected.

The check `ram-timing` also rejects a program whose case `known-cycles` differs from its known length by more than 4 cycles in the calibrated estimate.

An address that the code computes from harmless constants, on a path that no emulator run takes, would pass both checks. `just ram-timing-unexecuted s` and `just ram-timing-unexecuted 3` therefore print every instruction that no run executed, below the name of its function. A review before a run on the unit covers this list. Most of it belongs to settings of the kernels that the cases do not use. All unsafe code of the crate is in the modules for registers, the results, and the entry, so a review can cover it.

## 8. Run on the Unit

`just unit-timing s` and `just unit-timing 3` each run one level. The unit may run V15 or a build of this project, or be in download mode. The recipe leaves it with its own firmware running. The steps are:

1. Refuse if the worktree has changes. Build the program from the commit, and run both checks of Section 7 on it.
2. Copy the program to the Raspberry Pi 2, and compare its SHA-256 there with the one that passed. Compare M-Flasher with the settings too.
3. Take the lock of the flash tool. Refuse while a flash write is incomplete, while the unit holds the build of a bootstrap session, and while a failure of a recovery function is stored. Switch the 5 V of the USB ports off.
4. If the unit is in download mode, restart it first. An upload over a timing program of an earlier run, whose handler still answers commands, would hang the unit.
5. Send the `7D` message, and wait until a unit is in download mode. Refuse if there is more than one, and name `just unit-restart`.
6. Run `m-flasher run-ram` with one `--call` for each case and one `--read` for the results, for at most 120 s.
7. Restart the unit, and wait until its firmware answers.
8. Copy the results to `target/timing/`, which git ignores, and print the report.

No step writes flash. `flash-unit` has no path from this action to the command `firmware` or `restore` of M-Flasher. V15 may write to its own data when it starts, as after every start.

The recipe asks no question, because the owner's permission covers the program. It refuses every program that did not pass the checks in the same run.

If the program hangs or the chip faults, there are two outcomes:

- The unit does not answer. pi32v2-isa reports this after a trap in a program that the ROM called, and uses a power cycle [ISA-HWTEST]. The recipe says so. A person switches the unit off and on without holding a button. The ROM then loads the bootloader from flash as at every start. The flash is unchanged, so the unit starts as before.
- The unit restarts by itself, for example through a watchdog, and starts its installed firmware. The recipe then reports that there are no results.

## 9. Report and Its Limits

The report prints one line for each case: the cycles from the counter and from the timer for each unit of work, the three estimates, the ratio of the measured value to the calibrated estimate, and the published cost of an instruction. The cost of an empty sample is subtracted. Interrupts are not masked, and the estimates contain none. The case `known-cycles` takes 239,987 cycles without them, which is 5 ms, and the report prints how many more the sample took. The report also compares a digest of the output of each kernel with the one of the emulator, which shows whether the chip computed the same values.

The numbers show:

- Whether the published costs of instructions hold on this unit.
- How far the estimate is from the truth for compiled kernels of this project, and what level 3 saves.

They do not show:

- Cache misses, because the code runs from SRAM. The firmware runs from flash through the cache.
- Contention with CPU1 and with the DMA for audio.
- Whether a load or a store takes the same number of cycles at 320 MHz. The ratio of the core clock to the clock of the SRAM can differ there (Section 10).
- The full load. Its parts are measured alone, and most of them are missing in this version.

## 10. Open Questions

1. Does a watchdog with a period above 0.11 s run in download mode, and does the ROM serve it? No command of the first version took longer than that. If it ends a case, the unit starts V15 and the recipe reports no results.
2. Does the cost of a load in cycles depend on the clock? The benchmark image at 320 MHz answers it.

## 11. Security Considerations

The threat is a faulty program. An agent that acts against the rules is out of scope, because it can run M-Flasher directly, and so is physical access. The program treats a command block as untrusted: it answers a read only inside its results, and in parts of at most 512 bytes.

The crate needs unsafe code for the volatile access to the five registers, for the results that the ROM reads, and for the assembly of the entry and the calibration. The library part forbids it. The build script passes only the linker script to the compiler. There is no dependency outside this repository except those of `vave-dsp` and `vave-kernels`.

The remaining risk is a hang, which costs a person one use of the power switch.

## 12. Operational Considerations

The crate has no Cargo features. The library builds for the host and for `pi32v2-none`, and the program `ram-timing` does work only on the second. `CARGO_PROFILE_FIRMWARE_OPT_LEVEL` sets the level, so the profile of the firmware and the hashes of the recovery core stay as they are.

| Message of the recipe | Meaning and recovery |
| --- | --- |
| `the unit does not answer, so nothing was sent to it` | The unit was not found. Check that it is switched on and connected. |
| `the unit holds the build of a bootstrap session` | A restart would disturb the proofs of the session. The program can run after the next flash write, which ends the session. |
| `a recovery function has failed on the unit` | The owner decides on the failure (Section 7.2 of `docs/design/flash-gate.md`). |
| `found 2 units in download mode, expected 1` | Disconnect the other unit, and start the firmware with `just unit-restart`. |
| `the timing program gave no results` | The program or the USB connection failed, and the unit runs its firmware again. The attempt directory holds the output of M-Flasher. |
| `the unit does not answer after the timing program` | Switch the unit off and on. |
| `the connection ended` | The run goes on without the connection. Run the recipe again after a few minutes. |

## 13. References

All sources were read as code or documentation on 2026-12-23.

- [ISA-APP3] pi32v2-isa, `hw/fm1-2026-10-24-app3/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-BLINK] pi32v2-isa, `examples/fm1-blink/blink.c`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-HWTEST] pi32v2-isa, `tools/hwtest/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-LLVM] pi32v2-isa, `docs/LLVM.md`, "Instruction costs" and "Waits for a result", at 705af5e, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-PROBE] pi32v2-isa, `hw/fm1-2026-11-15-excprobe/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MBOOT-SPEC] M-Bootloader, `docs/SPEC.md`, Sections 2.1, 10, and 11.7, <https://github.com/jvitkauskas/m-bootloader>.
- [MF-JL] M-Flasher 0.13.0 with the 32-bit fixes, `src/jl.rs`, <https://github.com/g-whiz/m-flasher>.
