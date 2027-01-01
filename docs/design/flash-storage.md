# Flash Storage

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2027-01-01 |
| Applies to | The crate `vave-hal`, which implements the interface `ProjectFlash` of `vave-project`, and the image `vave-store-check`, which tests it in the emulator |

## Abstract

The project store saves projects through an interface. This document proposes the driver behind it for the real flash: how it erases and programs the flash from which the firmware itself runs, which limits keep it away from the bootloader, the firmware, and the data of the unit, what the emulator tests, and which measurements only the unit can give. It covers saving while playback is stopped.

## 1. Introduction

Everything here is a proposal, except where it cites an owner decision. The owner decided that the firmware saves only while playback is stopped (OD-18 in Section 3 of `docs/design/architecture.md`). It saves on request, and by default also when the user opens another project while the open one has unsaved changes (OD-59). On 2026-12-29 the owner allowed the firmware to write to the store, in three steps (OD-228, Section 7.1). The store lay at `0xC8000..0xDC000` then, and lies at `0xEA000..0xFE000` since OD-238.

`docs/design/project-format.md` specifies what is stored, the order of the writes, and the interface. Its Section 7.7 lists the duties of the hardware layer. This document says how the driver meets them.

These are out of scope: saving during playback, samples that arrive over USB, settings of the unit that belong to no project, and the update path of `fm1`.

No source reports that the storage driver of `fm1` has run on an FM-1. Its own documentation says that it has been exercised in emulation, and that the times and the contents after a restart still have to be measured there [RUST-STORAGE].

## 2. Terminology

- store: Flash `0xEA000..0xFE000`, the only range that the running firmware may erase or program (Section 9.2 of `docs/design/device-access.md`). It holds 5 flash places of 16 KiB.
- window: The addresses from `0x02000000`, through which the processors read flash. Flash address `a` appears at `0x02000000 + a - 0x4000`.
- controller: The unit of the chip that serves the window, called SFC in the sources.
- plain range: The part of the window that the controller does not descramble.
- raw transfer: A command that the processor sends to the flash chip byte by byte over SPI0, while the controller is off.
- RAM routine: A function that sends commands to the flash chip and is in RAM only while it is needed. There are two of them.
- writing routine: The RAM routine that erases and programs. It is in RAM only during a save or a deletion.
- reading routine: The RAM routine that only reads. It is in RAM only during the looks at the start.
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

The unit has the chip UC25HQ80 (Section 4.2 of `docs/research/hardware.md`). The erase times that were found elsewhere come from units with the other chip, the P25Q80. Step 2 ran twice on this unit (Section 7.1.2), each time with one erase and 16 pages.

| Operation | Measured on this unit | Measured on other units | Data sheet of the UC25HQ80, typical and maximum |
| --- | --- | --- | --- |
| Erase a sector of 4 KiB | 14.5 and 15.0 ms | 17 to 18 ms, with the P25Q80 [WIKI-FLASH] | 7 and 10 ms |
| Program a page of 256 bytes | At most 2.15 ms in the first run and 2.70 ms in the second | 1.70 ms, with no chip named [WIKI-FLASH] | 1.5 and 3 ms |

The times of this unit cover the whole call of the driver, with its checks and the transfer, so the chip itself needs less. Both erases still took longer than the maximum of the data sheet. Only the second run had the step of Section 5.7. Whether the step made its longest page slower is unknown. Two erases of blank sectors say little about later ones, so the design counts with 20 ms for an erase and 3 ms for a page. These are the maximum values of the data sheet of the P25Q80H, and larger than or equal to those of the UC25HQ80 (Section 7.7 of `docs/design/project-format.md` lists both).

### 3.3. Reading What Was Written

Two facts affect the function `bytes`, which returns a slice of the window.

- Descrambling: The controller descrambles what the processors read through the window with the key of the chip, because packages are stored scrambled. Data that the driver writes as plain bytes would read as noise. The controller has registers for one range that it leaves alone, and felucca-bsp sets them once at the start [BSP-FLASH]. The specification of M-Bootloader says that its boot flow does not need these registers [MBOOT-SPEC], so the firmware has to set them itself.
- Cache: The window is read through the cache, so old lines have to be discarded after a write. felucca-bsp uses the instruction `flushinv` on each 32 bytes [BSP-FLASH]. The assembler of the pinned toolchain accepts the instruction (checked by this project on 2026-12-24).

The driver of `fm1` avoids both, because it reads its records back with raw transfers only [RUST-RAM].

### 3.4. Audio and USB

The audio DMA goes on while interrupts are masked and repeats its last buffer. The sources therefore advise zeros in the buffer before the first erase [WIKI-FLASH] [BSP-FLASH]. A block lasts 2.9 ms, so an erase of 20 ms covers about 7 blocks (calculated).

USB is polled by the 1 kHz service interrupt, which does not run in that time either. With erases in slices of about 1 ms, a USB audio recording on another unit had 634 breaks in 8.9 s [WIKI-FLASH]. USB MIDI messages should only arrive later, because the USB unit answers "not ready" by itself (inferred).

## 4. Driver

### 4.1. Choice

This project writes its own RAM routines. The alternatives were these:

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
| `vave-hal`, module `flash` | The checks at the start and before an operation, and `StoreFlash`, which implements `ProjectFlash`. No unsafe code. | Host and device |
| `vave-hal`, module `routine` | The work of the two RAM routines, which reach the registers through the trait `Registers`. No unsafe code. | Host and device |
| `vave-hal`, module `device` | The registers, the instructions, the copies in RAM, and the window | Device |
| `vave-hal`, module `simulated` | A model of the UC25HQ80 and of SPI0, and the check of a log of commands. The Cargo feature `simulated-chip` turns it on. | Tests on the host, and the emulator runner |
| `vave-store-check` | An image that saves, deletes, and loads projects when the emulator runner tells it to. It has no recovery core. | Emulator only |
| `flash_store.rs` in `vave-firmware` | Looks at the chip 16 times at the start of the builds of Section 7.1, keeps the result for the host, and notes the progress of the paths and the feeds of the watchdog for steps 2 and 3 | Device |
| `flash_sector.rs` in `vave-firmware` | Writes the sector of step 2 when the host asks for it | Device |
| `flash_projects.rs` in `vave-firmware` | Offers the projects at the start, brings about the standstill, and calls the steps of a save, only in `vave-firmware-store` | Device |

`StoreFlash` is created once from the finished board. It is neither `Clone` nor `Copy`, because two of them would allow two stores. The glue calls `StoreFlash::open` before the first step of a save or a deletion, and `StoreFlash::close` after the last one. `Store::flash_mut` gives access to both.

The image is a package of its own. Cargo joins the features of all crates that it builds together, so a second binary in the package `vave-firmware` could have brought the writing routine into the firmware.

### 4.3. One Operation

`erase` and `program` each perform one operation:

1. Make the checks of Section 5.3. If one fails, refuse without a command to the chip.
2. Copy the page to a buffer in RAM, for `program`.
3. Close both gates of the interrupts, and call the writing routine through a pointer, because RAM is too far away for a normal call [RUST-RAM].
4. In the routine, check again what could have changed since step 1 (Section 5.3).
5. Wait until the cache and the controller are idle. Save the registers, and compare the saved control word of the controller with the expected one (see below). Turn the controller off, and take the pins.
6. Calculate the address, and compare it with the range of the store. Read the identifier and both status registers, which have to be the expected ones. Only then send `06`, and read the first status register again. It has to show the permission to write, not busy, and otherwise the usual value. If it is anything else, send `04` and go to step 10 with an error.
7. Send `20` with the address, or `02` with the address and the page. In all of steps 6 to 8, each byte goes out only at its place in its command (Section 5.7).
8. Read the status until the chip is ready. Then send `04`, so that no permission to write remains, and read the identifier once more. After a wrong one, wait and reset the cores, as after an error of SPI0 from step 7 on.
9. Discard the cache lines of the sector or page.
10. Restore the registers and the pins. Write the saved control word of the controller, which turns it on, and read it back. If it is not the expected one, write it again, at most 3 times in all. Then return to the flash, where the driver opens the gates as they were.

**The control word.** Nobody has shown that `0x40200` reads back exactly what was written. `fm1` writes the word back without a comparison [RUST-RAM]. Bit 21 is set in the normal word, and that is the bit that some units misread when a register is restored from RAM (Section 4.6). A wrong reading in step 5 would therefore be written back in step 10, and a comparison of the two would find nothing. A comparison with a bit that changes by itself would do the opposite and reset the unit after each save. U1 reads the word many times and shows which bits are stable. The expected word is therefore a constant, `0x009803B5`, which was read on this unit. In step 1, only bit 31 differed between the 16 looks, so the comparisons cover all other bits from step 2 on. The driver had written the word back many times before the last look, so the register also reads back what is written (measured). Bit 31 is 1 while the controller moves data, such as a line of code for the cache ([BSP-FLASH], code). A look reads the word right after code from the flash has run, so it finds the bit set at some times (inferred). Before the driver turns the controller off, it waits until the bit is 0, and it neither writes the bit back nor compares it.

Every wait ends after a time by TIMER4 and also after a fixed number of polls, because TIMER4 could have stopped. This holds for the cache, the controller, each byte of SPI0, the status, and the wait after `99`. The wait before a reset of the cores is the exception: without TIMER4, only the watchdog ends it. The waits before step 7 are short: 1 ms each for the cache, the controller, and a byte, and 10 ms for all of them together (choices of this project).

What an error leads to depends on whether the chip can have started an operation. The first byte of step 7 is the border:

| Error | Before step 7 | From step 7 on |
| --- | --- | --- |
| SPI0 does not finish a byte | Set chip select high, restore the registers, turn the controller on, and return an error. No reset. | Set chip select high, send nothing more, wait 2 s, and reset the cores |
| The chip stays busy, and SPI0 works | The same as above. No operation of this driver is running. | At the limit, send `66` and `99`, wait 20 ms, and reset the cores as soon as 2 s have passed since the start of the routine. The controller stays off. |

