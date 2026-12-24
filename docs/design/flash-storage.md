# Flash Storage

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | The flash part of the planned crate `vave-hal`, which implements the interface `ProjectFlash` of `vave-project` |

## Abstract

The project store saves projects through an interface that nothing implements for the real flash. This document proposes the driver behind it: how it erases and programs the flash from which the firmware itself runs, which limits keep it away from the bootloader, the firmware, and the data of the unit, what the emulator tests, and which measurements only the unit can give. It covers saving while playback is stopped, and no code for it exists.

## 1. Introduction

Everything here is a proposal, except where it cites an owner decision. The owner decided that the firmware saves only on request and only while playback is stopped (OD-59 in Section 3 of `docs/design/architecture.md`).

`docs/design/project-format.md` specifies what is stored, the order of the writes, and the interface. Its Section 7.7 lists the duties of the hardware layer. This document says how the driver meets them.

These are out of scope: saving during playback, samples that arrive over USB, settings of the unit that belong to no project, and the update path of `fm1`.

No source reports that the storage driver of `fm1` has run on an FM-1. Its own documentation says that it has been exercised in emulation, and that the times and the contents after a restart still have to be measured there [RUST-STORAGE].

## 2. Terminology

- store: Flash `0xC8000..0xDC000`, the only range that the running firmware may erase or program (Section 9.2 of `docs/design/device-access.md`). It holds 5 flash places of 16 KiB.
- window: The addresses from `0x02000000`, through which the processors read flash. Flash address `a` appears at `0x02000000 + a - 0x4000`.
- controller: The unit of the chip that serves the window, called SFC in the sources.
- plain range: The part of the window that the controller does not descramble.
- raw transfer: A command that the processor sends to the flash chip byte by byte over SPI0, while the controller is off.
- RAM routine: The one function that sends commands to the flash chip. It is in RAM only during a save.
- standstill: The state in which the audio buffers hold only zeros and CPU1 does not use flash.
- volatile write: A write of the status register of the flash chip after the command `50`. It lasts until the power goes off or the chip is reset.

## 3. What the Sources Establish

### 3.1. Erasing and Programming

The flash chip cannot be read while it erases or programs. The controller is therefore off from the first command until the chip reports that it is ready, and any instruction or constant that is fetched from the window in that time is wrong [WIKI-FLASH] [BSP-FLASH]. These facts come from code or data sheets:

| Fact | Source |
| --- | --- |
| CPU0 takes the flash pins from the controller, sends the commands over SPI0, and gives the pins back. Both known drivers use the same registers (Section 9). | [RUST-RAM] [BSP-FLASH] |
| Code, constants, buffers, and the stack must be in RAM. A loop can become a call into flash through the compiler, so the linked code has to be checked. | [RUST-RAM] [WIKI-FLASH] |
| Both gates of the interrupts, bits 8 and 9 of `icfg`, must be closed. Bit 8 alone lets interrupts of priority 7 through. | [BSP-ACCESS] |
| CPU1 must be held, or wait in a loop in RAM. | [RUST-RAM] [BSP-FLASH-DOC] |
| The driver must not turn the controller on again while the chip is busy. An older version of felucca-bsp did so after a timeout, and the processor then ran whatever the bus returned. | [WIKI-FLASH] [BSP-WAIT] |
| An erase or program needs the command `06` first. The chip ignores an erase or program without it. | [UC25HQ80], Sections 8, 9.17, and 9.21 |
| Data beyond the end of a page wraps to the start of the same page. | [UC25HQ80], Section 9.21 |

### 3.2. Times

The unit has the chip UC25HQ80 (Section 4.2 of `docs/research/hardware.md`). The measured erase times that were found come from units with the other chip, the P25Q80. No measurement was found that names the chip of this unit.

| Operation | Measured on other units | Data sheet of the UC25HQ80, typical and maximum |
| --- | --- | --- |
| Erase a sector of 4 KiB | 17 to 18 ms, with the P25Q80 [WIKI-FLASH] | 7 and 10 ms |
| Program a page of 256 bytes | 1.70 ms, with no chip named [WIKI-FLASH] | 1.5 and 3 ms |

The measured erase of the P25Q80 took twice its typical value, so the data sheet of the UC25HQ80 is no safe basis for this unit either. Until the unit has been measured, the design counts with 20 ms for an erase and 3 ms for a page. These are the maximum values of the data sheet of the P25Q80H, and larger than or equal to those of the UC25HQ80 (Section 7.7 of `docs/design/project-format.md` lists both).

### 3.3. Reading What Was Written

Two facts affect the function `bytes`, which returns a slice of the window.

- **Descrambling.** The controller descrambles what the processors read through the window with the key of the chip, because packages are stored scrambled. Data that the driver writes as plain bytes would read as noise. The controller has registers for one range that it leaves alone, and felucca-bsp sets them once at the start [BSP-FLASH]. The specification of M-Bootloader says that its boot flow does not need these registers [MBOOT-SPEC], so the firmware has to set them itself.
- **Cache.** The window is read through the cache, so old lines have to be discarded after a write. felucca-bsp uses the instruction `flushinv` on each 32 bytes [BSP-FLASH]. The assembler of the pinned toolchain accepts the instruction (checked by this project on 2026-12-24).

The driver of `fm1` avoids both, because it reads its records back with raw transfers only [RUST-RAM].

### 3.4. Audio and USB

