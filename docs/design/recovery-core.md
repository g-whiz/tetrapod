# Recovery Core

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-31 |
| Applies to | The crates `vave-recovery` and `vave-recovery-core`, their glue in `vave-firmware`, and their emulator tests |

## Abstract

The recovery core brings the unit back to download mode when a build hangs, fails to start, or loses its host. This document specifies its three parts, its start sequence, the watchdog, the boot record, the messages, the entry into download mode, and the emulator tests. It leaves out the switch to 320 MHz. The emulator cannot show that the unit reaches download mode, so a bootstrap session on the unit proves that.

## 1. Introduction

Everything in this document is a proposal, except where it cites an owner decision. Sections 5.2, 8, and 9 of `docs/design/device-access.md` state the requirements, and this document says how the code meets them.

The switch to 320 MHz is a separate change with a risk of its own, because no source shows application code that switches this chip from 360 to 320 MHz. The core therefore starts before the clock switch, takes its time only from the 24 MHz crystal, and works at either clock.

`docs/design/clock-and-status.md` specifies the clock switch and the status message. The core does not know the status message.

## 2. Terminology

Section 3 of `docs/design/device-access.md` defines download mode, test build, release build, bootstrap session, and the `7D` and `7F` messages. Its Section 9.1 defines the core hash, which is the SHA-256 of the block, and the dependency hash.

- block: The finished bytes of `vave-recovery-core`, embedded in the firmware image.
- glue: The code in `vave-firmware` that calls the core.
- parameters: Three values outside the block that the core reads (Section 3.3).
- service interrupt: The TIMER2 interrupt that reads a column of the panel every 200 us, with a second interrupt 10 us before it, and once a millisecond polls USB and calls the core (Section 5.2).
- boot record: The words in retained RAM that hold the failed-boot counter (Section 6).
- failed start: A start after which the counter was not cleared before the next start.
- P33: The power domain of the chip, reached through a serial bridge. It holds the watchdog, the reset cause, and the reset bit `PR_PWR`.
- progress: A report from the main loop, the audio path, or the USB poll that it has run.

## 3. Structure

### 3.1. Parts

| Part | Kind | Content |
| --- | --- | --- |
| `vave-recovery` | Portable crate, no unsafe code | All decisions as state machines: record validation and counting, the message recognizer, the feed decision, the keep-alive timer, the REC hold, and whether the connection to the host is still the same. It also holds what the core and the glue share: the table of Section 3.2, the parameters, and the queue of received packets. Host tests cover them. |
| `vave-recovery-core` | Hardware crate, a program linked on its own | The register access, the entry points, and a compiled copy of `vave-recovery` |
| Glue in `vave-firmware` | Hardware crate, on the dependency list | Calls the entry points, passes progress and received bytes, and queues received packets for the main loop |

The core has its own linker script and a fixed flash address. The compiler cannot inline across a separate link, and a call from the core to other code of the project does not link. The block is therefore the same in every build from the same source and toolchain. Stage 0 of M-Bootloader is linked alone for the same reasons and has a recorded hash too [MBOOT-SPEC].

A linker section inside the firmware's own link was rejected. Inlining can change its code from build to build, and a separate check would have to prove that nothing in it calls out.

### 3.2. Interface

The block starts with a table: a marker, the interface version, the size of the state, and the addresses of the entry points. The build check of Section 11.2 compares the marker and the version with the ones that the glue expects. The glue does not check them at run time, because a failed check would stop the firmware before the watchdog runs.

| Entry point | Caller | Effect |
| --- | --- | --- |
| `start` | `main`, before `fm1` | Runs Section 4 and fills the state |
| `progress` | Main loop, audio path, service interrupt | Notes that the named path has run |
| `receive` | Service interrupt | Takes one byte of a SysEx message from USB |
| `tick` | Service interrupt | Decides on feeding, the counter, and the keep-alive timer |
| `answer` | Service interrupt | Writes a pending answer (Section 7.2) into the caller's buffer |
| `answer_sent` | Service interrupt | Notes that the USB driver has accepted the whole answer |
| `hold_second_core` | The steps of the test of CPU1, with interrupts masked | Holds CPU1 as step 2 of Section 8 does, and returns whether the hold bit reads back |
| `set_debug_access` | The start of CPU1 and the counters of stalls, with interrupts masked | Opens or closes the access to the debug registers, and returns whether it was open |
| `shared_faults` | The start of CPU1, and the exception handler on CPU1 in builds that never turn the flash window off | Returns the faults that both cores share, without a stack |
| `clear_shared_faults` | The start of CPU1 | Clears these faults |

The last four take no state. They are in the block because the emulator writes its log at `0x01EEE244`, where the chip holds the shared faults. The search of Section 5 of `docs/design/device-toolchain.md` therefore refuses an image that holds an address in the 16 bytes from `0x01EEE240` outside the block. The firmware reaches these registers only through the block, and it has no second version of the hold.

The table has version 2. The answer to the keep-alive message has a version of its own, which is still 1, so the host tool also understands the builds from before.

The block has no static data, and its linker script fails the build if it finds any. The firmware reserves the state in its own RAM and passes a pointer to it with each call. `progress` only stores one flag, because the service interrupt can interrupt it.

### 3.3. Addresses and Parameters

Both addresses lie in the flash region of the linker, which starts at `0x02000120` [BSP-LD]. That linker script has no place for a block at a fixed address, so the project adds its own scripts. `crates/vave-recovery-core/layout.ld` holds the addresses for the core and for the firmware.

| Item | Address | Size limit |
| --- | --- | --- |
| Block | `0x02000400` | 4,096 bytes |
| Parameters | `0x02000300` | 12 bytes |

These values stay fixed, because a new address changes the linker script, and an unattended flash then needs a new bootstrap session. The start-up code of `fm1` lies below the parameters. The rest of the firmware starts at `0x02001400`, after the whole place of the block, so it does not move when the block changes its size.

The parameters are `keep_alive_s`, `clear_after_s`, and `clear_needs_exchange`. The table in Section 9.1 of `docs/design/device-access.md` holds their values. They are durations and a flag, so an emulator test can write short durations into its copy of the image.

## 4. Start

The firmware exports its own `main` in place of the `entry!` macro of `fm1`. At that point the start-up code has set up RAM and both stacks, interrupts are masked, and `fm1` has not touched the board [BSP-LD] [BSP-LIB]. The steps are:

1. Start TIMER4 as a free-running counter of the 24 MHz crystal, with the register sequence of `fm1` [BSP-TIMER].
2. End any transfer that the bootloader left open on the P33 bridge, and read the reset cause from P33 register `0x12`.
3. Start the watchdog. If it does not start, enter download mode (Section 5.1).
4. Release the write limit of CPU0 with the access key (Section 12), because the limit may cover the boot record. Read the record, and either enter download mode or raise the count by one and write the record (Section 6).
5. Read REC.
6. Return. The glue then switches the clock (Section 3 of `docs/design/clock-and-status.md`) and calls `Board::from_reset()`.

`Board::from_reset()` restarts TIMER4, clears the interrupt configuration, and enables interrupts [BSP-TIME] [BSP-LIB]. The glue therefore installs the service interrupt after it, and the first `tick` takes a new starting point from TIMER4. The board set-up of `fm1` writes no watchdog register [BSP-POWER], so the watchdog keeps running through it.

A hang in the start-up code before `main` is not covered.

REC is on row PA6 of the key matrix, in the column that the word `0xFF7F` selects. PA2 must be driven low, or no key reads as closed [MBOOT-SPEC]. This also turns on the backlight.

The core sets up PA1 to PA4 and PA6 itself, waits 10 us after it selects the column, and writes `0xFFFF` afterwards. Each edge for the shift registers is a read and a write of the port, because edges from writes alone selected the neighbouring column in felucca-bsp [BSP-INPUT].

If two equal readings show REC released, the start goes on at once. If REC stays closed for 1 s, the core enters download mode.

M-Bootloader, which is installed on the unit, makes the same check before it starts the application. REC held at power-on therefore never reaches the core. The core's own check is a fallback for a unit whose stock bootloader has been restored, and it is untested on the unit (open question 9 in Section 11 of `docs/design/device-access.md`).

## 5. Watchdog

### 5.1. Setting

The core uses the register sequence of `arm_watchdog` in `fm1` [BSP-POWER]: write 0 to P33 register `0x80`, clear bit 6 of register `0x17` so that expiry resets the chip, write the period code with the clear bit, and set the enable bit.

The period code is `0x0D`. `fm1` and the emulator both take it as 8 s [BSP-POWER] [EMU-P33]. No source that was read has measured it. The times of the first bootstrap session fit 8 s (inferred, Section 4.9 of `docs/research/device-safety.md`). The test firmware of felucca-bsp and the firmware of evenkeel use the same code on other units [BSP-HWTEST] [EVENKEEL].

Before each attempt the core waits until the bridge is ready, for a bounded number of polls, and ends any open transfer. After it, the core reads both registers back. Register `0x80` must hold the enable bit and the period code, and bit 6 of `0x17` must be 0.

The core makes three attempts and then enters download mode with a reason of its own. Without a watchdog, nothing would end a hang with interrupts masked.

### 5.2. Service Interrupt

An interrupt from TIMER2 owns the USB MIDI device and the panel. It reads a column of the panel every 200 us, with a second interrupt 10 us before it that only switches the lights off (Section 5 of `docs/design/instrument.md`). After every fifth column, which is once a millisecond, it does the work of this section. `fm1` uses TIMER4 and TIMER5 itself and hands out TIMER2 [BSP-LIB]. Rust has no interrupt calling convention for this processor [BSP-TIME], so the glue contains a short assembly entry.

The glue then polls the USB device, and it reports USB progress when the poll returns. It passes the bytes that Section 7.1 names to `receive`, and it also queues every packet unchanged for the main loop, so MIDI clock and other SysEx messages still reach the firmware. Then the glue calls `tick` and sends a pending answer of the core. If there is none, it sends a pending answer to a status request (Section 4.3 of `docs/design/clock-and-status.md`).

The queue holds 64 packets. When it is full, the main loop loses a new packet, but the core still receives its bytes.

A stopped main loop does not block the `7D` message, because the core acts on it inside the interrupt. felucca-bsp polls USB from a 2 kHz timer interrupt, but its main loop takes the last step [BSP-USB]. No hook for received bytes was found in the USB interrupt of `fm1`.

`fm1` refuses to start USB MIDI through its safe constructors on this chip, because USB DMA has crossed the tested write limit [BSP-MIDI]. The glue uses `into_midi_with_dma_copy` with the feature `usb-midi-copy`. This constructor is unsafe, and its contract assumes properties of the chip that this project cannot check.

The device uses the identifier `1209:0001` and the product name `vave-breaker` for now (proposal). Open question 6 of `docs/design/architecture.md` asks for the final identifier. Many firmwares share this one, so a host tool recognizes the firmware by its answer to the keep-alive message.

### 5.3. Feeding

`tick` feeds the watchdog only when all of these hold:

- The main loop, the audio path, and the USB poll have each reported progress within the last 2 s.
- At least 250 ms have passed on TIMER4 since the last feed, so a stopped TIMER4 ends the feeding too.
- The P33 bridge is idle. A main loop that reads the supply flags uses the same bridge, and a feed in the middle of that transfer would corrupt it. The next `tick` tries again.

For the first 5 s after the first `tick`, paths that have not begun do not count. After that all three count, whether they have begun or not.

USB progress means that a USB device exists and that its poll has returned. It does not mean that a host has answered, because the unit must also work with no computer attached. The driver panics when it finds its buffers damaged or a copy failed (Section 9). It also counts register accesses that time out, but these are normal with no active bus [BSP-USB0], so they do not stop the reports.

The driver waits for TIMER4 without a limit during a transfer (`wait_cycles` in [BSP-TIME]). If TIMER4 stops at such a moment, the service interrupt never ends. No message then arrives, so `7D` does not lead to download mode, and the watchdog resets the chip. In the emulator this took 7.8 s after the timer had stopped (measured with `vave-firmware-store-sector`). The next start has a running timer again.

A hang resets the chip after about 10 s: 2 s until feeding stops, and 8 s until the watchdog expires.

## 6. Boot Record

The boot record starts at `0x01C7F000`, above the RAM that the linker assigns, which ends at `0x01C7C000` [BSP-LD]. It holds, as 32-bit words, a marker unique to this project, a layout version, the count, the reason for the last recovery action, and a check word over the other four.

Section 8 of `docs/research/device-safety.md` holds the evidence that this RAM keeps its contents over a reset. On this unit, with M-Bootloader 3.1, the RAM kept its contents at this address over a restart into V15 and a second entry into download mode (Section 4.7 of that document). The boot record also survived a watchdog reset there (Section 4.9 of that document).