- `66` and `99` go over the same bus as every other command, so they cannot help when SPI0 has failed. `fm1` also only waits and resets in this case [RUST-RAM].
- An error before step 7 does not reset the cores, with three exceptions. One is a control word that is still wrong after 3 attempts in step 10, because no code in flash can run then. Another is a controller that is off again at the end of the routine, for the same reason. The third is a byte that the step of Section 5.7 refuses. The routine then cannot know what the chip has got, so it does the same as after an error of SPI0 from step 7 on. The raw reads at the start take the same path, and a lasting fault of SPI0 would otherwise lead to download mode after 3 starts, although the firmware works without storage.
- Part of a page can be programmed if SPI0 fails in the middle of step 7, because the chip starts when chip select goes high after a whole byte (Section 9 of [UC25HQ80]). The error therefore counts as a started operation.
- After any error of SPI0, the firmware makes no further operation until the next start. If the chip had accepted `06` before, it still waits for an erase or program, but none follows.
- The routine never turns the controller on while an operation of this driver may be running.

The limits are 2 s for an erase and 50 ms for a page, as in felucca-bsp [BSP-WAIT]. The 20 ms after `99` are also its choice. It gives up to 12 ms as the recovery time of common flash chips after an interrupted erase, and states that the P25Q80 has both commands [BSP-FLASH]. The data sheet of the UC25HQ80 describes `66` and `99` and gives 40 us (Section 9.37 and page 53).

The design counts with masked interrupts for about 20 ms in a normal erase and for about 3 ms in a page. The times measured on the unit are below both values (Section 3.2). The transfer of a page adds about 0.2 ms at 13.3 MHz (calculated). The longest masked time is about 4 s: SPI0 fails just before the limit of 2 s, and the routine waits 2 s more. The waits before step 7 add at most 10 ms. The watchdog expires after 8 s, and Section 5.3 allows an operation only if the last feed is at most 1 s old. The longest masked time therefore ends at most 5 s after a feed, and 3 s are left (calculated from Section 5 of `docs/design/recovery-core.md`). Nobody has measured the 8 s on the unit.

After a reset of the cores, the store finds an interrupted save at the next start, which Section 7.3 of `docs/design/project-format.md` covers. The count of failed starts is 0 once the firmware has run for 30 s, so one such reset does not lead to download mode.

### 4.4. Refusals and Errors

The store counts a place as failed when a write failed, and tries another one (Section 7 of `docs/design/project-format.md`). That would be wrong when the driver did not try to write. A quiet moment of the audio path would take one place after the other out of use. The interface therefore has two errors (proposal):

| Error | Meaning | What the store does |
| --- | --- | --- |
| Failed | A command went to the chip, or may have gone, and the sector or page may hold something else | It counts the place as failed and tries another one |
| Refused | A check failed before the first byte of `20` or `02`, so the flash holds what it held | It counts no place as failed, ends the save or deletion, and reports the refusal. The stored projects stay as the last step left them, which is a state that an interruption can also leave. |

`StoreFlash` gives only refusals. After a fault in an operation that has begun, it resets the cores and does not return. The store finds out by itself, when it reads back, whether the chip has done nothing. After a refusal, the driver closes the flash, so the next save opens it again and makes all checks anew.

Two rules keep refusals rare:

- The glue checks the battery once, before `Store::save` or `Store::delete`, and not before each operation. A count that falls below the limit during a save does not end it. The firmware gives the interface the same limit, so SAVE, a copy, and a deletion are dark below it (Section 3.5 of `docs/design/interface-code.md`). Only a count that falls between the press and the save ends with the sign of a failure.
- An operation masks interrupts for up to 20 ms, so the reports of Section 5.3 are old afterwards. Before each operation, the glue calls `StoreFlash::wait` with open interrupts, which waits until the audio path and the USB poll have reported again. The watchdog needs no new feed, as long as the last one is recent enough. It waits at most 100 ms (a choice of this project) and then refuses. The glue then masks the interrupts for `erase_now` or `program_now`, which look at the reports once more and do not wait. Each look reads the reports first and the clock after them, so that a report from an interrupt in between does not count as an old one. The main loop cannot report while the driver waits, but it has just called the step, and a step holds at most one erase and one page.

### 4.5. Reading

`bytes` returns a slice of the window. At the start, the driver sets the plain range to exactly the store, with interrupts masked, and discards the cache lines of the store. `refresh` discards the lines of one place, so that a repeated read comes from the flash (Section 7.4 of `docs/design/project-format.md`). The rest of the window stays descrambled, because the code of the firmware lies there.

The named fallback is raw reading. The firmware uses it if U5 or U9 of Section 7.2 fails. The driver then copies one place of 16 KiB to a buffer in RAM with raw transfers, and `bytes` returns that buffer. It needs no plain range and no `flushinv`, but it has a price:

- Each transfer stops both cores, so a project cannot load beside playback, and loading needs a standstill too.
- The buffer takes 16 KiB of RAM, and `bytes` needs `&mut self`, which changes the interface in Section 7.7 of `docs/design/project-format.md`.

Only CPU0 reads the store. Whether `flushinv` on CPU0 also discards the lines that CPU1 uses is unknown, and this rule makes the question irrelevant.

### 4.6. Standstill

The glue brings about the standstill before the first step of a save or a deletion, and ends it after the last one:

1. Stop playback, fade the output out, and end all voices and tails.
2. Let CPU1 finish its job, and give it no new one. CPU1 takes no interrupts, waits in a loop in RAM, and says so with an exact word in shared RAM (`Facts::PARKED`).
3. Fill both halves of the audio buffer with zeros, and let the audio interrupt go on with zeros.
4. Wait until no DMA reads from the window. The memory-copy unit has to be idle, and the DMA of the audio output, the screen, and USB may use only addresses in RAM.

`fm1` has a protocol for step 2, which clears late answers and lets CPU1 go only after the controller is on again [RUST-RAM]. The driver follows its rules. It takes CPU1 as absent only if the hold bit, bit 1 of `0x01EEE004`, reads 1.

Some units misread bit 21 when CPU1 restores a register from RAM [RUST-RAM]. The loop of CPU1 therefore creates its constants where it uses them, keeps no pointer on the stack, and leaves only at an exact zero. The source reports this only for CPU1, but Section 4.3 does not rely on that for the control word.

CPU1 waits and is not held, because the ROM starts it only once after a reset of the cores. A CPU1 that was held for a save would stay off until the next restart, and half of the sound with it. The routine accepts either the hold bit or the word, and refuses otherwise.

If the chip stays busy, the driver resets the cores while CPU1 waits. Only a reset by the watchdog is known to stop CPU1 (Section 2.6 of `docs/research/hardware.md`), and nobody has tested a core reset there. If CPU1 went on, it would stay in its loop until the bootloader changes the word in RAM, and the recovery core would hold it at the start of the firmware (inferred). Without a fault of the chip, no save leads to this reset.

`vave-firmware-store` leaves a mark in RAM that a reset keeps while an operation is under way. If the next start finds it, the answer to `just unit flash-chip` names the reset during a write, unless the driver has found a fault of its own at that start. The mark orders nothing, and the store finds out by itself what the chip holds.

The start that writes in step 2 holds CPU1. `vave-firmware-store` first tests at each start whether CPU1 can wait: 32 times, CPU1 waits, the reading routine turns the window off and on, and both processors then add up the same 512 words of the application through the window. If a sum differs, or CPU1 does not answer, nothing is written until the next start. The same holds if CPU1 has not started at all, and SAVE then ends with the sign of a failure. This is U11 of Section 7.2 with fewer looks.

Between two operations, `flash_projects.rs` leaves the interrupts open for one of two times:

- The short pause lasts 20 ms. It follows while the last feed that the firmware has noted is at most 0.8 s old.
- The long pause lasts 350 ms. It follows when the last feed is older. The recovery core feeds every 250 ms, so the driver knows of a new feed at its end, and the count begins again.

A pause ends only when the main loop, the audio path, and the USB poll have also reported since the end of the last operation. The work between two operations can take longer than the pause itself, and the output gets no new block during that work. Without this rule, the driver would then refuse because of an old report. If a path does not report within 350 ms, the pause ends, and the driver refuses.

The limit of 0.8 s is 0.2 s below that of Section 5.3, so the short pause and the checks before the operation do not lead to a refusal. The age counts real time, which holds the masked times and the pauses. After an operation that takes unusually long, the last feed is too old, so a long pause follows at once. Meanwhile the main loop fills the output with zeros, polls the controls, and draws. The interface obeys no press.

These are times of the emulator, with the times of the chip from Section 3.2:

| Write | Operations | From the first operation to the last |
| --- | --- | --- |
| Save of a small project | 19 | 0.48 s |
| Copy of a project with as many notes as a song can have | 38 | 1.2 s |
| Deletion | 4 | 0.08 s |

No operation there began more than 0.25 s after a feed, and no two feeds lay more than 0.28 s apart, because the core also feeds in the short pauses. A project of about 60 operations would take about 2 s (calculated). The fade before a write is not in these times.

The longest pause of the sound is one step that erases sector 0, with 23 ms by the times of Section 3.2 (calculated).

Loading and scanning only read the window. They need no standstill.

### 4.7. The Routines in RAM

Each RAM routine is linked for an address in RAM, and its bytes are stored in flash. The writing routine is in RAM only during a save or a deletion:

1. After the standstill, the driver copies it to a reserved buffer and compares each word with the original.
2. It runs, once for each erase or page.
3. After the last step, or after an error, the driver overwrites the buffer with zeros.

Outside a save, a wild jump therefore finds no code that sends `06`. The checks at the start use the reading routine, which holds only the reading commands and is copied and removed in the same way. felucca-bsp also runs code that it copies to RAM while the firmware runs [BSP-GUARD].