The audio DMA goes on while interrupts are masked and repeats its last buffer. The sources therefore advise zeros in the buffer before the first erase [WIKI-FLASH] [BSP-FLASH]. A block lasts 2.9 ms, so an erase of 20 ms covers about 7 blocks (calculated).

USB is polled by the 1 kHz service interrupt, which does not run in that time either. With erases in slices of about 1 ms, a USB audio recording on another unit had 634 breaks in 8.9 s [WIKI-FLASH]. USB MIDI messages should only arrive later, because the USB unit answers "not ready" by itself (inferred).

## 4. Driver

### 4.1. Choice

This project writes its own RAM routine. The alternatives were these:

| Alternative | Why not |
| --- | --- |
| The storage of `fm1` as it is | Its records have another format, and its RAM routine takes any address and is an exported symbol (SAFE-19 of `docs/design/device-access.md`). It neither sets the plain range nor discards cache lines. It also judges whether CPU1 runs by the run bit, unless CPU1 has answered its own start code. That bit reads 0 on an FM-1 while CPU1 works (Section 8 of `docs/design/recovery-core.md`). |
| A fork of `fm1` | The whole crate would have to follow upstream by hand for one routine |
| The C code of felucca-bsp | It needs a C compiler in the build. It is under MPL-2.0, so reusing it would be allowed. |

The routine is written from the facts of Section 3 and the registers of Section 9. If code of `fm1` or felucca-bsp is taken over, its notice and licence stay with it (Section 2 of `docs/research/prior-art.md`). Nothing comes from firmware under GPL-3.0-only.

### 4.2. Structure

| Part | Content | Runs on |
| --- | --- | --- |
| `vave-hal`, module `store_range` | The range of the store, the compile-time checks, and the calculation of an address from a place and a sector or page. No unsafe code. | Host and device |
| `vave-hal`, module `flash` | The RAM routine, the checks at the start, and `StoreFlash`, which implements `ProjectFlash` | Device |
| Glue in `vave-firmware` | Stops playback, brings about the standstill, and calls the steps of a save | Device |

`StoreFlash` is created once from the finished board. It is neither `Clone` nor `Copy`, because two of them would allow two stores.

### 4.3. One Operation

`erase` and `program` each perform one operation:

1. Make the checks of Section 5.3. If one fails, return `FlashError` without a command to the chip.
2. Copy the page to a buffer in RAM, for `program`.
3. Call the RAM routine through a pointer, because RAM is too far away for a normal call [RUST-RAM].
4. In the routine, close both gates of the interrupts. Then check again what could have changed since step 1 (Section 5.3).
5. Wait until the cache and the controller are idle. Save the registers, turn the controller off, and take the pins.
6. Calculate the address, and compare it with the range of the store. Only then send `06`, and read the status. If the chip is busy or did not accept `06`, send `04` and go to step 10 with an error.
7. Send `20` with the address, or `02` with the address and the page.
8. Read the status until the chip is ready. Then send `04`, so that no permission to write remains.
9. Discard the cache lines of the sector or page.
10. Restore the registers and the pins. Write the saved control word of the controller, which turns it on, and read it back without the busy bit. Repeat this at most 3 times until both are equal. Then open the gates as they were.

Every wait ends after a time by TIMER4 and also after a fixed number of polls, because TIMER4 could have stopped. This holds for the cache, the controller, each byte of SPI0, the status, and the waits after an error.

What an error leads to depends on whether the chip can have started an operation. The first byte of step 7 is the border:

| Error | Before step 7 | From step 7 on |
| --- | --- | --- |
| SPI0 does not finish a byte | Set chip select high, restore the registers, turn the controller on, and return an error. No reset. | Set chip select high, send nothing more, wait 2 s, and reset the cores |
| The chip stays busy, and SPI0 works | The same as above. No operation of this driver is running. | At the limit, send `66` and `99`, wait 20 ms, and reset the cores |

- `66` and `99` go over the same bus as every other command, so they cannot help when SPI0 has failed. `fm1` also only waits and resets in this case [RUST-RAM].
- An error before step 7 does not reset the cores. The one exception is a control word that is still wrong after 3 attempts in step 10, because no code in flash can run then. The raw reads at the start take the same path, and a lasting fault of SPI0 would otherwise lead to download mode after 3 starts, although the firmware works without storage.
- Part of a page can be programmed if SPI0 fails in the middle of step 7, because the chip starts when chip select goes high after a whole byte (Section 9 of [UC25HQ80]). The error therefore counts as a started operation.
- After any error of SPI0, the firmware makes no further operation until the next start. If the chip had accepted `06` before, it still waits for an erase or program, but none follows.
- The routine never turns the controller on while an operation of this driver may be running.

The limits are 2 s for an erase and 50 ms for a page, as in felucca-bsp [BSP-WAIT]. The 20 ms after `99` are also its choice. It gives up to 12 ms as the recovery time of common flash chips after an interrupted erase, and states that the P25Q80 has both commands [BSP-FLASH]. The data sheet of the UC25HQ80 describes `66` and `99` and gives 40 us (Section 9.37 and page 53).

Interrupts are masked for about 20 ms in a normal erase and for about 3 ms in a page. The transfer of a page adds about 0.2 ms at 13.3 MHz (calculated). The longest masked time is about 4 s: SPI0 fails just before the limit of 2 s, and the routine waits 2 s more. The watchdog expires after 8 s, and Section 5.3 allows an operation only if the last feed is at most 0.5 s old. It therefore does not cut a wait short (calculated from Section 5 of `docs/design/recovery-core.md`).