- Any mismatch, or a count above 3, makes the record invalid. Power-on leaves random contents, and another firmware may leave its own record. The start then counts from 0.
- If the record is invalid and the reset cause names the watchdog, the core enters download mode at once. The RAM has then lost the record, so failed starts cannot be counted. An unwanted entry into download mode is acceptable, because the unit stays reachable.
- Every access is volatile. In another project, the compiler shrank a record without volatile accesses until its check no longer worked [WIKI-DEBUG].
- The core reads each write back and reports a difference in its answer. CPU0 has a write limit for this RAM at `0x01EEE348` [BSP-FLASH], and its state after M-Bootloader 3.1 is unknown.

The count is 1 after the first start. After 3 failed starts it is 3, and the next start enters download mode before audio, the screen, or CPU1 runs. RAM can survive a short power-off, so starts that a person ended quickly may also count as failed.

`tick` sets the count to 0 when `clear_after_s` has passed since the first `tick`, every path is healthy, and each path has reported again since then. Without the last two conditions, a build that stops shortly before that time would still have its count cleared. If `clear_needs_exchange` is set, it also waits for one exchange with the host. An exchange is complete when a keep-alive message has arrived and the USB driver has accepted the whole answer.

Before it enters download mode, the core writes a record with count 0 and the reason, so the next start is not sent back. The reasons are:

| Number | Reason |
| --- | --- |
| 0 | None yet |
| 1 | The `7D` message |
| 2 | Three failed starts |
| 3 | The keep-alive timer |
| 4 | REC |
| 5 | A watchdog reset with no valid record |
| 6 | The watchdog did not start |

## 7. Messages

### 7.1. Recognizer

The glue unpacks USB MIDI event packets. Code index numbers `0x4` to `0x7` and `0xF` carry SysEx data or single bytes, and those bytes go to `receive`. The queue for the main loop takes every packet, whatever its code index number is.

The recognizer works byte by byte, so a message may be split over any number of packets:

- `F0` starts a message, also inside an unfinished one.
- Realtime bytes, `F8` to `FF`, are ignored.
- Any other status byte except `F7` aborts the message.
- `F7` ends the message, which counts only if it has six bytes and all match.

On the `7D` message, `F0 22 24 35 7D F7`, the core enters download mode. On the keep-alive message, `F0 7D 56 42 01 F7`, it restarts the keep-alive timer and prepares the answer. Neither the core nor the glue ever acts on the `7F` message.

### 7.2. Keep-Alive Message

The keep-alive message uses `7D`, the manufacturer number for non-commercial use, then `V` and `B` in ASCII, and the command `01`. It differs from the log request of `fm1`, `F0 7D F7`, and from the log answer, which starts with `F0 7D 01` [BSP-MIDI].

The answer is `F0 7D 56 42 02 vv cc dd nn rr ss F7`:

| Byte | Content |
| --- | --- |
| `vv` | Version of the answer, 1 |
| `cc` | Reset cause: bits 0 to 6 of P33 register `0x12`. Bit 0 is power-on, bit 2 the watchdog, and bit 6 a reset through `PR_PWR` [BSP-SYS]. |
| `dd` | System reset cause: bits 0 to 6 of register `0x100C0`. On another unit, bit 0 was set after power-on and bit 5 after a core reset [RIG]. |
| `nn` | Count in the boot record |
| `rr` | Reason for the last recovery action (Section 6) |
| `ss` | 1 if the boot record did not read back, or else 0 |

When `keep_alive_s` is not 0, the timer starts at the first `tick`, and each keep-alive message restarts it. When it runs out, the core enters download mode.

## 8. Entry Into Download Mode

The core performs these steps, from the start sequence or from the service interrupt:

1. Mask interrupts, and start TIMER4 again, because the waits below need it and faulty firmware may have stopped it. Each wait also ends after a fixed number of polls.
2. Hold CPU1 unless it is held already, with the register sequence of `fm1` [BSP-HOLD] and at most three attempts. The core goes on whatever the result. The hold comes before the first long wait, in which CPU1 could still write.
3. Disconnect from USB with the register sequence of `fm1` [BSP-USB0], and wait 30 ms so that the host notices the device leaving. `fm1` does both before its update reset [BSP-FLASH], and felucca-bsp's test firmware disconnects too [BSP-HWTEST].
4. Stop the audio output: clear bit 11 of the control register of ALNK0, the audio interface, at `0x12E00`.
5. Release the write limit of CPU0, as `fm1` and felucca-bsp do before they write to this RAM [BSP-FLASH] [BSP-SYS].
6. Write the boot record with count 0, the reason, and what the hold of step 2 found. Bit 16 of the reason word says that a hold has failed, and stays set from an earlier record. Bit 17 says that CPU1 ran before the hold.
7. Write the 16 bytes `usb_update_mode\0` at `0x01C7FD80`.
8. End any open transfer on the P33 bridge, and stop the watchdog. It runs until here, so it still covers a hang in the steps before, unless it could not be started. The core reads register `0x80` back and makes up to three attempts, because P33 keeps its voltage settings over the reset into download mode [MBOOT-SPEC], and a running watchdog could then reset the chip out of it. The core goes on whatever the result.
9. Set bit 4 of register `0x10000`, the core reset.
10. If the core still runs after 100 ms, set bit 4 of `PR_PWR`, P33 register `0xA0`. After another 100 ms, start the watchdog again and wait for it.

Step 2 reads the hold bit, bit 1 of `0x01EEE004`, and not the run bit, bit 3. On another FM-1 the register read `0x01000002` before CPU1 was started and `0x01000000` in all 15 samples with a live worker [ISA-APP4]. The value `0x01000008` in the same records is the one that the start wrote. The register was not read again at that point, so no source shows a run bit that reads 1. Bit 24 reads 1 in both states and tells nothing. felucca-bsp also reports that the run bit reads 0 while CPU1 works [BSP-ACCESS]. A core that trusts the run bit would therefore leave a running CPU1 alone.

In an image that never starts CPU1, the hold bit is expected to be set already, and the step then writes nothing. On another FM-1 the register read `0x01000002` when the application was entered, under the stock bootloader of firmware 015 and under M-Bootloader 2.3 [ISA-RECORDS]. On this unit, under M-Bootloader 3.1, it read the same at every start that was looked at (Section 2.6 of `docs/research/hardware.md`). If the bit read 0 in such an image, the core would set it. felucca-bsp runs its version of the sequence first thing at a start and calls it harmless when CPU1 never ran [BSP-STOP]. On this unit, a hold stopped a loop of CPU1 (Section 2.6 there).