### 4.8. Exceptions

While the controller is off, an exception would jump into the window and run whatever the bus returns. In the images with the feature `store-read`, the entry of exceptions in `exception_entry.rs` therefore lies in RAM for good, so vector 1 always points there. In all other images it lies in flash. It stays as it is: it masks interrupts and waits for the watchdog, without a stack. CPU1 needs an entry in RAM for its own exceptions too, because it waits in its loop while the window is gone. In these images, its part of the entry reads the register with the shared causes itself. In all others, it asks the recovery core, which lies in the flash. After such an exception, CPU1 stands still in RAM, the operation ends as usual, and the firmware holds CPU1 when it does not go on afterwards.

If the exception happens during an erase, the chip finishes the erase while the entry waits. At least 7 s remain until the watchdog resets the cores, because the last feed is at most 1 s old (calculated).

## 5. Limits in Code

A wrong address must never reach the boot area, the firmware, or the unit data. The checks are independent of each other, so that one mistake is not enough.

### 5.1. When Compiling and Linking

| Check | Stops |
| --- | --- |
| Constant assertions: the store begins and ends on a sector, lies behind the application area, has exactly 5 places of 16 KiB, and does not touch the boot area, `0xE8000..0xEA000`, or `0xFF000..0x100000`. The end of the application area comes from `scripts/application-area-end.txt`, which the gate reads too. | A wrong constant |
| The interface knows only a place, a sector, and a page, each a type with a fixed range. No function takes an address. | A wrong caller |
| `store.ld` in `crates/vave-hal/` gives each RAM routine a section and an address of its own. The name does not begin with `.data`, because the pattern for the initial values would then take the routine in. | A routine that is in RAM all the time |
| The linker refuses an image if the initial values of the data, the routines of the driver, the code that runs from RAM, or the assets reach beyond `0xE0000`, where the pinned packager stops. `store.ld` states this for each of them. | Firmware or samples that reach into the unit data or the store |
| `check-package` and the gate each refuse a package that ends above `0xE8000` | A flash that overwrites unit data or projects |
| `check-flash-code` refuses the routines of this driver, also the one that reads, and that of `fm1`. With `--store-read` it asks for the reading routine, exactly once, and still refuses the writing one. With `--store`, for the image `vave-store-check`, it asks for both, exactly once each. | A second way to the flash |
| With `--store-read`, the reading routine is also the only function that may hold the address of a register of the flash controller or of SPI0. The one exception is `read_flash_setting` of the test build, which reads two registers of the controller for the test of CPU1. | A build that reaches the flash beside the routine |
| `check-flash-code --store` reads both linked routines and refuses a call, a jump to other code, or an instruction outside RAM. `store.ld` lets the linker refuse any use of code, constants, or initial values of the rest of the image. | Code that the compiler moved to flash |
| `flash-commands`, which `check-flash-code` runs for each routine of the driver, finds the values that the linked routine can write to the data register of SPI0. It accepts `03`, `05`, `35`, `9F`, `FF`, and `00`, and the bytes of an address. For the writing routine it also accepts `02`, `04`, `06`, `20`, `66`, and `99`, and the bytes of a page. It refuses a store to an address that it cannot find out. | A command that a look at the source misses, such as one that writes a status register |
| `held-address`, which `check-flash-code` runs for each routine of the driver, follows every path through the linked routine. It refuses a load or a missing comparison between the place where the address is in registers and the place where SPI0 has its byte. | A compiler that keeps the checked address on the stack and loads it again |
| `window-free-code`, which `check-flash-code` runs for the images of all three steps, follows every path through the entry of exceptions, the wait of CPU1, and what CPU1 does after the wait. It refuses an address of the window in any of them, and in the first two also a call or a place outside RAM. | An exception or a CPU1 that uses the window while it is off |
| A build that only reads the flash leaves the writing commands out by conditional compilation. The log of commands in the emulator shows that it sends none (Section 6.2). | A step 1 that could write |
| With the feature `flash-sector` and without `flash-store`, the constants of the writing routine cover only `0xF7000..0xF8000` | A step 2 that writes outside its sector |
| `check-flash-code --store-sector` asks for both routines under the rules of `--store-read`, and the images of steps 2 and 3 are checked with it | Another way to the flash |

Two obvious checks are missing here, because they cannot be built. A search of the linked code for the numbers `06`, `20`, and `02` finds them in many other places, as lengths and offsets. A search for every store to SPI0 fails because an address can be calculated while the firmware runs.

### 5.2. At the Start

These checks run once. They only read. If one fails, the firmware goes on without storage, shows a red sign, and sends no `06` until the next start:

1. The identifier of the flash chip is the one in the attestation, `0xB36014` for this unit. The builds of the steps in Section 7.1 accept no other. Whether later builds also accept `0x856014` is decided when a unit with that chip has been measured.
2. The controller is on, its read mode is one of 0 to 3, and its base is `0x4000`. In a continuous read mode, the chip could take a command for an address [RUST-RAM].
3. The header of the installed application gives a size that ends at `0xE8000` at the latest. `fm1` makes the same check for its own partition [RUST-PARTITION].
4. The status registers hold the values that U4 found, so no protection bit covers the store. The chip would ignore an erase without an error (note 2 of Table 6.1 in [UC25HQ80]). A permission to write may be left over from a reset between `06` and the operation.
5. TIMER4 counts, because every time limit depends on it.
6. The first page of each place reads the same through the window as with raw transfers. This finds a wrong plain range, a wrong base, and a wrong cache state at once.

The two silent test builds make checks 1, 4, and 6 16 times and count the differences. `vave-firmware-store` makes them once.

The raw transfers of checks 1, 4, and 6 stop both cores for a short time, so they run before CPU1 and the audio start. An error in them turns the storage off and does not reset the cores. The exception is a control word that stays wrong (Section 4.3).

### 5.3. Before Each Operation

| Check | Where |
| --- | --- |
| The checks of the start have passed | Before the writing routine |
| The battery count is at least 565 and at most 10 s old (Section 5.6) | Once, before `Store::save` or `Store::delete` |
| The writing routine equals its original in flash, word by word | Before the writing routine, because the original is unreadable later |
| The main loop, the audio path, and the USB poll have each reported progress in the last 250 ms | Before the writing routine, after the wait of Section 4.4 |
| The last feed of the watchdog is at most 1 s old | Before the writing routine, and again in it, when the gates are closed |
| Both halves of the audio buffer hold only zeros | Before the writing routine, and again in it, when the gates are closed, because an interrupt could have written a block between the two |
| The caller runs on CPU0, and CPU1 is held or has answered | In the writing routine |
| Both gates are closed | By the function that calls the writing routine |
| The memory-copy unit is idle | In the writing routine |
| Vector 1 points to the entry in RAM | In the writing routine |
| The address, calculated in the routine from place and sector or page, lies in the store. An erase begins on a sector, and a program covers one whole page. | In the writing routine, before `06` |
| Before each of the three bytes of the address, the address equals the inverse of its inverse, lies in the limits, and begins a sector or a page. Both are first loaded into registers, and the byte goes to SPI0 from there without another load. For an erase and a program, the routine calculates the byte before the comparison, and the byte has to equal that of the second copy. The bytes sent before it have to be those of the same address. Otherwise the command ends before the chip has a whole address, and the routine sends `04`. | In the writing routine, after `06` |
| Each byte is the one that its command needs at this place, and the chip is selected only for a new command (Section 5.7) | In the writing routine, before each byte |
| The control word of the controller is the expected one | In the writing routine, before the controller goes off |
| The identifier and both status registers are the expected ones, and after `06` the first one shows the permission to write and an idle chip | In the writing routine, before the erase or program |

The two rows about progress and the watchdog close a gap. The recovery core stops feeding the watchdog when a path has made no progress for 2 s. If the audio path died some seconds ago, the watchdog could otherwise expire in the middle of an erase. The recovery core does not publish the time of its last feed, and it drops a feed whose transfer to the watchdog fails. The firmware therefore infers one: after each run of the core, it notes a time 300 ms earlier, but only once interrupts have been open for 300 ms since the last operation. While every path reports, the core feeds every 250 ms (Section 5 of `docs/design/recovery-core.md`), so the noted time is not later than the last feed. The 50 ms more are for a feed that waits for the bridge to the watchdog (a choice of this project). A feed during a short pause is likely, but the driver does not count on it.

The bytes that were sent before count because of the shape of the store. The top byte of its addresses is `0E` or `0F`, and a mixture of two of them can lie outside: `0E` from one address and `80` from another make `0xE8000`, which holds the calibration of the unit. A fault that changed both copies of the address for one byte only could send this mixture until 2026-12-31. A test on the host puts the first address of each sector of the chip, and pages at the edges of the store, in the place of both copies, before each check of each byte of an erase and of a program. It found the mixtures, and it passes since the routine compares the earlier bytes.

The bounds of the store are constants inside the instructions of the routine. A table in RAM could be overwritten, and one in flash cannot be read at that moment.

The writing routine sends only the commands `9F`, `05`, `35`, `03`, `06`, `04`, `20`, `02`, `66`, and `99`. It holds no command that erases more than a sector, and none that writes a status register. The reading routine sends `9F`, `05`, `35`, and `03`.

### 5.4. Protection Bits of the Chip

The boot area is the one part that REC cannot bring back, because M-Bootloader itself lies there. The UC25HQ80 can refuse writes to it. The setting `BP4` to `BP0` = `11011` with `CMP` = 0 protects exactly `0x00000..0x04000` (Table 6.0 of [UC25HQ80]). The chip then ignores an erase or program there.

Nothing of this section is built. The owner allowed step 2 without it, and also step 3 as version 0.12.0 (OD-240). The section describes the protection for the case that the owner wants it later, as a volatile write and only during a save. The steps would be these:

1. Before the first operation of a save, read both status registers. Go on only if they hold the values that U4 found on this unit. The first may also be `6C`, which is left when the cores were reset during a save.
2. Check that `PD2` and `PD3` are outputs that are driven high, and that the first register shows no permission to write. If a permission is left, send `04` and read again. Without this check, a permission from an earlier `06` could make `01` permanent, because the data sheet does not say which of `50` and `06` wins.
3. Send `50`, and then `01` with the single byte `6C`. From the first byte of `01`, an error of SPI0 counts as a started operation: the controller stays off, and the cores are reset (Section 4.3).
4. Read the first register until the chip is ready, for at most 50 ms, and then both. The first has to be `6C`, and the second has to be unchanged.
5. Otherwise, send `66` and `99`, which bring back the stored settings, wait 20 ms, and read both registers again. Turn the controller on only if `QE` is set, and then return an error. If `QE` is not set, no code in flash can run, so reset the cores.
6. Before each erase or page, the first register would have to be exactly `6E` after `06`. A protection that was lost during the save therefore stops the next operation.
7. After the last operation, write the value that U4 found in the first register back in the same way.

`PD2` and `PD3` are the pins `WP#` and `HOLD#` of the chip when they do not carry data. M-Bootloader drives both high before its first command [MBOOT-FLASH]. If `QE` were lost, a low `HOLD#` would stop the transfer, and a low `WP#` could lock the register.

The first program on the unit needs more. Before U15 has passed, nobody knows whether the setting for the boot area works, and the program that tests it is itself the first write of this driver. U15 therefore starts with `18`, which protects the whole chip (Table 6.0 of [UC25HQ80]). It uses `6C` only when a page has stayed blank under `18`. The first program that can change anything is then already protected as in a save.

These objections do not hold:

| Objection | What the sources say |
| --- | --- |
| M-Flasher could fail to write until someone switches the unit off. | The setting leaves the application area free. M-Bootloader also clears the protection bits itself with `06` and `01` before it erases or programs [MBOOT-FLASH] [MBOOT-SPEC]. |
| The setting survives a reset of the cores. | It ends when the power goes off, and after `66` and `99` (Sections 9.3 and 9.37 of [UC25HQ80]). |
| The same registers hold bits that can be written only once, and the bit for the four-line read mode. | `LB1` to `LB3` and `QE` are in the second register. The single byte reaches only the first one, which holds `SRP0` and the protection bits. |
| It does not cover the unit data. | That is still so. The backup can restore the unit data, but only the boot area is needed for REC. |

The data sheet leaves these points open:

- It allows `01` with one or with two bytes, and does not say whether one byte leaves the second register as it is. If it cleared `QE`, the controller could not read in the four-line mode. Step 4 finds this while the controller is still off.
- It calls `LB1` to `LB3` "One Time Program", and does not say whether `50` with two bytes can set them for good. This driver never sends the second byte, so the question does not arise. If they were set, only the three security registers of 256 bytes would be locked.
- Whether the variant of the chip on this unit behaves like the data sheet. U15 tests it, first with the whole chip protected.

The protection costs two more commands in the routine. After `06` instead of `50`, `01` would write the settings for good. Step 2 and the order in the routine prevent this, but a fault in either could still make the protection permanent. A protected boot area could then still be read, so the unit would start, and M-Bootloader would clear the bits before its next write. M-Flasher can then write again, because it writes through M-Bootloader (inferred from [MBOOT-FLASH]).

The alternatives are protection from the start until the power goes off, and none. The first also covers faults outside a save, but there no routine that sends `06` is in RAM (Section 4.7), and it writes the register at every start. The second leaves the comparison of the address (Section 5.3) and the step (Section 5.7) as the only barriers in front of the boot area.

### 5.5. What Remains

- Other code: A fault in other code can still write to the registers of SPI0, or jump into the writing routine behind its check during a save. The debug unit could help, because felucca-bsp uses it to set ranges that CPU0 cannot write [BSP-GUARD]. This project does not plan to use it. Whether a range can cover the registers of SPI0 is unknown, and a test needs a record of the cause of an exception, which the recovery core does not keep.
- Jumps of the processor: A processor that jumps by itself could once send a wrong command or a wrong address. Section 5.7 says what now stops it, what the trials found, and what they do not cover.
- Resets during an operation: The checks of Section 5.3 keep the watchdog away for a normal operation. A cut of the power, a voltage drop, or a watchdog whose real period is much shorter than 8 s can still hit one. The period on this unit has not been measured.
- The address after its last check: The routine checks the address before each of its three bytes (Section 5.3). A fault that changes a register of the processor between the comparison and the write to SPI0 stays unseen. So does one that changes the address and its inverse to match each other while the address stays in the limits, if it does so for all three bytes.
- A fault on the bus: A wrong bit in the address after the comparison goes to the chip unseen. Only the protection of Section 5.4, which is not built, would keep such a command away from the boot area.
- The boot area: The backups, M-Bootloader, and REC at power-on remain the answer to a damaged application. REC does not help if the boot area itself is damaged, and nothing that this project has tried repairs that. The recovery dongle has not been built, and the owner accepted this for version 0.12.0, on a condition (OD-240).

### 5.6. Battery

Section 7.3 of `docs/design/project-format.md` asks for a battery count below which the firmware does not save, and no measurement gives it. Until then, the limit is 565, the value that the gate uses for a flash (Section 8.1 of `docs/design/device-access.md`). It is checked once, before a save or a deletion starts, and it applies from step 2 on. The interface of step 3 uses the same number and has none of its own (Section 5.14 of `docs/design/interface.md`). The value stays for the first test on the unit. The voltage of a battery falls slowly, so it does not change much during a save, which takes a few seconds at most (inferred).

The builds of steps 2 and 3 also refuse without a reading. It takes the last count and does not know its age. The interrupt that reads the count also polls USB, and the driver refuses when that poll has stopped (Section 5.3).

### 5.7. The Step of a Command

If the processor jumps by itself while the chip listens, code of another transfer goes on with the present command. No way is known in which the software makes such a jump. Until 2026-12-31, it could change bytes outside the store, and a random jump in the emulator did so with the linked routine:

| Operation | Trials | Outside the store |
| --- | --- | --- |
| Erase at `0xEE000` and `0xF6000` | 10,091 | 111, at `0xE0000`, `0xE3000`, `0xE4000`, and `0xFF000` |
| Page at `0xF2000` and `0xF2200` | 4,344 | 41, of which 6 changed 252 bytes at `0x00000`, the boot area, and the others `0x1000B` and addresses from `0x20000` on |

The writing routine therefore keeps a word in RAM, the step, that says which byte of which command the chip expects next. These rules apply to it:

1. Each transfer has a step of its own, and the byte goes out only if the word holds it. The bytes of an address are added to the next step, so the next transfer sees whether the chip has the right one.
2. A byte goes out only if SPI0 is on and does not show the end of an earlier byte.
3. The word is 0 when the byte goes out. The routine then stores the next step with a number added that says "on its way". It subtracts that number only together with the bit with which SPI0 shows the end of the byte. Until then, the word fits no transfer.
4. The routine calculates the address of the data register from the word, and the next step from that address behind the byte. A jump over one of the parts thus leaves a word that fits nothing, or a byte that goes to another address.
5. The word gets its first value back only if chip select is high and the word stood at the end of a command. Two errors before the start of an operation bring it back too: an address that is refused before its last byte, which the chip then ignores, and a byte of SPI0 that takes too long. The routine selects the chip and turns the window on only with the first value.
6. From the last byte of an erase or a page on, the word has values of its own for a chip that may be at work. With them, the routine sends only `05`, `04`, `9F`, `66`, and `99`. They lead back to the first value only through the first two bytes of the identifier, which the chip does not tell while it works.
7. If the step does not fit, nothing is sent. The routine sets chip select high. It refuses only if the chip surely has less than a whole address. Otherwise it waits as long as an erase may take, with the window off, and resets the cores.
8. The routine calculates the address of the reset from the time that has passed. A jump to the reset therefore finds no address before the 2 s are over, except for the rare one that the list below names.
9. The routine holds no instruction that sets the gates of the interrupts, because a jump to it would take whatever number a register holds. `scripts/flash-commands` rejects one.

The words of the steps have nothing in common, and no difference between two of them is a byte. A step is in a register of the processor only in the few instructions that use it. The addresses of the registers that select the chip, set SPI0 up, or turn the window on are loaded just before each use, because a jump could otherwise use one that is left over for a write.

`just device-store-jumps` tries the jumps one after the other in one of the three images that hold the routine. They begin at each instruction of an erase and of a page at which the chip may write and has at most 6 bytes, and at each instruction from the start of the operation until the window is on again. In the wait for the chip, each instruction counts once with a busy chip and once with a ready one. They lead to each halfword of the routine. The trial uses a place on each side of `0xF0000`, because the bytes of an address stay in registers, and in the image `vave-firmware-store-sector` its one sector. A byte takes time in this trial, only the bytes count that the chip has got, and the chip ignores the bits of an address above its 1 MiB. No source says what SPI0 does with a byte that is written while another one is on its way. Each jump for which this matters is therefore tried under three rules: the early byte is lost, it starts the transfer again, or it waits its turn. After the jump, the routine runs on until it has ended or reset the cores, or until its state repeats.

A jump is wrong in one of three ways:

- Outside: Something outside the store changes, or a command that Section 5.3 does not name reaches a chip that may write. The trial allows `00` and `FF`, which the chip does not know.
- Elsewhere: Another place in the store changes, or the right one in another way.
- Busy: The window comes back while the chip works, or an instruction lets the interrupts through.