After a reset of the cores, the store finds an interrupted save at the next start, which Section 7.3 of `docs/design/project-format.md` covers. The count of failed starts is 0 once the firmware has run for 30 s, so one such reset does not lead to download mode.

### 4.4. Reading

`bytes` returns a slice of the window. At the start, the driver sets the plain range to exactly the store, with interrupts masked, and discards the cache lines of the store. The rest of the window stays descrambled, because the code of the firmware lies there.

The named fallback is raw reading. The firmware uses it if U5 or U9 of Section 7.2 fails. The driver then copies one place of 16 KiB to a buffer in RAM with raw transfers, and `bytes` returns that buffer. It needs no plain range and no `flushinv`, but it has a price:

- Each transfer stops both cores, so a project cannot load beside playback, and loading needs a standstill too.
- The buffer takes 16 KiB of RAM, and `bytes` needs `&mut self`, which changes the interface in Section 7.7 of `docs/design/project-format.md`.

Only CPU0 reads the store. Whether `flushinv` on CPU0 also discards the lines that CPU1 uses is unknown, and this rule makes the question irrelevant.

### 4.5. Standstill

The glue brings about the standstill before the first step of a save or a deletion, and ends it after the last one:

1. Stop playback, fade the output out, and end all voices and tails.
2. Let CPU1 finish its job, and give it no new one. CPU1 closes both gates of its own interrupts, waits in a loop in RAM, and says so with an exact word in shared RAM. CPU0 waits at most 5 ms for it.
3. Fill both halves of the audio buffer with zeros, and let the audio interrupt go on with zeros.
4. Wait until no DMA reads from the window. The memory-copy unit has to be idle, and the DMA of the audio output, the screen, and USB may use only addresses in RAM.

`fm1` has a protocol for step 2, which clears late answers and lets CPU1 go only after the controller is on again [RUST-RAM]. The driver follows its rules. It takes CPU1 as absent only if the hold bit, bit 1 of `0x01EEE004`, reads 1.

Some units misread bit 21 when CPU1 restores a register from RAM [RUST-RAM]. The loop of CPU1 therefore creates its constants where it uses them, keeps no pointer on the stack, and leaves only at an exact zero. On CPU0, step 10 of Section 4.3 compares the control register of the controller with the saved word because of this, although the source reports it only for CPU1.

No image may both start CPU1 and link the writing commands until U11 of Section 7.2 has passed. A check of the build refuses the combination.

Between two steps, the main loop draws the progress and polls the controls. The service interrupt also runs there and feeds the watchdog. The longest pause is one step that erases sector 0, with 23 ms by the times of Section 3.2 (calculated).

Loading and scanning only read the window. They need no standstill.

### 4.6. The Routine in RAM

The routine is linked for an address in RAM, and its bytes are stored in flash. It is in RAM only during a save or a deletion:

1. After the standstill, the driver copies it to a reserved buffer and compares each word with the original.
2. It runs, once for each erase or page.
3. After the last step, or after an error, the driver overwrites the buffer with zeros.

Outside a save, a wild jump therefore finds no code that sends `06`. The checks at the start use a second, smaller routine, which holds only the reading commands and is copied and removed in the same way. felucca-bsp also runs code that it copies to RAM while the firmware runs [BSP-GUARD].

### 4.7. Exceptions

The entry of exceptions in `vector.rs` lies in flash today. While the controller is off, an exception would jump into the window and run whatever the bus returns. The entry therefore moves to RAM for good, so vector 1 always points there. It stays as it is: it masks interrupts and waits for the watchdog, without a stack.

If the exception happens during an erase, the chip finishes the erase while the entry waits. At least 7.5 s remain until the watchdog resets the cores, because the last feed is at most 0.5 s old (calculated).

## 5. Limits in Code

A wrong address must never reach the boot area, the firmware, or the unit data. The checks are independent of each other, so that one mistake is not enough.

### 5.1. When Compiling and Linking

| Check | Stops |
| --- | --- |
| Constant assertions: the store begins and ends on a sector, lies inside `0x04000..0xDC000`, has exactly 5 places of 16 KiB, and does not touch the boot area, `0xE0000..0xE5000`, `0xE8000..0xEA000`, or `0xFF000..0x100000` | A wrong constant |
| The interface knows only a place, a sector, and a page, each a type with a fixed range. No function takes an address. | A wrong caller |
| The linker refuses an image whose last byte, with the initial values of the data, lies at or above `0xC8000` | Firmware or samples that reach into the store |
| The gate refuses a package that ends above `0xC8000`. Today it allows `0xDC000` (Section 14 of `docs/design/project-format.md`). | A flash that overwrites projects |
| `check-flash-code` accepts exactly one flash routine, the one of this driver, and only in images that declare it. It still refuses that of `fm1`. | A second way to the flash |
| A check follows every path through the linked routine. It refuses a call, a jump, or a constant outside RAM. | Code that the compiler moved to flash |
| A build that only reads the flash leaves the writing commands out by conditional compilation. The log of commands in the emulator shows that it sends none (Section 6.2). | A stage B that could write |

Two obvious checks are missing here, because they cannot be built. A search of the linked code for the numbers `06`, `20`, and `02` finds them in many other places, as lengths and offsets. A search for every store to SPI0 fails because an address can be calculated while the firmware runs.

### 5.2. At the Start

These checks run once and only read. If one fails, the firmware goes on without storage, says so on the screen, and sends no `06` until the next start:

1. The identifier of the flash chip is the one in the attestation, `0xB36014` for this unit. The builds of the stages in Section 7.1 accept no other. Whether later builds also accept `0x856014` is decided when a unit with that chip has been measured.
2. The controller is on, its read mode is one of 0 to 3, and its base is `0x4000`. In a continuous read mode, the chip could take a command for an address [RUST-RAM].
3. The header of the installed application gives a size that ends below `0xC8000`. `fm1` makes the same check for its own partition [RUST-PARTITION].
4. No protection bit of the chip covers the store. The chip would ignore an erase without an error (note 2 of Table 6.1 in [UC25HQ80]).
5. TIMER4 counts, because every time limit depends on it.
6. The first page of each place reads the same through the window as with raw transfers. This finds a wrong plain range, a wrong base, and a wrong cache state at once.

The raw transfers of checks 1, 4, and 6 stop both cores for a short time, so they run before CPU1 and the audio start. An error in them turns the storage off and never resets the cores (Section 4.3).

### 5.3. Before Each Operation

| Check | Where |
| --- | --- |
| The checks of the start have passed | Before the RAM routine |
| The battery count is at least 565 and at most 10 s old (Section 5.6) | Before the RAM routine |
| The RAM routine equals its original in flash, word by word | Before the RAM routine, because the original is unreadable later |
| The main loop, the audio path, and the USB poll have each reported progress in the last 250 ms | Before the RAM routine |
| The last feed of the watchdog is at most 0.5 s old | Before the RAM routine, and again in it after the gates are closed |
| Both halves of the audio buffer hold only zeros | Before the RAM routine, and again in it after the gates are closed, because an interrupt could have written a block between the two |
| The caller runs on CPU0, both gates are closed, and CPU1 is held or has answered | In the RAM routine |
| The memory-copy unit is idle | In the RAM routine |
| Vector 1 points to the entry in RAM | In the RAM routine |
| The address, calculated in the routine from place and sector or page, lies in the store. An erase begins on a sector, and a program covers one whole page. | In the RAM routine, before `06` |
| The chip is idle and has accepted `06` | In the RAM routine, before the erase or program |

The two rows about progress and the watchdog close a gap. The recovery core stops feeding the watchdog when a path has made no progress for 2 s. If the audio path died some seconds ago, the watchdog could otherwise expire in the middle of an erase. The recovery core has to publish the time of its last feed and the age of each report for this, which changes the core hash (Section 7.1).

The bounds of the store are constants inside the instructions of the routine. A table in RAM could be overwritten, and one in flash cannot be read at that moment.

The routine sends only the commands `9F`, `05`, `35`, `03`, `06`, `04`, `20`, `02`, `66`, and `99`, and `50` and `01` if the owner accepts Section 5.4. It holds no command that erases more than a sector.

### 5.4. Protection Bits of the Chip

The boot area is the one part that REC cannot bring back, because M-Bootloader itself lies there. The UC25HQ80 can refuse writes to it. The setting `BP4` to `BP0` = `11011` with `CMP` = 0 protects exactly `0x00000..0x04000` (Table 6.0 of [UC25HQ80]). The chip then ignores an erase or program there.

This document recommends the protection, as a volatile write and only during a save (question 3). The steps are these:

1. Before the first operation of a save, read both status registers. Go on only if they hold the values that U4 found on this unit. The first may also be `6C`, which is left when the cores were reset during a save.
2. Send `50`, and then `01` with the single byte `6C`.
3. Read both registers again. The first has to be `6C`, and the second has to be unchanged. Otherwise, send `66` and `99`, which bring back the stored settings, and return an error.
4. After the last operation, write the value that U4 found in the first register back in the same way.

These objections do not hold:

| Objection | What the sources say |
| --- | --- |
| M-Flasher could fail to write until someone switches the unit off. | The setting leaves the application area free. M-Bootloader also clears the protection bits itself with `06` and `01` before it erases or programs [MBOOT-FLASH] [MBOOT-SPEC]. |
| The setting survives a reset of the cores. | It ends when the power goes off, and after `66` and `99` (Sections 9.3 and 9.37 of [UC25HQ80]). |
| The same registers hold bits that can be written only once, and the bit for the four-line read mode. | `LB1` to `LB3` and `QE` are in the second register. The single byte reaches only the first one, which holds `SRP0` and the protection bits. |
| It does not cover the unit data. | That is still so. The backup can restore the unit data, but only the boot area is needed for REC. |

The data sheet leaves these points open:

- It allows `01` with one or with two bytes, and does not say whether one byte leaves the second register as it is. If it cleared `QE`, the controller could not read in the four-line mode. Step 3 finds this while the controller is still off.
- It calls `LB1` to `LB3` "One Time Program", and does not say whether `50` with two bytes can set them for good. This driver never sends the second byte, so the question does not arise. If they were set, only the three security registers of 256 bytes would be locked.
- Whether the variant of the chip on this unit behaves like the data sheet. U15 tests it with a range that does not include the boot area.

The protection costs two more commands in the routine. After `06` instead of `50`, `01` would write the settings for good. A protected boot area could then still be read, so the unit would start, and M-Bootloader would clear the bits before its next write.

The alternatives are protection from the start until the power goes off, and none. The first also covers faults outside a save, but there no routine that sends `06` is in RAM (Section 4.6), and it writes the register at every start. The second leaves the comparison of the address in the routine as the only barrier in front of the boot area.