If the hold does not read back after three attempts of 10 us each, the core still writes the request and resets the chip, with CPU1 possibly running. CPU1 could then overwrite the record or the request. The mark in the boot record and in the status message tells the host, and the flash gate then refuses to write (Section 8.2 of `docs/design/flash-gate.md`). `fm1` waits for good in that case [BSP-CPU1], which would keep the core from asking for download mode at all. The watchdog runs until step 8 and covers a hang in the hold itself. The exception is an entry with the reason `Watchdog`, 6, where the watchdog could not be started, so nothing covers a hang there.

The core reset comes first because the measurements that were found are for this reset. On another unit, RAM at the address of the boot record kept its contents over this reset (Section 8 of `docs/research/device-safety.md`). The specification of M-Bootloader reports that it reaches download mode and that the ROM checks the text whatever wrote it [MBOOT-SPEC]. For `PR_PWR` the evidence is the boot guard of felucca-bsp's test firmware, which put units into download mode [WIKI-DEBUG] and resets through `PR_PWR` in the version that was read [BSP-SYS]. On the unit, these steps reached download mode, but the results do not show which of the two resets acted (Section 4.9 of `docs/research/device-safety.md`).

None of the existing functions for these resets stops the watchdog. In `fm1`, `enter_download_mode()` uses the core reset [BSP-LIB] and `Power::reboot()` uses `PR_PWR` [BSP-POWER]. The function of felucca-bsp uses `PR_PWR` and does not stop the audio either [BSP-SYS].

## 9. Panic and Exceptions

The panic handler of the firmware masks interrupts, switches the lights of the panel off, and stops. The service interrupt then no longer runs, so the watchdog resets the chip. `fm1` can also panic inside its USB poll, and the same path covers that. The core has a panic handler of its own that does the same, without the lights. The panic handler of the firmware also holds CPU1 through the core, because CPU1 could otherwise run on until the reset. If CPU1 itself panics, it only stops, and it touches no light. The entry for exceptions and the command `13` hold nothing. A fault of CPU1 can reach CPU0 too, and a hold could then stop CPU1 before it has stored the fault that step 7 looks for.

The processor takes an exception, such as an illegal instruction, through vector 1. Both cores share this vector. The glue installs an entry there that masks interrupts. It then reads the number of its core. On CPU0 it stores the cause and the address for the next start (Section 10), clears the four light bits and the run bit of the audio output (Section 5.3 of `docs/design/instrument.md`) and stops. On CPU1 it stores the causes and the address in the mailbox at `0x01C7F700` and stops. The entry uses no stack, because the stack pointer may be the fault.

The glue installs the entry with the highest priority, directly after `Board::from_reset()`, which clears the interrupt configuration. It first clears the causes that the bootloader may have left, as felucca-bsp does [BSP-IRQ].

On an FM-1, the setting of this source read as 0 after it was written [BSP-WINDOW]. The glue therefore never reads the configuration word. When it installs the service interrupt, it writes the settings of both sources as one constant.

A write limit can protect the vectors, and `fm1` and felucca-bsp lift theirs around a change of a vector [BSP-CPU1] [BSP-GUARD]. The core has already released every write limit of CPU0, so the glue writes the vectors directly.

Until the glue installs its entry, the vector of the bootloader applies. On another unit it led to a routine of the ROM that waits for good [ISA-BOOT], and the watchdog covers that too.

## 10. Test Commands

The Cargo feature `recovery-test` is on in test builds and off in release builds. It selects the parameters of a test build, replaces each finished block of audio with zeros, as Section 9.4 of `docs/design/device-access.md` requires, adds the test commands to the glue, and lights five buttons for a comparison (Section 5.1 of `docs/design/instrument.md`).

The main loop reads the commands from the queue of Section 5.2, and the core does not know them. They have the form `F0 7D 56 42 cc F7`:

| `cc` | Effect |
| --- | --- |
| `10` | Stop the main loop for good |
| `11` | Hold the main loop for 4 s, which is less than the watchdog period |
| `12` | Stop reporting audio progress |
| `13` | Mask interrupts and stop |
| `14` | Panic |
| `15` | Make the next three starts fail by stopping |
| `16` | Make the next three starts fail by running without a USB device |
| `17` | Play the demo song, which breaks nothing |
| `18` to `1D` | Steps 1, 3, 4, 5, 7, and 8 of the test of CPU1 (Section 5.9 of `docs/design/benchmark.md`) |
| `1E` | Time single instructions, the interrupt, and the counters of stalls, which breaks nothing |

Commands `15` and `16` need state that survives a reset. The test code owns a second small record at `0x01C7F100..0x01C7F10C`, clear of the boot record and of the clock record (Section 3.6 of `docs/design/clock-and-status.md`), with its own marker and check word. On either command it sets the number of starts to fail to 3, masks interrupts, and stops. At each start the test code runs directly after the clock switch, before `Board::from_reset()`. If the number is above 0, it lowers the number and fails the start in the chosen way.

The firmware has a third record of 8 words at `0x01C7F0C0..0x01C7F0E0`, which it writes before it copies code into RAM (Section 3.5 of `docs/design/device-toolchain.md`). It holds the marker `VBPC`, the first and the last word of the place of that code with the end left out, the first and last address of both windows for code, and a check word.

The core itself writes a record of 8 words at `0x01C7F0E0..0x01C7F100`, with the marker `VBSC` and a check word. It holds the control register of CPU1 at `0x01EEE004` and the counter of the mailbox at `0x01C7F700`, both read twice with 1 ms between, and the control and count of TIMER4 from before the core started it. The core takes these values before its own hold at a start, so they show what the reset before that start did to CPU1 (Section 8 says how to read the register).

The test of CPU1 has two more records. The mark of 3 words at `0x01C7F110..0x01C7F11C` tells the next start which step to carry out, and that start removes it before it acts. The result of 11 words at `0x01C7F120..0x01C7F14C` holds the step, its outcome, 8 values, and a check word.

The build `vave-firmware-store-sector` keeps a mark of 2 words at `0x01C7F180..0x01C7F188`, the second one the complement of the first (Section 7.1 of `docs/design/flash-storage.md`). Of all these records, the core reads only the boot record.

A panic of CPU0, an exception of CPU0, and a service interrupt that no longer comes leave a mark of 3 words at `0x01C7F190..0x01C7F19C`: the marker `VBCR`, the cause, and an address. The cause is 1 for a panic, 2 for the lost interrupt, and 3 for an exception. Only an exception has an address, at which CPU0 would have gone on. The next start that creates the instrument clears the mark and puts one number into the status message, with the cause from bit 26 up and the address below, or 2^26 - 1 for a larger one (Section 3.1 of `docs/design/instrument.md`). A reset by the watchdog alone leaves no mark, and neither does a panic of the core. For uniformly random words after a loss of power, the chance that they pass for a mark is 3 in 2^64 (calculated).