The present routine passes with 0 jumps of each of the three kinds under all three rules, in `vave-firmware-store` and in `vave-firmware-store-sector`. In `vave-store-check`, it has the same instructions as in `vave-firmware-store`, and `just check-device-store` tries only a part of the jumps. The recipe fails otherwise, and it prints how many jumps it made. These were the results of the routine without a step on 2026-12-31, for the place `0xEE000` and without the jumps from the wait:

| Operation | Early byte | Jumps | Right place | Outside | Elsewhere | Busy |
| --- | --- | --- | --- | --- | --- | --- |
| Erase | Lost | 1,219,864 | 79,856 | 15,073 | 4,334 | 25,508 |
| Erase | Starts again | 1,219,864 | 78,715 | 16,982 | 4,226 | 22,169 |
| Erase | Waits | 1,219,864 | 101,400 | 16,925 | 4,358 | 28,792 |
| Page | Lost | 1,544,576 | 262,364 | 20,371 | 4,657 | 104,273 |
| Page | Starts again | 1,544,576 | 259,468 | 20,935 | 5,168 | 101,460 |
| Page | Waits | 1,544,576 | 296,137 | 22,914 | 4,861 | 115,044 |

All other jumps change nothing or only the right place. Many of them end with the reset of rule 7, after which the start checks the store. These ends remain, and the recipe prints how often each one happens:

- The cores are reset while the chip works. A jump into the calculation of the reset can meet numbers in the registers that give its address too early. The recipe fails if more than 1 of 2,000 jumps does this. No source says what the boot ROM does with a chip that is busy. Switching the unit off and on should help, because the chip then has nothing left to do.
- The routine returns, or leads to an address outside it, while the window is off. The expected end is a reset by the watchdog, because the processor can fetch no code from the flash then. This is not proven: code that is still in the cache may run on for a few instructions, and the gates of the interrupts may open. No way from there to a write was found.
- The routine waits for ever with the window off. This happens, for example, when a jump into the wait for the reset loses the place of the time. The watchdog resets the unit after 8 s, and an operation that was running has ended by then. A chip that is still selected with a whole command begins its operation at the reset, at the right place, so that the boot ROM meets a busy chip here too.
- The bytes in the middle of an instruction are no instruction, or one that the emulator does not know, such as a breakpoint. The trial ends there. It does not know what the processor would do, so it proves nothing about what follows. This holds for about 1 of 6 jumps.
- The routine uses an address that the trial does not know. The trial goes on once with 0 as the answer and once with a word of ones, and both have to be harmless.

The trial also says nothing about these cases:

- Two faults at once, or a jump together with a fault of the chip.
- A jump from the routine to other code, or from other code into it. In front of a write, the window is still on, and the routine then checks everything again only if it starts at its beginning.

On the unit, the routine with the step has written one sector, without a refusal or a reset (Section 4.2.3 of `docs/research/hardware.md`). The step therefore lets a normal write through. Only the trials show that it stops a wrong one.

A wrong reading of a register can also end an operation with a reset that was not needed. One wrong bit in one reading is enough. In the build that saves, such a reset loses the changes that are not saved yet. The emulator showed how often this happens during the erase of `vave-firmware-store-sector`, with one bit changed in one reading for each trial:

| Register | Changed bit | Trials | Ended with a reset |
| --- | --- | --- | --- |
| Control of SPI0, `0x11C00` | 15 | 145 | 69 |
| Timer, `0x10804` | Each of the 32 | 3,424 | 675 |

No measurement says how often the unit misreads one of these registers, if it does at all.

In the image `vave-store-check`, the recipe also tries the jumps in the reading routine. A jump there can send a command that Section 5.3 does not name. The chip permits no write then, so nothing changes, and the trial only counts these commands. It also only counts the runs that it cuts off there after 400,000 instructions.

## 6. Tests

### 6.1. On the Host

- Every place with every sector and every page gives an address in the store, each address occurs once, and together they cover the store.
- The driver runs with a simulated chip that knows the commands. The chip refuses a command without `06`, wraps inside a page, and stays busy for a time. The tests save, delete, and load projects with it, make each check fail in turn, change the address before each of its bytes, let SPI0 fail at bytes from the start of a save on, leave the step at the end of a command as it was, let SPI0 show a wrong state before and after a byte, and cut the power in each erase and each program, before, in the middle of, and after its effect.

### 6.2. In the Emulator

`just check-device-store` runs the image `vave-store-check` in the emulator. The emulator of `fm1-emu` has a model of the flash chip. Four things are missing in it, and a wrong driver would pass without them. The runner therefore replaces the chip, SPI0, the controller, and the window of the store with its own:

| Missing in the emulator | Added by the runner |
| --- | --- |
| Erase and program take no time, and the status never says busy | A busy time, also one that never ends |
| A raw image has no key, so the window shows plain bytes everywhere | A key, so that a missing plain range gives noise |
| `flushinv` does nothing, and a write appears in the window at once | Lines of a cache, which show the old bytes until the image discards them |
| Data beyond the end of a page goes on into the next page | A chip that wraps inside the page, and a failure for each program that is not one whole page |

The runner rejects every write of the other images to `0x40200`, because it is on its list of clock and power registers. In this image it allows the writes of code in RAM, and only those.

`just check-device-package-image vave-firmware-store-read` runs this build through all recovery scenarios that boot a test build, with the chip, SPI0, the controller, and the window of the store from this section. It adds seven scenarios: a look that finds everything right, seven faults of the chip and the controller at the look, eight faults of the address on the bus, a bus that fails after 0 to 3,000 bytes, a chip that changes after the first look, an exception while the window is off, and one of CPU1 then. It also fails if `03` reads outside `0x04000..0xE8000` and the store. The runner also fails if code in flash runs while a part of the application is not descrambled. After each fault, the build goes on, answers the host, and does not reset. In every scenario, the runner also fails if the build sends a command other than `9F`, `05`, `35`, and `03`, or uses the driver after its looks. A test of the runner tries all 256 codes, among them the erase of the chip and of a block.

`just check-device-store-read` and `just check-device-store-sector` run the static checks of a test build on the two images. `just check-device-package-image` with the name of the image runs the scenarios, on the application from its package. The times of the songs and of both cores are left out, because those checks run on the normal test build. For `vave-firmware-store-sector`, the runner allows changing commands only after the host has asked for the write and until the next reset, and only in `0xF7000..0xF8000`. After each scenario, the rest of the chip has to be unchanged. This build also runs the first six scenarios above. The one with the exception of CPU1 is left out, because this build never turns the window off while CPU1 runs. The other scenarios are these:

- Two writes, each with one erase and 16 pages in order, and a sector that holds the pattern afterwards.
- A chip whose erase takes 400 ms. The build goes on and does not take the pause for a lost interrupt.
- A start that was not told to write, and a command that comes before the count of starts is 0. Neither writes.
- A start that is prepared and gets no second command, also after its count of starts is 0. It does not write, and the start after it is not prepared.
- REC held in the start after the first command, so that this start ends in download mode. The start after it does not write.
- A battery count of 564, a chip with another identifier, and a wrong address on the bus. The build refuses and sends no erase.
- A stored project in the place of the sector. The build refuses, sends no erase, and the project stays as it was.
- The linked routine, called with about 4,000 wrong pairs of a place and a number for the erase and as many for a page. It refuses each one before any command that writes. A test on the host tries every sector and page of the store.
- A chip that keeps its old bytes, which ends as different, and a chip with another identifier after three operations, which ends as refused.
- A chip that stays busy, and an exception while the chip erases. The unit resets. The next start says that the write was interrupted, and it does not write.

The checks of `just check-device-store` are these. Check 7, the battery count in check 6, and the read mode in check 5 as a mode of the chip and not only of the controller are missing.

`just check-device-store-projects` saves projects with `vave-firmware-store` through its panel, with the application from the image in the chip. It has these scenarios:

- SAVE is dark after the start, lit after a new note, and dark after the save. After a restart, the list shows, the project opens and plays, and the chip holds the same project.
- A battery count of 564, with which SAVE is dark, and lit again at 620. A chip with another identifier, with which SAVE stays lit. No erase and no page follow in either case.
- A first save, a save of a changed project over it, and a deletion, with the power cut at each erase and page of the three in turn, with no part of the operation done, with the first half of its bytes, and with all of it. The end of one operation leaves the chip as it is before the next one, so the check runs each content of the chip once. After the restart, the old or the new project loads without a fault and sounds, and nothing is erased or programmed. Without a project, which is the state before the first save and after the deletion, an empty one opens and SAVE lights up after a change.
- A first save over old data, once with noise in the whole store and once with an update of other firmware in it (Section 7.1.9). The start writes nothing, each slot is empty, and the project loads after a restart.
- A save right after the song was stopped, while its last notes fade.
- A copy of a project with a full song, and the deletion of the original. The copy and both slots are checked.
- A chip that needs 400 ms and one that needs 1.9 s for each erase, and 45 ms for a page, just below the limits of the driver. The watchdog does not expire, and the project is saved.
- A chip that stays busy at an erase. The firmware resets the cores, and the next start says so to the host and can save.
- A copy of the largest project at 60 MHz. The emulator needs about one cycle for each instruction, so only a slow clock makes the work between two operations longer than the short pause.
- A second processor that never starts. SAVE ends with a failure, the host gets the reason, and nothing is written.

The first save, the copy, and the deletion also have a limit on their time and on their number of operations, and no operation may begin more than 1 s after a feed of the watchdog. The model of the bus needs 0.6 us for a byte, as SPI0 does at 13.3 MHz.

In each scenario, the runner also makes checks 1, 3, and 4 below, and fails if CPU1 leaves the RAM while the window is off.

The checks of the sound and of its time play the demo song, which this build holds only until it opens a project. They therefore give the build an unknown chip, so that the driver refuses and the song stays. The four recovery scenarios that need the song of a release build do the same, and all others run with the blank chip.