### 5.5. What Remains

- **Other code.** A fault can still write to the registers of SPI0, or jump into the RAM routine behind its check during a save. The debug unit may help. felucca-bsp sets ranges that CPU0 cannot write, and ranges outside which it cannot fetch instructions, and each violation raises an exception [BSP-GUARD]. Whether such a range can cover the registers of SPI0 at `0x11C00` is not known, and U16 asks it. CPU1 is not covered by the write ranges that the source sets.
- **Resets during an operation.** The checks of Section 5.3 keep the watchdog away for a normal operation. A cut of the power, a voltage drop, or a watchdog whose real period is much shorter than 8 s can still hit one. The period on this unit has not been measured.
- **A fault on the bus.** A wrong bit in the address after the comparison goes to the chip unseen. With the protection of Section 5.4, such a command cannot reach the boot area.
- **The boot area.** The backups, M-Bootloader, and REC at power-on remain the answer to a damaged application. REC does not help if the boot area itself is damaged.

### 5.6. Battery

Section 7.3 of `docs/design/project-format.md` asks for a battery count below which the firmware does not save, and no measurement gives it. Until then, the limit is 565, the value that the gate uses for a flash (Section 8.1 of `docs/design/device-access.md`). It applies before the first operation of a save, and it applies from stage C on.

The builds of the stages in Section 7.1 also refuse without a reading from the last 10 s. This is stricter than Section 7.3 of `docs/design/project-format.md`, which lets a finished firmware save without a reading.

## 6. Tests

### 6.1. On the Host

- Every place with every sector and every page gives an address in the store, each address occurs once, and together they cover the store.
- The tests of `vave-project` run with a simulated chip that knows the commands. It refuses a command without `06`, wraps inside a page, and stays busy for a time.

### 6.2. In the Emulator

The emulator of `fm1-emu` has a model of the flash chip. Four things are missing, and the runner has to add them, because a wrong driver would otherwise pass:

| Missing in the emulator | Added by the runner |
| --- | --- |
| Erase and program take no time, and the status never says busy | A busy time, also one that never ends |
| A raw image has no key, so the window shows plain bytes everywhere | A key, so that a missing plain range gives noise |
| `flushinv` does nothing, and a write appears in the window at once | A record of the discarded lines, compared with the lines written |
| Data beyond the end of a page goes on into the next page | A failure for any program that crosses a page |

The runner rejects every write to `0x40200` today, because it is on its list of clock and power registers. It has to allow the writes of the RAM routine, and only those.

The checks are these:

1. **Commands.** The runner keeps a log of every byte that goes to the flash chip. It fails on a command that Section 5.3 does not name, on an address of an erase or program outside the store, and on an erase or program without the steps of Section 4.3. For a build that only reads, the log of every scenario has to be free of `06`, `20`, `02`, `50`, and `01`.
2. **Wrong addresses.** The runner calls the linked RAM routine directly with every place, sector, and page number from 0 to 255 and with random words. It expects no `06` for a value outside the ranges.
3. **Controller off.** From the moment the controller is off, every fetch and read has to come from RAM, and interrupts have to be masked. The check of the clock switch already works in this way. An exception raised at that moment has to end in the entry in RAM.
4. **Pattern.** The flash outside the store holds a pattern. After every scenario it must be unchanged. This is the row "Only the store is written" of `docs/design/flash-gate.md`.
5. **Start.** With an unknown chip, another base, a continuous read mode, a set protection bit, a stopped TIMER4, or an application that is too large, the image sends no `06` and still runs. The same holds for an SPI0 that never finishes a byte, over more than 3 starts and without a reset or download mode.
6. **Refusals.** No `06` follows with sound in the audio buffer, a CPU1 that does not answer, a busy memory-copy unit, a RAM routine with one changed bit, a low or missing battery count, or a vector 1 that points to flash. An interrupt that writes sound into the buffer just before the gates close has to be found too.
7. **Dead audio path.** The audio reports stop, and a save is asked for at every multiple of 50 ms after that, until the watchdog expires. No watchdog reset may fall between the start of an operation and the end of it.
8. **Faults after the start of an operation.** A chip that stays busy leads to `66`, `99`, and the reset. An SPI0 that fails at each byte of step 7 or during the status leads to chip select high, the wait, and the reset. Neither may lead to a fetch from flash. The waits also have to end with a stopped TIMER4.
9. **Routine in RAM.** Before the first step of a save and after the last one, also after an error, the buffer of the routine holds only zeros.
10. **Protection.** The chip follows Table 6.0 of [UC25HQ80] and volatile writes. During every operation the boot area is protected, and after the save the first register has its old value. In a variant where one byte clears `QE`, the driver has to end with an error before the controller is on.
11. **Whole store.** The firmware saves, deletes, and loads projects over many restarts. The emulator cuts the power at each erase and each program in turn, and the store has to load the old or the new version.

### 6.3. What the Emulator Cannot Show

- The real times, and whether the chip accepts the commands at this speed of SPI0.
- Whether `flushinv` discards what it should, and whether CPU1 has a cache of its own.
- Whether the plain range works as the sources say, with the key and the bootloader of this unit.
- What a cut of the power leaves in the cells of the chip.
- What a listener hears, and what a USB host does during the pauses.

## 7. Questions for the Unit

### 7.1. Order

Storage follows in stages, and each needs the result of the one before:

| Stage | Build | Writes flash |
| --- | --- | --- |
| A | The first image of the bootstrap session, which also reports a few registers | No |
| B | A test build whose routine holds only the reading commands, by conditional compilation (Section 5.1) | No |
| C | A test build whose store is the single sector `0xD5000..0xD6000` | One sector |
| D | A test build with the whole driver and the project store | The store |
| E | An audible build with the driver of stage D. The owner approves it and is present, as for every audible build. They save after loud playback and listen for clicks. | The store |

Every stage follows the rules of `docs/design/device-access.md`: the gate, nothing connected except the USB host, and a charged battery. The builds of stages A to D are silent. For the first run of stage C and of stage D, the owner approves the build and is present (proposal, question 1). After each stage, M-Flasher reads the whole flash, and everything outside the installed package and the store has to equal the backup.

**The sector of stage C.** M-Flasher has already written and restored the sector `0xD0000` on the unit (Section 4.6 of `docs/research/device-safety.md`). It is still the wrong choice for the first erase by this driver. The routine sends an address as three bytes, and the chip has 1 MiB, so it probably ignores the upper four bits of the first byte (inferred). The table shows where an erase of a sector would go (calculated):

| Fault in the address bytes | With `0D 00 00` | With `0D 50 00` |
| --- | --- | --- |
| None | `0xD0000` | `0xD5000` |
| Order reversed | `0x00000`, the boot area | `0x05000`, the application |
| First byte sent as 0 | `0x00000`, the boot area | `0x05000`, the application |
| Middle byte sent as 0 | `0xD0000` | `0xD0000`, in the store |
| First two bytes swapped | `0x00000`, the boot area | `0x00000`, the boot area |
| First byte lost, and a 0 follows | `0x00000`, the boot area | `0x00000`, the boot area |

REC can bring back a damaged application, but not the boot area. No sector of the store avoids the last two rows, because the lower four bits of the middle byte are 0 for each sector. The choice of the sector is therefore only one barrier. The others are the test of the address code in stage B and the protection of Section 5.4.

**Conditions for stage C.** All of these have to be met:

1. Stage B has read areas with known and different content, through the same address code that stage C uses. The areas are a sector at `0x04000`, one in the middle of the installed package, one in the boot area, and three ranges of 4 KiB whose start addresses have three different bytes that are not 0. The unit answers with a CRC for each. The recovery computer calculates the same CRCs from the package and the backup, and all have to match. Only a CRC of the boot area leaves the unit, because the area holds the key of the chip.
2. U3 to U6 have the expected results, and the identifier of the chip is the attested one.
3. The battery limit of Section 5.6 is built in, and the status message shows a count above it.
4. If the owner accepts Section 5.4, U15 has passed. It is the first thing that stage C does.

**Bootstrap sessions.** Stages B to D need no new bootstrap session only if every hook is already in the first image, because `main.rs`, `status.rs`, `vector.rs`, and the recovery core decide the two hashes. These hooks have to be in the image before the first bootstrap session:

- The entry of exceptions in RAM (Section 4.7)
- The time of the last feed and the age of the reports, published by the recovery core (Section 5.3)
- The call of the storage module from the main loop, and the messages of Section 7.3
- The Cargo features, and the names of the builds of stages B to E in `scripts/device-build`

Every hook that comes later costs one more bootstrap session.

**Gate.** The other direction is more dangerous. With the hooks in place, turning the feature on changes neither hash. A build that writes flash could then be flashed unattended with an old attestation. A trial on 2026-12-24 confirmed this in a throwaway copy of the repository, without the unit:

| Change after the first image | Core hash | Dependency hash | `check-flash-code` |
| --- | --- | --- | --- |
| The declared feature `flash-store` is turned on, and its module now erases `0xD5000` through SPI0 | Unchanged | Unchanged | Accepts it |
| No feature, but `tone.rs`, which is not on the dependency list, erases the same sector | Unchanged | Unchanged | Accepts it |

For the second row, the checks of the gate that run an image or read one in the emulator were run too. If the code waits for 2,000,000,000 audio blocks, all of them pass: silence, tone, the comparison of the recovery core, and the 103 recovery scenarios. If it waits for 20 blocks, silence, tone, and recovery reject the image at its first write to `0x40200`. The emulator therefore finds such code only when a scenario reaches it. The trial does not show that the code would erase the sector, because the emulator stopped it before that.

The second row concerns the gate that exists today. No unattended flash is possible now, because there is no attestation. These changes to the gate are proposed, and they have to come before the second part of the attestation is written:

1. The features of each build become part of its description, and the gate reads them from the build and not from its name.
2. A third hash, the storage hash, covers the sources of the driver, of the storage module, and of `vave-project`. The attestation gets an entry of its own for it, with the date of the stage that it passed. The gate refuses every build that has the feature `flash-store` and no matching entry.
3. The gate refuses unsafe code in a module of `vave-firmware` that is neither on the dependency list nor covered by the storage hash. Safe code cannot write to a register, and the crates that hold no unsafe code need no check.
4. `check-flash-code` also accepts the routine of this driver only in a build with the feature (Section 5.1).

### 7.2. Measurements