These points matter for whoever reads the mark:

- The cause of an exception lies a little before the address, because the address is where CPU0 would have gone on.
- An address inside `vave_exception_entry` means a second exception, which came while CPU0 handled the first one.
- A fault of CPU1 leaves no mark only if it stays on CPU1. If it also reaches CPU0, the mark names an exception of CPU0 at an address that has nothing to do with the fault, such as `0x01C7225C` in the emulator. The words of the fault of CPU1 at `0x01C7F710` therefore come first, and the address counts only if they hold no fault. Each start of CPU1 clears them, so only a read in download mode before that start can show them (Section 10 of `docs/design/flash-gate.md`).
- After a flash, the mark may belong to the image before. It survives failed starts and download mode, and only the creation of the instrument clears it. The address then has to be looked up in that image.

A test build answers the requests `05` and `07` with the commands `06` and `08`. Each answer is as long as the status message. Together they hold the record of the core, the result of the last step, whether the marker of the mailbox is there, and whether a hold has failed.

The glue ignores the commands `15`, `16`, and `18` to `1D` unless the count in the boot record is 0. Otherwise the core would reach its limit early, and a failure would be left over for the next build.

## 11. Checks

### 11.1. Emulator Scenarios

A new mode of `tools/vave-emulator-runner`, run by `just check-device`, boots the images and checks each scenario:

| Scenario | Expected result |
| --- | --- |
| Cold start with zeroed RAM, and with random retained RAM | Normal start, count 1 |
| Boot record of another project, or with a wrong check word | Normal start, count 1 |
| Commands `10`, `12`, `13`, and `14`, one run each, and a processor exception | Watchdog reset within the time of Section 5.3, and the cause in the answer. For `12`, no block is late while the feed runs out. For `13`, `14`, and the exception, the audio output also stops within 20 ms and stays off. After `14` and the exception, the status names the reason, and its mark is gone. After `13`, it names none. |
| Service interrupt that no longer comes | The same as for the exception |
| Commands `10` and `14` during the demo song of command `17` | The same, and the audio output holds only zeros before, during, and after the reset |
| Display that never answers the release build, that stops during the start-up of the test build, and that stops during its song | No reset, no further late block, the keys work, no picture reaches the display, the status message says that it is lost, and the `7D` message leads to download mode |
| Exception causes set before the start | Normal start, and no cause is set after it |
| Command `11` | No reset |
| Command `11` with `14` right behind it | Watchdog reset 2 s later than for `14` alone, because feeding ended during the hold |
| Command `15` | Four watchdog resets, one after the command and one for each failed start, then download mode with reason 2 |
| Command `16` | A watchdog reset, then one more about 13 s later for the start without USB, and count 1 |
| Record lost over a watchdog reset | Download mode with reason 5 |
| Writes to the record have no effect | The answer says so, and the first watchdog reset ends in download mode |
| Write limit over the top of RAM, at the start and again before the `7D` message | Normal start, and download mode with reason 1 |
| Transfer open and bridge busy at the start, and a watchdog that starts only at the third attempt | Normal start, and a processor that stops ends in a watchdog reset |
| First write of the watchdog mode, of the period, or of the enable bit lost, one run each | Normal start, and a processor that stops ends in a watchdog reset |
| Bridge that stays busy, and bridge that loses every write | Download mode with reason 6 |
| Bridge with an open transfer for 400 ms | No feed during the transfer, one within 2 ms after it, and no reset |
| `clear_after_s` passes in a test build, with and without an exchange | Count 0, and count stays 1 |
| `clear_after_s` passes in a release build with no exchange | Count 0 |
| `7D` message whole, split over packets with realtime bytes between, and with the main loop stopped | Download mode with reason 1 |
| `7D` message during an open transfer, and with TIMER4 stopped outside an interrupt | Download mode with reason 1 |
| CPU1 runs before a `7D` message, a missing keep-alive message, REC held, a lost record, and a bridge that stays busy. Each runs with CPU1 idle, overwriting the boot record, and keeping the hardware lock. | Download mode with the reason of each, an intact record, and CPU1 held |
| CPU1 keeps the hardware lock at a start after three failed starts | Download mode with reason 2, and CPU1 held |
| `7D` message when the first two holds of CPU1 are lost | Download mode with reason 1, and CPU1 held |
| `7D` message when no hold of CPU1 has an effect | Download mode with reason 1 in the same time, with CPU1 still running |
| CPU1 runs on through a reset by the watchdog, idle, overwriting the boot record, and keeping the hardware lock | Normal start with count 2 and then download mode with reason 1 on `7D`, or download mode with reason 5 when the record is overwritten, and CPU1 held |
| CPU1 runs an illegal instruction, and only CPU1 takes the exception | No reset, a feed of the watchdog more than 2 s later, and `7D` leads to download mode with reason 1 |
| The same, and CPU0 takes the exception too | Watchdog reset within the time of Section 5.3 |
| `7D` message when the first write that stops the watchdog is lost | Download mode with reason 1 |
| `7D` message when neither reset works | The watchdog resets the chip about 8.2 s after the first request |
| `7F` message, and messages that differ from `7D` in one byte or in length | No reaction |
| No keep-alive message for `keep_alive_s`, and messages in time | Download mode with reason 3, and only the answer |
| REC held for 1 s, and REC tapped | Download mode with reason 4, and a normal start |
| Release build with no host for longer than every time limit | No reset, and count 0 after 30 s |
| Release build with a host that sends no keep-alive message, with a short `clear_after_s` | No reset for 12 s, count 0, and no message to the host |
| Steps 1, 3, and 4 of the test of CPU1, one after the other | Six watchdog resets, and each step passes |
| A step before the count of starts is cleared, and RAM that is lost over the reset of step 1 | No step, and no pass |
| CPU1 never answers, stops when its windows are restored, runs on after a hold, or shows no hold, one run each in step 3 | Its own outcome for each, and no pass |
| CPU1 runs on through the reset of step 4, is held by the bootloader, or stops before the reset | Its own outcome for each, and no pass |
| `7D` message beside the endless work of step 5 | Download mode with reason 1, a record of a CPU1 that ran, and a counter that stands still |
| Endless work without a `7D` message | CPU0 holds CPU1 |
| Command `14` beside the endless work of step 5 | CPU1 held within 1 s, and then a watchdog reset |
| Illegal instruction in step 7 that only CPU1 takes, that both take, or that raises nothing | The fault in the result, directly or after a reset, or a failed step |
| CPU1 renders the synthesizers, never starts for them, or stops during the song, in a test build and in a release build | No reset, bit 2 of the faults in the load report only after a failure, sound of the other tracks in the release build, and download mode with reason 1 on `7D` |
| CPU1 does not answer at the start, and its hold does not read back | A start without the synthesizers |
| CPU1 stops during the song, and its hold does not read back | Watchdog reset, and then a start that plays on both cores |
| Step 8 to its end, with a CPU1 that stops in it, with a `7D` message, with another pause, read mode, or divider of the flash controller, and with a command that stops the main loop | Equal blocks on one core and on both, a job after its deadline, download mode with reason 1, no measurement, and a watchdog reset |
| Every scenario | No change to flash |