1. Commands: The runner keeps a log of every byte that goes to the flash chip. It fails on a command that Section 5.3 does not name, on an address of an erase or program outside the store, and on an erase or program without the steps of Section 4.3. A build that only reads may send nothing but `9F`, `05`, `35`, and `03`, also `vave-firmware-store-sector` until the host has asked for the write. No image may send `01`, `11`, `31`, or `50`.
2. Wrong addresses: The runner calls the linked writing routine directly, with every number from 0 to 255 and with single bits as the place, each with some numbers of a sector and a page, and the other way round. It expects no `06` for a value outside the ranges. The host tests all combinations of the calculation.
3. Controller off: From the moment the controller is off, every fetch and read has to come from RAM, and interrupts have to be masked. The check of the clock switch already works in this way. An exception raised at that moment has to end in the entry in RAM.
4. Pattern: The flash outside the store holds a pattern. After every scenario it must be unchanged. This is the row "Only the store is written" of `docs/design/flash-gate.md`.
5. Start: With an unknown chip, another base, a continuous read mode, a set protection bit, a stopped TIMER4, or an application that is too large, the image sends no `06` and still runs. The same holds for an SPI0 that never finishes a byte, over more than 3 starts and without a reset or download mode.
6. Refusals: No `06` follows with sound in the audio buffer, a CPU1 that does not answer, a busy memory-copy unit, a writing routine with one changed bit, a low or missing battery count, or a vector 1 that points to flash. An interrupt that writes sound into the buffer just before the gates close has to be found too. After each refusal, no place counts as failed, and the next save uses the same place. Old reports lead to a wait and not to a refusal, if new ones follow within 100 ms.
7. Dead audio path: The audio reports stop, and a save is asked for at every multiple of 50 ms after that, until the watchdog expires. No watchdog reset may fall between the start of an operation and the end of it.
8. Faults after the start of an operation: A chip that stays busy leads to `66`, `99`, and the reset. An SPI0 that fails in step 7 or during the status, at a sample of the bytes, leads to chip select high, the wait, and the reset. Neither may lead to a fetch from flash. The waits also have to end with a stopped TIMER4, which only the host tests.
9. Routine in RAM: Before the first step of a save and after the last one, also after an error, the buffer of the routine holds only zeros.
10. Wrong answers: A chip that gives a wrong identifier or status, or always the same byte, gets no erase or program. If it does so after an operation has begun, the cores are reset.
11. Registers: A register that reads another word once, or always, in a stable bit leads to the repetition or the reset. A changed bit that U1 found unstable leads to nothing. An SPI0 that is off, or that always shows the end of a byte, leads to a reset before the chip gets a byte.
12. Jumps: The processor jumps from each 7th place that Section 5.7 names to the halfwords around each transfer and to each 128th of the others, under all three rules for an early byte. The full trial takes 10 to 30 minutes for each image, and this part of it less than 1 minute. No other check finds a transfer that leaves out its step.
13. Whole store: The firmware saves, deletes, and loads projects over many restarts. The emulator cuts the power at each erase and each program in turn, and the store has to load the old or the new version.

### 6.3. What the Emulator Cannot Show

- The real times, and whether the chip accepts the commands at this speed of SPI0.
- Whether `flushinv` discards what it should, and whether CPU1 has a cache of its own.
- Whether the plain range works as the sources say, with the key and the bootloader of this unit.
- What a cut of the power leaves in the cells of the chip.
- What a listener hears, and what a USB host does during the pauses.

## 7. Questions for the Unit

### 7.1. Order

The owner allowed writes to the store on 2026-12-29 in three steps, each flashed separately (OD-228 in Section 3 of `docs/design/architecture.md`). Each step needs the result of the one before:

| Step | Build | Writes flash |
| --- | --- | --- |
| 1 | `vave-firmware-store-read`, a silent test build whose routine holds only the reading commands, by conditional compilation (Section 5.1) | No |
| 2 | `vave-firmware-store-sector`, a silent test build whose store is the single sector `0xF7000..0xF8000` | One sector |
| 3 | An audible build with the whole driver and the project store. As the last test, the owner switches the unit off once during a save. | The store |

Sections 4.2.1 and 4.2.2 of `docs/research/hardware.md` give the results of steps 1 and 2 with the store at its former place, `0xC8000..0xDC000`. Section 4.2.3 there gives the result of step 2 at the present place, `0xEA000..0xFE000`.

Every step follows the rules of `docs/design/device-access.md`: the gate, nothing connected except the USB host, and a charged battery. After steps 1 and 2, M-Flasher reads the whole flash, and everything outside the installed package and the sector of step 2 has to equal the backup.

#### 7.1.1. The Build That Reads

This is step 1. At the start, before the second processor and the audio output run, the build makes the checks of Section 5.2 and reads the chip 16 times. The host asks for the result with `just unit flash-chip` (Section 7.3). A refusal turns the looks off, and the build goes on as the normal test build. The number of looks is a choice of this project, so that a start stays short. A restart gives 16 more.

The build of commit `1a2ecd60a` ran on the unit on 2026-12-30. Every value was the expected one, and the build changed nothing in the flash but its own package (Section 4.2.1 of `docs/research/hardware.md`).

#### 7.1.2. The Build That Writes a Sector

This is step 2. The build looks at the chip as in step 1. It writes only when the host asks for it:

1. `just unit write-sector` sends the message for the first time. The build obeys it only while the count of failed starts is 0. It leaves two words in RAM that a reset keeps, and lets the watchdog reset the chip.
2. The next start clears the words directly after the recovery core has started, and holds CPU1. It is now prepared, but has no order to write. `just unit sector` prints `prepared`.
3. `just unit write-sector` sends the message again, which orders the write. The command sends no keep-alive message. The background sender of the flash gate does, at the latest 60 s after the restart, and the count of failed starts is 0 once the build has run for 30 s and has received one. Before that, `just unit sector` prints `waiting`, which can last for more than a minute, and the build does not write, so that a fault in the write counts as a first failed start.
4. The build needs a battery count of at least 565, and a place without a project. It reads the header of the place `0xF6000..0xFA000` 8 times, and one read that shows a copy of a project is enough for a refusal, because the sector can hold a part of that copy. `just unit sector` then prints `project in the way`, and the chip gets no command that writes. Otherwise the build erases the sector and programs its 16 pages with a pattern, one operation at a time and at least 350 ms apart, so that the recovery core can feed the watchdog in between.
5. It compares the sector with the pattern through the window. `just unit sector` prints how far it has come, the times, and the CRC.

The words in RAM never order a write, because they can outlive the start that they were meant for. M-Bootloader reads REC before the firmware runs, so a start can end in download mode without the build noticing it. An order exists only in the variables of the start that got the second message, and it ends with that start. The words count only in a start whose count of failed starts is 1.

During the write, the words hold how many operations have ended. If the unit resets before the end, the next start prints `interrupted` with this number, and does not repeat the write. The build switches the lights off and masks interrupts for each operation, because a column of the panel would otherwise keep its full current for up to 400 ms.

`vave-unit` asks for the state before it sends the message. It refuses with exit status 8 if the build does not know the sector, and with 18 if the count of failed starts is not 0 and the start is not prepared.

The build writes the sector once for each pair of commands. It does not repeat the erase 20 times, as U7 of Section 7.2 proposes.

The build of commit `d4f163fd6` wrote the sector on the unit on 2026-12-30, with the expected CRC, and changed nothing else but its package (Section 4.2.2 of `docs/research/hardware.md`).

That sector was `0xD5000..0xD6000`, which no longer belongs to the store. The build now writes `0xF7000..0xF8000`, the second sector of the place `0xF6000..0xFA000`. The build of commit `ab1a82eaf` did so on the unit on 2027-01-01, again with the expected CRC and no other change but its package. Section 4.2.3 of `docs/research/hardware.md` gives the values and says what this run does not show.

The pattern stays in the sector, and the store finds a project only by its header in the first page of a place. A test on the host and the check of the full build in the emulator start with the pattern: the place is empty, and it takes projects.

#### 7.1.3. The Address Test

A look at the store proves nothing about the address on the bus if the store is blank. After each look at the start, the routine therefore also reads 256 bytes at each of four addresses of the application, and compares them with what the window shows there: `0x04000`, `0x5E5C3`, `0xA1A3C`, and the last 256 bytes of the application. The coordinating agent allowed these reads on 2026-12-29, because the owner had allowed a build that only reads.

- The two middle addresses differ in each of the 20 bits that the chip uses. A bit that is lost or stuck, a shift, or bytes in another order therefore reads another place. The function `send_read_address` sends these addresses, and `send_write_address` those of an erase and of a program. The test of the addresses thus covers the bus and the order of the bytes, and the tests on the host and the trials of Section 5.7 cover the function that writes.
- No first byte of the four addresses is a command that permits, begins, or ends a write, for a chip that takes it for a command. The two middle addresses begin with `05` and `0A`, and the first address with `00`. The last one lies behind `0xA1A3C`.
- A first byte that is lost, repeated, or 0 also leads elsewhere, and a test on the host tries each of these faults, every single bit, and three wrong orders of the bytes. This matters because the read of the identifier sends one byte only. The driver sends four bytes in a row for the first time when it reads at an address.
- A place counts only if no other of the four holds the same bytes.
- The chip holds the application scrambled, so the plain range covers one or two sectors of it during the comparison. The routine runs from RAM with interrupts closed, and puts the range back on the store and discards the lines before any code in flash runs. If it cannot do that, it resets the cores.
- The routine keeps the 256 bytes that the window showed before the comparison. Once the range is back and the lines are discarded, it reads them through the window again. If one differs, code in flash would not run correctly, so the routine resets the cores.
- The routine reads no page and no address if the identifier or a status register is not the expected one. The answer then holds the identifier and both registers, and the CRC of the pages is 0.
- The routine refuses an address below `0x04000` or one that reaches beyond the application area. The answer to the host holds only which places match, not what they hold.
- If one place does not match, the driver refuses every operation until the next start, with the refusal 19. A fault that also moves the addresses of the store is found before that, if the store or the wrong place holds data. The look then ends with the refusal 17.