| Number | Question | Measurement | Stage |
| --- | --- | --- | --- |
| U1 | In which state does M-Bootloader 3.1 leave the controller? | Read `0x40200`, `0x40204`, `0x4020C`, and `0x40300`, and send the values in a status message | A |
| U2 | Does the window descramble the store before the plain range is set? | Read a blank sector through the window. `FF` means plain, and noise means descrambled. | A |
| U3 | Does SPI0 work after the switch to 320 MHz? | Read the identifier 1,000 times, and count the answers that differ | B |
| U4 | Are protection bits set? | Read both status registers | B |
| U5 | Does the plain range work? | Set it, and compare the store through the window with raw transfers | B |
| U6 | How long does a raw read of 256 bytes stop both cores? | TIMER4 before and after | B |
| U7 | How long does an erase take on this chip, and how long are interrupts masked at most? | 20 erases of the sector with TIMER4, both when blank and when programmed, and the time from closing to opening the gates. The chip is rated for 100,000 erases. | C |
| U8 | How long does a page take? | 16 pages with TIMER4, and then zeros over the same pages, which the store relies on | C |
| U9 | Is `flushinv` needed, and does it work? | Read the sector through the window before a write, after it without `flushinv`, and after `flushinv`. Compare each with a raw read. | C |
| U10 | Do the audio output and USB survive the pause? | Count missed blocks, and exchange a keep-alive message after each erase | C |
| U11 | Does CPU1 stop and go on? | 1,000 raw reads with a running CPU1 that checks its own work. This needs an image that starts CPU1. It is a condition for any image that starts CPU1 and writes flash (Section 4.5). | B, later |
| U12 | How long does a whole save take, and its longest step? | Save the usual and the largest project | D |
| U13 | Does a project survive a restart and a watchdog reset between two steps? | Reset with a test command after each step, and load | D |
| U14 | Does it survive a cut of the power during a write? | The owner switches the unit off during a save. Only the store is being written then. This comes last and only if the owner wants it (question 2). | D |
| U15 | Does the volatile protection work, and does one byte leave the second register as it is? | Protect `0xC0000..0x100000` with `50`, `01`, and `0C`. Read both registers, program a page of the blank test sector, and check that it is still blank. Then restore the register. The boot area takes no part. | C, first |
| U16 | Can the debug unit stop writes to SPI0 and fetches outside the known code? | Set a write range over `0x11C00..0x11C0C`, write a harmless value to the speed register, and read which cause the exception stores | B |
| U17 | Does an erase disturb other cells? | A CRC of `0xC0000..0xD0000` and of the store before and after the 20 erases of U7, and again after U12 | C, D |

U7 and U8 decide the times in Section 7.7 of `docs/design/project-format.md`. If U5 or U9 fails, the driver uses the raw reading of Section 4.4, and the interface changes.

U17 matters because the store begins at `0xC8000`, inside the block of 64 KiB at `0xC0000`. The end of a large application lies in the same block. Whether many erases of one sector can change cells elsewhere in its block is not stated in the data sheet of the UC25HQ80. A damaged application can be brought back with REC. Until U17 has a result, an application should end below `0xC0000` (proposal).

U1 and U2 only read, but they add code to the first image, so they belong to the hooks of Section 7.1.

### 7.3. Messages

The stages need these messages. Section 6.2 of `docs/design/device-access.md` lists them as proposals, and an agent may send them only after that:

| Message | Meaning | Builds |
| --- | --- | --- |
| `F0 7D 56 42 05 F7` | Asks for the storage report: the stage, the registers of U1, the results of the checks of Section 5.2, and the last error. The answer starts with `F0 7D 56 42 06`. | All |
| `F0 7D 56 42 30 F7` | Runs the measurements of stage B | Test builds of stage B |
| `F0 7D 56 42 31 F7` | Runs the measurements of stage C, with writes only to `0xD5000..0xD6000` | Test builds of stage C |
| `F0 7D 56 42 32 F7` | Saves the next test project, which the firmware holds | Test builds of stage D |

No message carries an address, a length, or data. A build ignores the messages of the other stages.

## 8. Open Questions

Questions for the owner:

1. Does the owner want to approve the first build that writes flash by itself, and be present? This project recommends it, for the first run of stage C and of stage D. The rules would let agents flash it unattended once the attestation is complete, because the store lies in the application area.
2. Does the owner want the test U14, which switches the unit off during a save? The boot area is not written, but a flash chip that loses its power during an erase is outside what its data sheet promises. This project recommends the test, as the last one of stage D and with the protection of question 3.
3. May the driver protect the boot area with the protection bits of the chip while it saves (Section 5.4)? This project recommends it. It is the only barrier that also stops a wrong address on the bus. In return, the firmware writes a register of the chip that also decides how the chip starts. The setting ends at power-off.

Technical questions:

4. Does the screen stay on during a save? Its DMA reads RAM and may go on, but whether the display shows faults during the pauses is unknown.
5. Do both processors share one cache for data? No source that was read answers this.
6. What does the ROM do if the chip is still busy after the reset of the cores? felucca-bsp states that this is unknown [BSP-WAIT].
7. What does stock V15 do with projects of this firmware in the store? Its declared configuration area covers `0x93000..0xE9000`, and on this unit it used only `0xE8000`. After a return to V15, it could erase them, or find data that it does not expect (inferred). A restore of the backup clears the store.
8. Can a stored project look like an update request to M-Bootloader? When no application can be started, it searches the flash from the end for a request of 80 bytes at offset `0xF00` of each sector, with a fixed marker and a CRC of 16 bits (Section 6.2 of [MBOOT-SPEC]). The store has 20 such places. By chance this is very unlikely, but a project from elsewhere could hold such bytes on purpose. The store could leave out these 80 bytes, or M-Bootloader could be shown to refuse them. This has to be settled before projects can be loaded from a computer.
9. Is suspending an erase worth its risk for saving during playback, which is a later feature? The UC25HQ80 has the commands, with at least 200 us between two of them (page 54 of [UC25HQ80]). They were measured only on the P25Q80 [WIKI-FLASH].