In these tests, download mode means that the core first requests the core reset and, 100 ms later, the reset through `PR_PWR`. The emulator ignores the core reset, so the runner records the write to its register. At that write it checks the state that the ROM would find:

- The 16 bytes and the boot record are in RAM.
- USB is disconnected, and interrupts are masked.
- The watchdog, the audio output, CPU1, and the write limit are off, except CPU1 in the scenario in which no hold has an effect. The watchdog was stopped only after the 16 bytes were in RAM.

Six more checks apply to every scenario, because the emulator itself accepts the mistakes that they find:

- Bit 6 of P33 register `0x17` is 0 whenever the watchdog has run for 1 ms, which leaves time for another attempt. The runner sets the bit before the start, because the emulator resets the chip whatever it says [EMU-P33].
- The bridge reads busy twice after each byte, and an access to it in this time is an error.
- In the test build, every word of the memory from which the audio output plays is 0, once a millisecond and also over resets.
- PA2 is driven low whenever the row of REC is read. The runner makes it a high input before the start.
- The write limit and other debug registers accept a write only while the access key is open.
- The writes of a CPU1 hold come in the order of `fm1`: the bus faults are masked, the hold bit is set, the run bit is cleared, and after at least 10 us the bus faults are cleared. The enabled faults and the access key then have the values from before. The runner enables some faults and closes the access when it starts CPU1. No write to the control register of CPU1 is allowed while it is held, and no other bit of it may change.

The runner supplies register `0x100C0`: `0x01` after power-on, and `0x20` after every reset. The unit differs here, because it showed `0x01` after a watchdog reset (Section 4.9 of `docs/research/device-safety.md`). The setting of the exception source in `0x01EEF100` reads as 0. After download mode the runner does not judge the P33 reset cause, because the emulator reports `PR_PWR` there and the chip may not.

The image starts CPU1 for the sound at every start (Section 6.1 of `docs/design/instrument.md`), except at a start that carries out a step of the test. The scenarios that need a CPU1 of their own keep the start of the image without effect. For them, the runner puts a short program into RAM and runs it on the second processor of the emulator, in turns of at most 128 instructions of CPU0. The hold bit stops the program. Section 5 of `docs/design/device-toolchain.md` describes what the runner assumes about CPU1. The run bit always reads 0 and bit 24 always 1, as in every read of a chip that this project found.

The runner decides about each write to RAM in the two scenarios in which writes to the record can fail. They run without the just-in-time compiler, because compiled code writes to RAM directly.

The scenarios run at the same time, one for each processor of the computer. They write short limits into their copies of the image. Checks that need no reset share one start.

The runner computes only what a scenario needs. The core takes its time from the crystal, so the speed of the processor changes only how long the emulation takes:

- The emulated clock is 240 MHz, and an image runs at this speed until it has measured its clock. Then each instruction counts as several cycles, so the image has the speed of a processor with 60 MHz. This is enough for its silence. Songs and quick answers get the full speed, and long waits run at 15 MHz.
- Starts that all fail before the main loop run at 24 MHz.
- While CPU0 has stopped or stands at a jump to itself, the time moves on to the next event of the chip.
- A normal start ends after the main loop has answered, every limit for a path has passed, and the core has fed the watchdog once more.
- The other scenarios that expect no reset end in the same way. After that, no reset can follow from what happened before.

The clock switch measures the speed, so the runner also writes the expected ticks for the emulated clock into the copies (Section 3.4 of `docs/design/clock-and-status.md`). The release build with no host runs with its real parameters.

The emulator accepts one whole SysEx message at a time from its host side. The scenario that splits the `7D` message therefore puts realtime bytes inside the SysEx packets. Host tests of `vave-recovery` cover realtime bytes in packets of their own, with code index number `0xF`.

The runner holds its own copies of the messages, the record layout, and the 16 bytes. A wrong constant in the crate then fails the test. Like the other checks, the mode has self-tests with images that it must reject. Section 8 of `docs/design/device-toolchain.md` lists their faults.

### 11.2. Block

A second check compares the block in the test build with the one in the release build and fails on any difference. It also checks that the table and the parameters are at their addresses, and that the marker, the interface version, the parameters, and the expected ticks of the clock switch have the right values. The recipe then prints the core hash and the dependency hash.

`scripts/recovery-hashes` computes both hashes, and Section 9.1 of `docs/design/device-access.md` says what the dependency hash covers. The self-test of the script changes copies of the repository, and it fails if a compiler flag, a pin, or a feature can change without changing the hash, or if a module that the service interrupt uses can be left off the list.

### 11.3. Flash Code

Of the images that can be flashed, `vave-firmware-store-sector`, `vave-firmware-store`, and `vave-firmware-load` link code that erases or programs flash. The features `flash-storage` and `firmware-update` of `fm1` stay off. `scripts/check-flash-code` fails if the linked file contains the symbol `fm1_storage_ram_transfer` or a non-empty section `.fm1_storage_ram`, which hold the flash routine of `fm1` [BSP-RAM], or the symbol `vave_store_write` or a non-empty section `.vave_write`, which hold that of `vave-hal`. It also fails on a direct constant that reaches the registers of the flash. Other code could compute the address, so the proof lies in the check of the unsafe code, and Section 5.1 of `docs/design/flash-gate.md` says what each check covers. The self-test runs on files that contain these things.

The flash routine of `fm1` checks no address and is an exported symbol [BSP-RAM], so the project has its own driver (`docs/design/flash-storage.md`). The image `vave-store-check` links the whole driver, and it runs in the emulator only. The test build `vave-firmware-store-read` links the routine that reads, and `vave-firmware-store-sector` also the one that writes, limited to one sector. The audible builds `vave-firmware-store` and `vave-firmware-load` link both for the whole store.

### 11.4. What the Emulator Cannot Show