The test finds a fault that is there at every read. It cannot exclude one that comes only now and then.

#### 7.1.4. The Sector of Step 2

M-Flasher has already written and restored the sector `0xD0000` on the unit (Section 4.6 of `docs/research/device-safety.md`). It is still the wrong choice for the first erase by this driver. The routine sends an address as three bytes, and the chip has 1 MiB, so it probably ignores the upper four bits of the first byte (inferred). The table shows where an erase of a sector would go (calculated):

| Fault in the address bytes | With `0D 00 00` | With `0D 50 00`, as in the first run | With `0F 70 00`, as in the second run and at present |
| --- | --- | --- | --- |
| None | `0xD0000` | `0xD5000` | `0xF7000` |
| Order reversed | `0x00000`, the boot area | `0x05000`, the application | `0x07000`, the application |
| First byte sent as 0 | `0x00000`, the boot area | `0x05000`, the application | `0x07000`, the application |
| Middle byte sent as 0 | `0xD0000` | `0xD0000`, in the former store | `0xF0000`, in the store |
| First two bytes swapped | `0x00000`, the boot area | `0x00000`, the boot area | `0x00000`, the boot area |
| First byte lost, and a 0 follows | `0x00000`, the boot area | `0x00000`, the boot area | `0x00000`, the boot area |

REC can bring back a damaged application, but not the boot area. No sector of the store avoids the last two rows, because the lower four bits of the middle byte are 0 for each sector. The choice of the sector is therefore only one barrier. The other is the address test. The protection of Section 5.4 would be a third, but it is not built.

#### 7.1.5. The Build That Saves

This is step 3. `vave-firmware-store` is the release build with the feature `store`. It takes the place of `vave-firmware`, so it is audible, and the owner has to be present. It is flashed only after steps 1 and 2 have succeeded and all its checks have passed. For version 0.12.0, the owner decided that it needs neither the protection of Section 5.4 nor a tested recovery dongle (OD-240), and accepted that REC cannot bring back a damaged boot area. After the trials of a program had changed what the owner had been told, the owner gave the same answer again, with a condition: the image counts the bytes that it sends to the chip, and the trials show that the count works. A build that saves without it is not flashed. The routine counts with the step of Section 5.7, which stands for the number of bytes and also names the command. The build of step 1 from the same commit should run once more before it, because it also tests that CPU1 can wait (Section 4.6), and it holds no routine that writes. The owner does these tests in this order:

1. Start the unit. The interface shows an empty project, because the store holds no project. It holds old data of the stock firmware (Section 7.1.9). SAVE is dark. A red sign at the start means that the driver refuses, and the test ends.
2. Set a note, stop the song, and press SAVE, which is lit. A green sign shows during the save, and SAVE is dark afterwards. A red sign means that nothing was saved.
3. Switch the unit off and on. The list shows the project. Open it and play it.
4. Change it, save it, and save copies in the other places. Delete one of them. Restart the unit and look at the list again.
5. An agent reads the whole flash with M-Flasher. Everything outside the package and the store has to equal the backup.
6. Fill a song with many notes in all tracks, save it, and leave one place empty. Copy it with EDIT, and switch the unit off while the green sign shows. This is the only cut of the power, and it comes last (OD-228). A copy of a full song takes more than 1 s (Section 4.6). The sign shows only after 0.2 s, so it may not show at all while a small project is saved. After the start, the original and all other projects have to be whole. Write down whether the place of the copy is empty or the copy opens. If it opens, the copy may have ended before the cut, and the test proves nothing about a cut. A second cut needs a new decision of the owner.
7. An agent reads the whole flash once more, and compares it as before.

Step 6 is safe for the application only because the driver writes nothing but the store. If the unit does not start after it, REC at power-on leads to download mode, and the application is flashed again.

#### 7.1.6. Conditions of Step 2

The first of these points is met, and the owner decided on the other two on 2026-12-30, as the coordinating agent reported:

1. The address test had to show four matches on the unit in step 1, and it did.
2. Step 2 is flashed without the protection of Section 5.4 (question 3).
3. It is flashed without a recovery dongle (question 4).

The identifier, the status registers, and the control word that step 1 reads have to be those that the driver expects. They were, and the mask of the stable bits of the control word is set from them.

#### 7.1.7. Hashes

The driver, `flash_store.rs`, `flash_sector.rs`, and `flash_answer.rs` are on the dependency list, so steps 1 and 2 change the dependency hash and not the core hash. The features `store-read` and `store-sector` are not attested. `just flash` therefore asks the owner at the terminal, and `just flash-approved` needs their approval in the chat (Section 5.2 of `docs/design/device-access.md`).

#### 7.1.8. Gate

A build is refused unless its features are exactly those of its name, and unless `vave-hal` has exactly the features that belong to them. A trial on 2026-12-24 had shown that a declared feature could otherwise bring code that erases flash into a build without a change of either hash (Section 5.1 of `docs/design/flash-gate.md`).

#### 7.1.9. Old Data in the Store

On the unit, `0xEA000..0xF2000` and `0xFA000..0xFE000` hold data of the stock firmware (Section 4.2 of `docs/research/hardware.md`). These are the places 0, 1, and 4. A place counts as free unless its first page holds the header of a project with the right mark and checksum (Section 7.4 of `docs/design/project-format.md`), so the first save erases the first sector of each of these places.

Tests on the host and in the emulator start with noise in the whole store, and with an update of other firmware: each sector begins with the record of a file, and 256 bytes before its end lies a request to run the update, both with right checksums. The test on the host also fills only the two ranges. In each case the start changes nothing and shows no project, and saves, restarts, and a deletion work.

### 7.2. Measurements

| Number | Question | Measurement | Step |
| --- | --- | --- | --- |
| U1 | In which state does M-Bootloader 3.1 leave the controller? | Read `0x40204`, `0x4020C`, and `0x40300`, and the direction and level of `PD2` and `PD3`. Read `0x40200` 100,000 times, and count for each bit how often it was 1. Bit 31 shows a busy controller, so it may change. Send the values in a status message. | 1, with 16 readings of `0x40200` only. Answered for these: only bit 31 changes. The base `0x4020C` is `0x4000`, because the driver refuses any other. The rest is open. |
| U2 | Does the window descramble the store before the plain range is set? | Read a blank sector through the window. `FF` means plain, and noise means descrambled. | Open |
| U3 | Does SPI0 work after the switch to 320 MHz? | Read the identifier at every look, and count the looks that differ | 1. Answered: yes, no look differs. |
| U4 | Are protection bits set? | Read both status registers | 1. Answered: no, `00` and `02`. |
| U5 | Does the plain range work? | Set it, and compare the first page of each place through the window with raw transfers | 1. Answered: yes. The blank pages show as `FF`, and the four places of the application show the bytes of the chip. |
| U6 | How long does a raw read of 256 bytes stop both cores? | TIMER4 before and after a look, which reads 5 pages | 1 and 2. Answered: at most 1.80 ms for 5 pages with the identifier and the status, so about 0.36 ms for each page (calculated). |
| U7 | How long does an erase take on this chip, and how long are interrupts masked at most? | 20 erases of the sector with TIMER4, both when blank and when programmed, and the time from closing to opening the gates. The chip is rated for 100,000 erases. | 2, with one erase for each command. Two erases of blank sectors took 14.5 and 15.0 ms, as the whole call of the driver. The erase of a programmed sector and the 20 repeats are open. |
| U8 | How long does a page take? | 16 pages with TIMER4, and then zeros over the same pages, which the store relies on | 2, without the zeros. Answered: the longest of 16 took 2.15 ms in the first run and 2.70 ms in the second, as the whole call of the driver. |
| U9 | Is `flushinv` needed, and does it work? | Read the sector through the window before a write, after it without `flushinv`, and after `flushinv`. Compare each with a raw read. | 2, only after `flushinv`. The window showed the new bytes. The build had not read this sector through the window before, so this does not show that `flushinv` removes an old line. The store reads back every page that it writes, so a save in step 3 fails if it does not. Step 1 does not answer it either. The application went on after its lines had been shown plain and discarded again, which agrees with a `flushinv` that works, but the cache may also have dropped these lines by itself. |
| U10 | Do the audio output and USB survive the pause? | Count missed blocks, and exchange a keep-alive message after each erase | 2, only USB. USB answered during and after the write in both runs. One block of the silent output came late in each. |
| U11 | Does CPU1 stop and go on? | 1,000 raw reads with a running CPU1 that checks its own work. This needs an image that starts CPU1. `vave-firmware-store-read` and `vave-firmware-store` make 32 at each start (Section 4.6). | 3, before the first write |
| U12 | How long does a whole save take, and its longest step? | Save the usual and the largest project | 3 |
| U13 | Does a project survive a restart and a watchdog reset between two steps? | Stop the main loop after each step of a save in turn, so that the watchdog resets the cores, and load | 3 |
| U14 | Does it survive a cut of the power during a write? | The owner switches the unit off during a save. Only the store is being written then. This comes last. | 3 |
| U15 | Does the volatile protection work, and does one byte leave the second register as it is? | Protect the whole chip with `50`, `01`, and `18`. Read both registers, program a page of the blank test sector, and check that it is still blank. Then set `6C`, read both registers, program the same page, and check that it holds the data. Restore the register, and compare the CRC of the boot area with the one before. A test that a write to the boot area fails is left out, because it would damage the area if the protection did not work. | None, because neither step 2 nor version 0.12.0 has the protection. Needed before it is built. |
| U16 | Does an erase disturb other cells? | A CRC of `0xE0000..0xF0000`, with the unit data in it, and of the store before and after the 20 erases of U7, and again after U12 | 2, 3 |