## 9. Registers

HW-2 of `docs/rust-coding-standards.md` asks for a source for each register:

| Address | Use | Source |
| --- | --- | --- |
| `0x40200` | Control of the controller: bit 0 on, bits 8 to 11 read mode, bit 31 busy | [RUST-RAM] [BSP-FLASH] |
| `0x40204`, `0x4020C` | Its speed and its base in flash, only read | [MBOOT-SPEC], Section 2 |
| `0x40300` | Descrambling: bit 0 on, bit 1 plain range on | [BSP-FLASH] |
| `0x4030C`, `0x40308` | First and last address of the plain range, as addresses of the window. They can only be written. | [BSP-FLASH] |
| `0x5101C` | Bit 5 gives the pins to the controller | [RUST-RAM] [BSP-FLASH] |
| `0x500C0`, `0x500C8` | Output and direction of port D, whose bit 0 selects the flash chip | [RUST-RAM] [BSP-FLASH] |
| `0x11C00`, `0x11C04`, `0x11C08` | SPI0: control, speed, and data | [RUST-RAM] [MBOOT-SPEC] |
| `0x01EEE008` | Bit 14 shows an idle cache | [RUST-RAM] [BSP-FLASH] |
| `0x01EEE004` | CPU1: bit 1 holds it, only read | [BSP-ACCESS] |
| `0x01EEE280`, `0x01EEE2C0`, `0x01EEE348` | Write ranges of CPU0: last address, first address, and the bits that turn them on. Only for U16. | [BSP-GUARD] |
| `0x01EEE380` to `0x01EEE38C` | The two ranges in which instructions may lie. Only for U16. | [BSP-GUARD] |
| `0x10804` | Count of TIMER4, 24 MHz | [RUST-RAM] |
| `0x10000` | Bit 4 resets the cores | [RUST-RAM] [BSP-FLASH] |

`fm1` sets the speed register to 3 and expects 15 MHz from a bus clock of 60 MHz [RUST-RAM]. After the switch to 320 MHz that bus runs at 53.3 MHz, which gives 13.3 MHz (calculated). The slowest limit of the UC25HQ80 is 50 MHz for the command `03` (page 52).

## 10. Security Considerations

The threat is a fault in this firmware, not an attacker. A crafted project cannot influence an address, because the store passes only a place, a sector, and a page. Physical access and the update path are out of scope.

- The module `flash` holds unsafe code for registers, for the assembly instructions, and for the slice of the window. Every other part is safe code.
- The driver adds no dependency and no build script. If code is taken over from `fm1` or felucca-bsp, its licence allows it.
- Section 5.5 states the residual risk. The weakness of the gate that Section 7.1 describes has to be closed before unattended flashing starts.
- Question 8 is the one place where the content of a project could matter outside the store.
- The key of the chip is never read or written. The tests in the emulator use a key of their own.

## 11. Operational Considerations

The device part supports only the FM-1. Two Cargo features are off by default (proposal). `flash-read` links the routine that only reads, for stage B. `flash-store` links the whole driver. Images without them hold no code of the driver.

| Failure | Result | Recovery |
| --- | --- | --- |
| A check at the start fails | The firmware runs without storage and says so | Look at the reason in the status message |
| A check before an operation fails, or SPI0 fails before one | `FlashError`, and nothing was written. The store tries another place. | Save again |
| The battery count is too low or missing | Nothing was written, and the screen says why | Charge the unit, and save again |
| The chip did not erase or program | The store finds it when it reads back, and tries another place | Save again |
| The chip stays busy to the limit, or SPI0 fails during an operation | The unit restarts. The stored project is the old or the new one. | Save again. Edits that were only in RAM are lost. |
| The power fails during a save | As above | As above |

## 12. References

Pages and code were read on 2026-12-24.

- [BSP-ACCESS] felucca-bsp, `chip/fm1_flash_access.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-FLASH] felucca-bsp, `chip/fm1_flash.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-FLASH-DOC] felucca-bsp, `docs/FLASH.md`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-GUARD] felucca-bsp, `chip/fm1_guard.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-WAIT] felucca-bsp, `chip/fm1_flash_wait.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [MBOOT-FLASH] M-Bootloader, `rust/src/platform.rs`, functions `unprotect`, `program`, and `flash_erase`, <https://github.com/jvitkauskas/m-bootloader>.
- [MBOOT-SPEC] M-Bootloader specification, 2026-12-21, <https://raw.githubusercontent.com/jvitkauskas/m-bootloader/main/docs/SPEC.md>.
- [RUST-PARTITION] fm1-rust, `fm1/src/storage/partition.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-RAM] fm1-rust, `fm1/src/storage/chip/ram.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-STORAGE] fm1-rust, "Flash storage" in `fm1/README.md`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [UC25HQ80] UCUN Technology, "UC25HQ80 Ultra Low Power, 8M-bit Serial Flash Memory with Dual, Quad SPI", Version 1.2, 2022-01-04, <http://www.ucuntech.com/uploads/20220324/d8602ea203b2303c2162d067ce715c4c.pdf>.
- [WIKI-FLASH] FM-1 wiki, Flash Storage, 2026, <https://fm1-dev.github.io/wiki/Flash-Storage.html>.