- Entry into download mode, and whether either reset works. The emulator has no ROM, restarts the application after `PR_PWR`, and ignores the core reset (Section 4 of `docs/research/rust-toolchain.md`).
- The bits of both reset causes after each kind of reset. The P33 cause after download mode need not be `0x40` on the chip.
- The real period of the watchdog, and whether the watchdog is off after a reset on the chip.
- Whether RAM keeps its contents over a watchdog reset, and the state of the write limit.
- The memory-copy unit and the CRC that the USB unit stores after received data. The driver of `fm1` needs both, and the emulator has neither, so the runner supplies them (Section 5 of `docs/design/device-toolchain.md`). A copy that fails or takes time does not occur in the tests.
- The need for `csync` before `rti` in the entry of the service interrupt. No check fails without it, because writes arrive at once in the emulator.
- The effect of the CPU1 hold on a CPU1 that accesses more than its mailbox. The runner stops CPU1 at the hold bit by its own rule, and it raises no bus fault when a hold cuts off an access. It checks the order of the writes and not whether the chip needs it. On the unit, holds worked after an endless loop, after the songs, and after a fault.
- The need for `csync` in the hold, and how soon the hold bit reads back. The runner shows a write at once, so it checks only that the core waits.
- Which resets stop CPU1. On the unit, a reset by the watchdog does (Section 2.6 of `docs/research/hardware.md`). The runner holds it after every reset by default, and one scenario lets it run on (Section 4.2 of `docs/design/benchmark.md`).
- Which processor takes the exception for a fault on CPU1. For an illegal instruction on the unit, it is CPU1 alone (Section 2.6 of `docs/research/hardware.md`). The runner has both cases as options.
- How both cores share the caches and the bus, and whether their memory order suffices. Section 2.5.13 of `docs/research/hardware.md` has what the unit showed.
- The wiring of REC. The runner checks the pins and not the key.
- Which faults raise an exception on the chip, and whether one is taken inside the service interrupt. The runner raises one exception while the main loop runs.
- The effect of the CPU clock.

These need a test on the unit. Sections 4.9 to 4.11 of `docs/research/device-safety.md` hold what the bootstrap sessions showed about download mode, the reset causes, the boot record, and CPU1.

## 12. Registers

| Address | Use | Source |
| --- | --- | --- |
| `0x13E08`, `0x13E0C` | Control and data of the P33 bridge | [BSP-POWER] |
| P33 `0x12`, `0x17`, `0x80`, `0xA0` | Reset cause, watchdog mode, watchdog, `PR_PWR` | [BSP-POWER], [BSP-SYS] |
| `0x10000` | Core reset, bit 4 | [MBOOT-SPEC] |
| `0x100C0` | System reset cause, only read | [BSP-POWER], [BSP-SYS] |
| `0x10600` | TIMER2, for the service interrupt | [BSP-TIMER] |
| `0x01C7FE04`, `0x01C7FE18` | Vectors of exceptions and of TIMER2, written by the glue | [BSP-IRQ], [BSP-TIME] |
| `0x01EEF100` | Priority and enabling of the interrupts 0 to 7, of which the glue sets 1 and TIMER2 | [BSP-IRQ], [BSP-TIME] |
| `0x01EEF0D4` | Causes of exceptions, cleared by the glue | [BSP-IRQ] |
| `0x10800` | TIMER4, for all time measurement | [BSP-TIMER] |
| `0x11800`, `0x11804` | USB0 control, both set to 0 to disconnect | [BSP-USB0] |
| `0x12E00` | ALNK0 control, run bit 11 | [BSP-AUDIO] |
| `0x50000` | GPIO bank A | [MBOOT-SPEC] |
| `0x01EEE380` to `0x01EEE38C` | Windows of the addresses from which code may run. The glue reads them. The start of CPU1 opens them and then restores them. | [BSP-GUARD] |
| `0x51000` | USB0 pads, set to `0x0C` to disconnect, which clears the D+ pull-up in bit 6 | [BSP-USB0], [BSP-USB] |
| `0x01EEE004` | CPU1 control: hold bit 1, run bit 3 | [BSP-HOLD], [ISA-APP4] |
| `0x01EEE240`, `0x01EEE348` | Access key and write limit of CPU0 | [BSP-HOLD], [BSP-FLASH] |
| `0x01EEE244` | Faults that both cores share, only read | [BSP-IRQ] |
| `0x01EEE248`, `0x01EEE340` | Clearing and enabling of bus faults, for the CPU1 hold. The glue also clears the shared faults after a start of CPU1. | [BSP-HOLD] |

The access key register toggles, so the core writes `0xE7` only while bit 0 reads 0 [BSP-SYS].

## 13. Open Questions

1. Is the write limit off when the application starts? M-Bootloader 3.1 leaves the first 268 bytes from `0x01C7F000` alone, which is inferred from equal contents before and after it ran (Section 4.7 of `docs/research/device-safety.md`). The core releases the limit before it writes, and the record was written and kept in the first bootstrap session (Section 4.9 of the same document). That does not show the state of the limit before the release.
2. Does the RAM keep its contents over a reset through `PR_PWR` on this unit? The boot record survived a watchdog reset (Section 4.9 of `docs/research/device-safety.md`).
3. Does the watchdog bit of P33 register `0x12` stay set over a core reset? It very probably does. On this unit, the register still named the watchdog at later starts for which `0x100C0` showed a core reset (Section 4.9 of `docs/research/device-safety.md`). On another unit, the register still showed power-on after a core reset, which `0x100C0` did show [RIG], and P33 keeps its voltage settings over such a reset [MBOOT-SPEC]. If the bit stays set, a start with no valid record would enter download mode although no hang came before it.
4. Does the owner accept the limits of 2 s, 5 s, and 1 s, and the message format? Section 11 of `docs/design/device-access.md` asks about the other limits.

## 14. Security Considerations

The threat is a faulty build and not an attacker. Any host on the USB cable can send the `7D` message, and download mode accepts commands from any host. Physical access is out of scope.