U7 and U8 decide the times in Section 7.7 of `docs/design/project-format.md`. If U5 or U9 fails, the driver uses the raw reading of Section 4.5, and the interface changes.

U16 matters because the store begins at `0xEA000`, inside the block of 64 KiB at `0xE0000`. The unit data in `0xE8000..0xEA000` and the end of a large application lie in the same block. Whether many erases of one sector can change cells elsewhere in its block is not stated in the data sheet of the UC25HQ80. A damaged application can be brought back with REC. The unit data can be brought back only from a backup of this unit.

### 7.3. Messages

| Message | Meaning | Builds |
| --- | --- | --- |
| `F0 7D 56 42 09 F7` | Asks for what the looks at the start have found. The answer starts with `F0 7D 56 42 0A`. | `vave-firmware-store-read`, `vave-firmware-store-sector`, and `vave-firmware-store` |
| `F0 7D 56 42 0B F7` | The first one prepares the next start and restarts the unit, and one in a prepared start orders the write (Section 7.1). It gives no answer. | `vave-firmware-store-sector` |
| `F0 7D 56 42 0C F7` | Asks how far the write has come. The answer starts with `F0 7D 56 42 0D`. | `vave-firmware-store-sector` |

Both answers have 44 bytes. In the first one, after the command come the version 1 and seven numbers of 32 bits, each in 5 bytes of 7 bits with the higher ones first: the refusal, the looks, the looks that differ, and the blank places, one byte each, then the identifier, both status registers with the four bits of the address test, the bits of `0x40200` that were 1 in every look and those that were 1 in some look, the CRC-32 of the first pages of all places, and the ticks of the longest look. In `vave-firmware-store`, each save, copy, deletion, and load replaces the refusal by the reason why it failed, or by 0. Before the first request, it can also name a reset during a write (Section 4.6). A number below 64 is a refusal of the driver, and one from 64 on is the number of a `KeepError` of `vave-demo`, such as 66 for a project that cannot be read or 70 when every place has failed. `vave-recovery` holds the type `FlashAnswer`, and `vave-unit flash-chip` prints it. The second one has the same form. Its numbers are the state, the code of a refusal, and the count of finished operations, one byte each, then the ticks of the erase, those of the longest page, and the CRC-32 of the sector, followed by three zeros. Its type is `SectorAnswer`. No message carries an address, a length, or data.

## 8. Open Questions

Questions for the owner:

1. Answered on 2026-12-29: the owner allowed the three steps of Section 7.1 (OD-228).
2. Answered on 2026-12-29: the unit is switched off once during a save, as the last test of step 3 (OD-228).
3. Answered for step 2 on 2026-12-30: the driver does not protect the boot area with the protection bits of the chip (Section 5.4). The owner gave the same answer for step 3 as version 0.12.0 on 2026-12-31 (OD-240), before the trials of a program without the step (Section 5.7) were known. The question for version 0.12.0 was therefore asked again.
4. Answered for the same steps on the same days: no recovery dongle is built and tested before them. For version 0.12.0, this question was asked again for the same reason. Nothing that has been tried so far can repair a damaged boot area.

   New answer to questions 3 and 4 for version 0.12.0, on 2026-12-31: neither is needed, on the condition that the image counts the bytes that it sends to the chip and that the trials show that the count works (OD-240).

11. Settled on 2026-12-31 by the coordinating agent, within the conditions of a review of 2026-12-30: the driver may make several operations for each feed of the watchdog (Section 4.6). The review asked for four things:

    - The audio path and the USB poll still have to report after each operation.
    - The pause stays outside the masked part.
    - The time of the last feed comes from a real feed. This is met only by inference (Section 5.3). A report from the recovery core would be better, but changes its attested hash.
    - The change gets its own run with a power cut at every operation, which `just check-device-store-projects` makes.

    A limit of 1.5 s after a long pause was also considered. It would leave 2 s of the 8 s and save little time, because the pauses are only a part of a save.

Technical questions:

5. Does the screen stay on during a save? Its DMA reads RAM and may go on, but whether the display shows faults during the pauses is unknown.
6. Do both processors share one cache for data? No source that was read answers this.
7. What does the ROM do if the chip is still busy after the reset of the cores? felucca-bsp states that this is unknown [BSP-WAIT].
8. What does stock V15 do with projects of this firmware in the store? Its declared configuration area covers `0x93000..0xE9000`, and on this unit it used only `0xE8000`. After a return to V15, it could erase them, or find data that it does not expect (inferred). A restore of the backup clears the store.
9. Can a stored project look like an update request to M-Bootloader? When no application can be started, it searches the flash from the end for a request of 80 bytes at offset `0xF00` of each sector, with a fixed marker and a CRC of 16 bits (Section 6.2 of [MBOOT-SPEC]). The store has 20 such places. By chance this is very unlikely, but a project from elsewhere could hold such bytes on purpose. The store could leave out these 80 bytes, or M-Bootloader could be shown to refuse them. This has to be settled before projects can be loaded from a computer.
10. Is suspending an erase worth its risk for saving during playback, which is a later feature? The UC25HQ80 has the commands, with at least 200 us between two of them (page 54 of [UC25HQ80]). They were measured only on the P25Q80 [WIKI-FLASH].

## 9. Registers

HW-2 of `docs/rust-coding-standards.md` asks for a source for each register:

| Address | Use | Source |
| --- | --- | --- |
| `0x40200` | Control of the controller: bit 0 on, bits 8 to 11 read mode, bit 31 busy | [RUST-RAM] [BSP-FLASH] |
| `0x40204`, `0x4020C` | Its speed and its base in flash, only read | [MBOOT-SPEC], Section 2 |
| `0x40300` | Descrambling: bit 0 on, bit 1 plain range on | [BSP-FLASH] |
| `0x4030C`, `0x40308` | First and last address of the plain range, as addresses of the window. They can only be written. | [BSP-FLASH] |
| `0x5101C` | Bit 5 gives the pins to the controller | [RUST-RAM] [BSP-FLASH] |
| `0x500C0`, `0x500C8` | Output and direction of port D. Bit 0 selects the flash chip. Bits 2 and 3 are `WP#` and `HOLD#`. | [RUST-RAM] [BSP-FLASH], and [MBOOT-FLASH] for bits 2 and 3 |
| `0x11C00`, `0x11C04`, `0x11C08` | SPI0: control, speed, and data | [RUST-RAM] [MBOOT-SPEC] |
| `0x01EEE008` | Bit 14 shows an idle cache | [RUST-RAM] [BSP-FLASH] |
| `0x01EEE004` | CPU1: bit 1 holds it, only read | [BSP-ACCESS] |
| `0x41300` | Control of the memory-copy unit, only read. It works while bit 1, the start, is set and bit 7, the end, is not. | [RUST-DMA] |
| `0x12E00`, `0x12E1C`, `0x12E20` | The audio output, only read: control with bit 11 for a running output, address of the buffer, and words of one half | [RUST-AUDIO] |
| `0x01C7FE04` | Vector 1, the entry of exceptions, only read | [RUST-RAM] |
| `0x10804` | Count of TIMER4, 24 MHz | [RUST-RAM] |
| `0x10000` | Bit 4 resets the cores | [RUST-RAM] [BSP-FLASH] |

`fm1` sets the speed register to 3 and expects 15 MHz from a bus clock of 60 MHz [RUST-RAM]. After the switch to 320 MHz that bus runs at 53.3 MHz, which gives 13.3 MHz (calculated). The slowest limit of the UC25HQ80 is 50 MHz for the command `03` (page 52).

## 10. Security Considerations

The threat is a fault in this firmware, not an attacker. A crafted project cannot influence an address, because the store passes only a place, a sector, and a page. Physical access and the update path are out of scope.

- The module `device` holds unsafe code for registers, for the assembly instructions, and for the slice of the window. Every other part is safe code.
- The driver adds no dependency and no build script. If code is taken over from `fm1` or felucca-bsp, its licence allows it.
- Sections 5.5 and 5.7 state the residual risk.
- Question 9 is the one place where the content of a project could matter outside the store.
- The key of the chip is never read or written. The tests in the emulator use a key of their own.

## 11. Operational Considerations

The device part supports only the FM-1. Three Cargo features are off by default. `flash-read` links the routine that only reads. `flash-sector` adds the writing routine, limited to `0xF7000..0xF8000`. `flash-store` lets it write the whole store. Images without them hold no code of the driver. `vave-firmware-store-read` turns `flash-read` on, `vave-firmware-store-sector` also `flash-sector`, and `vave-firmware-store` and `vave-store-check` turn on all three.

| Failure | Result | Recovery |
| --- | --- | --- |
| A check at the start fails | The firmware runs with the demo song and without storage. A red sign shows for a second at the start. | Restart the unit |
| A check before an operation fails, or SPI0 fails before one | A refusal. Nothing was written in this operation, and no place counts as failed. | Save again. After an error of SPI0, restart the unit first. |
| The battery count is too low or missing | Nothing was written, and a red sign shows for a second | Charge the unit, and save again |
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
- [RUST-AUDIO] fm1-rust, `fm1/src/audio.rs`, and the registers of `ALNK0` in `wl82-pac/wl82.svd`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-DMA] fm1-rust, `fm1/src/usb_midi/copied.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-PARTITION] fm1-rust, `fm1/src/storage/partition.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-RAM] fm1-rust, `fm1/src/storage/chip/ram.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-STORAGE] fm1-rust, "Flash storage" in `fm1/README.md`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [UC25HQ80] UCUN Technology, "UC25HQ80 Ultra Low Power, 8M-bit Serial Flash Memory with Dual, Quad SPI", Version 1.2, 2022-01-04, <http://www.ucuntech.com/uploads/20220324/d8602ea203b2303c2162d067ce715c4c.pdf>.
- [WIKI-FLASH] FM-1 wiki, Flash Storage, 2026, <https://fm1-dev.github.io/wiki/Flash-Storage.html>.