- USB bytes are untrusted input. The recognizer compares them with fixed messages, stores at most six, and allocates nothing.
- `vave-recovery-core` and the glue contain unsafe code for registers, retained RAM, and the calls through the table. `vave-recovery` contains none (OD-22 in Section 3 of `docs/design/architecture.md`).
- The core and the glue write no flash and no register outside Section 12, apart from what `fm1` does on their behalf and the registers of the panel (Section 5.2 of `docs/design/instrument.md`). They leave the clock and the voltages alone. The clock switch is a file of its own, with its registers in `docs/design/clock-and-status.md`.
- Faulty firmware can still overwrite the state of the core in RAM or stop the watchdog through P33. A build that hangs only after the count is cleared also never reaches the limit of 3 failed starts. It resets again and again, and the `7D` message works between the resets.
- The firmware copies a part of the code for the sound and the screen into RAM at the start (Section 3.5 of `docs/design/device-toolchain.md`). The core, its glue, the service interrupt, the USB driver, and the copy functions of the compiler stay in the flash. `build.rs` accepts only names from the crates of the sound and of the screen, and `check-ram-code` finds any function of another crate in the section. The copy runs after the core, the watchdog, and the service interrupt have started, so it does not change the time of their start, and the core answers during the copy. `just check-device-ram-code` follows every call from the start to the copy and in the interrupts, and none leads into the section. The check follows calls, jumps, and the end of a function that runs into the next one. Damaged code in RAM can therefore stop the sound and the main loop, but not the `7D` message, the watchdog, or the count of failed starts, unless it writes to the state of the core as described above. Two trials in the emulator changed the copy: in one image it never ended, and in the other it wrote nothing, so the comparison failed. Both reached download mode with the `7D` message 2 s after the start. Without a message, both did so after three resets by the watchdog. In an earlier trial, code of zeros and of endless loops gave the same result, also after the engine had started. The emulator stops at an instruction that it does not know, so no trial shows what random bytes do.
- The core is written from register facts and copies no code. `fm1`, felucca-bsp, M-Bootloader, and fm1-emu have licences that OD-3 allows. evenkeel is under the AGPL and is studied only.

The remaining risk is a hang before `main`, or a fault in the core itself. M-Bootloader is expected to cover it, with a person who switches the unit off and on with REC held. This is inferred, and on the unit only working applications were tried (Sections 4.6 and 4.9 of `docs/research/device-safety.md`). If a build erases the boot area, only the recovery dongle helps, so the check of Section 11.3 matters for every build.

## 15. Operational Considerations

The two recovery crates have no Cargo features. The glue has `recovery-test` of `vave-firmware`, which is off by default (Section 10), and `store-read`, `store-sector`, and `store` for the three builds of Section 11.3. `vave-recovery` builds for the host and for `pi32v2-none`. `vave-recovery-core` runs only on `pi32v2-none`, and the build links it before the firmware that embeds it.

| Failure | Recovery |
| --- | --- |
| The core hash or the dependency hash changes | Hold a new bootstrap session before any unattended flash |
| The answer reports a record that did not read back | The failed-boot counter does not work. Do not flash unattended, and settle open question 1. |
| The unit enters download mode at each start, or an answer reports reason 6 | Tell the owner. The watchdog does not start, and no other function covers a hang with interrupts masked. |
| The answer reports reason 5 | Switch the unit off and on once before you draw conclusions, because the watchdog bit may come from an earlier reset (open question 3). If reason 5 comes back after a new watchdog reset, the boot record does not survive one. Do not flash unattended, and settle open questions 2 and 3. |

## 16. References

All pages were read on 2026-12-22. The fm1-rust files are at d498a7d, <https://github.com/fm1-rust/fm1-rust>. The felucca-bsp files are at c72d40e, <https://github.com/hugelton/felucca-bsp>. No source describes the unit itself. Section 4.9 of `docs/research/device-safety.md` holds what this project measured there.

- [BSP-ACCESS] felucca-bsp, `chip/fm1_flash_access.h` and `tests/flash_test.c`.
- [BSP-AUDIO] fm1-rust, `fm1/src/audio.rs` and `wl82-hal/src/alnk.rs`.
- [BSP-CPU1] fm1-rust, `fm1/src/cpu1/boot.rs`.
- [BSP-FLASH] fm1-rust, `fm1/src/usb_midi/update/flash.rs`.
- [BSP-GUARD] felucca-bsp, `chip/fm1_guard.h`.
- [BSP-HOLD] fm1-rust, `fm1/src/cpu1_hold.rs`.
- [BSP-HWTEST] felucca-bsp, `examples/hwtest/hwtest.c`.
- [BSP-INPUT] felucca-bsp, `boards/fm1/fm1_input.h`.
- [BSP-IRQ] felucca-bsp, `chip/fm1_irq.h`.
- [BSP-LD] fm1-rust, `fm1/runtime/fm1.ld` and `fm1/runtime/crt0.S`.
- [BSP-LIB] fm1-rust, `fm1/src/lib.rs`.
- [BSP-MIDI] fm1-rust, `fm1/src/usb_midi.rs` and `fm1/src/usb_midi/log.rs`.
- [BSP-POWER] fm1-rust, `fm1/src/power.rs`.
- [BSP-RAM] fm1-rust, `fm1/src/storage/chip/ram.rs`.
- [BSP-STOP] felucca-bsp, `chip/fm1_cpu1_stop.h`.
- [BSP-SYS] felucca-bsp, `chip/fm1_sys.h`.
- [BSP-TIME] fm1-rust, `fm1/src/time.rs`.
- [BSP-TIMER] fm1-rust, `wl82-hal/src/timer.rs` and `wl82-pac/src/generated.rs`.
- [BSP-USB] felucca-bsp, `chip/usb.c` and `chip/fm1_usb.h`.
- [BSP-USB0] fm1-rust, `fm1/src/usb.rs`.
- [BSP-WINDOW] fm1-rust, `docs/usb-dma/window.md`.
- [EMU-P33] fm1-emu, `crates/fm1-soc/src/p33.rs`, at c782d1e, <https://github.com/joakimeriksson/fm1-emu>.
- [EVENKEEL] evenkeel-fm1, `firmware/main.c`, <https://github.com/BestChickCorea/evenkeel-fm1>.
- [ISA-APP4] pi32v2-isa, `hw/fm1-2026-10-24-app4/README.md` and `observations.json`, at 705af5e, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-BOOT] pi32v2-isa, `hw/fm1-2026-11-14-bootprobe/README.md`, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-RECORDS] pi32v2-isa, `hw/fm1-2026-11-14-bootprobe/record-stock-uboot-015.bin` and `record-m-bootloader-2.3.bin`, offset `0x3C4`, at 705af5e, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MBOOT-SPEC] M-Bootloader, `docs/SPEC.md`, Sections 2, 3.1, 4, and 8, <https://github.com/jvitkauskas/m-bootloader>.
- [RIG] matryoshka, `docs/measurements/2026-11-09-rig-experiments.json`, entry `aot-ram`, <https://github.com/glvno/matryoshka>.
- [WIKI-DEBUG] FM-1 wiki, `docs/Debugging.md`, <https://github.com/fm1-dev/wiki>.
