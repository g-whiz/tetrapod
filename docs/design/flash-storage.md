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
- RAM routine: The one function that sends commands to the flash chip.
- standstill: The state in which the audio buffers hold only zeros and CPU1 does not use flash.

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

The measured erase of the P25Q80 took twice its typical value, so the data sheet of the UC25HQ80 is no safe basis for this unit either. Until the unit has been measured, the design counts with 20 ms for an erase and 3 ms for a page, the largest values of both data sheets.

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
4. In the routine, close both gates of the interrupts, and check the standstill of CPU1 again.
5. Wait until the cache and the controller are idle, for a bounded number of polls. Save the registers, turn the controller off, and take the pins.
6. Calculate the address, and compare it with the range of the store. Only then send `06`, and read the status. If the chip is busy or did not accept `06`, send `04` and skip step 7.
7. Send `20` with the address, or `02` with the address and the page.
8. Read the status until the chip is ready. Then send `04`, so that no permission to write remains.
9. Discard the cache lines of the sector or page.
10. Restore the registers and the pins, turn the controller on, and open the gates as they were.

The routine never returns while the chip is busy. If the chip is still busy after 2 s, or if SPI0 does not finish a byte, the routine sends `66` and `99`, which end the operation in the chip, waits 20 ms, and resets the cores. The store then finds an interrupted save at the next start, which Section 7.3 of `docs/design/project-format.md` covers.

The limit of 2 s is the one of `fm1` and felucca-bsp [RUST-RAM] [BSP-WAIT]. The watchdog expires after 8 s, and the service interrupt feeds it every 250 ms while all parts of the firmware make progress, so it does not cut the wait short (calculated from Section 5 of `docs/design/recovery-core.md`). The count of failed starts is 0 once the firmware has run for 30 s, so one such reset does not lead to download mode.

The data sheet of the UC25HQ80 describes `66` and `99` and gives 40 us until the chip is ready again (Section 9.37 and page 53). felucca-bsp states that the P25Q80 has both commands and waits 20 ms [BSP-FLASH].

### 4.4. Reading

`bytes` returns a slice of the window. At the start, the driver sets the plain range to exactly the store, with interrupts masked, and discards the cache lines of the store. The rest of the window stays descrambled, because the code of the firmware lies there.

The alternative was to read with raw transfers. It needs no plain range and no `flushinv`, but each transfer stops both cores, so a project could never load beside playback. It would also change the interface, because a place of 16 KiB would need a buffer in RAM.

Only CPU0 reads the store. Whether `flushinv` on CPU0 also discards the lines that CPU1 uses is unknown, and this rule makes the question irrelevant.

### 4.5. Standstill

The glue brings about the standstill before the first step of a save or a deletion, and ends it after the last one:

1. Stop playback, fade the output out, and end all voices and tails.
2. Let CPU1 finish its job, and give it no new one. It then waits in a loop in RAM and says so with an exact word in shared RAM. CPU0 waits at most 5 ms for it.
3. Fill both halves of the audio buffer with zeros, and let the audio interrupt go on with zeros.

`fm1` has a protocol for step 2, which clears late answers and lets CPU1 go only after the controller is on again [RUST-RAM]. The driver follows its rules. It takes CPU1 as absent only if the hold bit, bit 1 of `0x01EEE004`, reads 1.

Between two steps, the main loop draws the progress and polls the controls. The service interrupt also runs there and feeds the watchdog. The longest pause is one step that erases sector 0, with 23 ms by the times of Section 3.2 (calculated).

Loading and scanning only read the window. They need no standstill.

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
| A check follows every path through the linked routine. It refuses a call, a jump, or a constant outside RAM, and each store to the data register of SPI0 outside this routine. | Code that the compiler moved to flash |

### 5.2. At the Start

These checks run once and only read. If one fails, the firmware goes on without storage, says so on the screen, and sends no `06` until the next start:

1. The identifier of the flash chip is `0xB36014` or `0x856014`.
2. The controller is on, its read mode is one of 0 to 3, and its base is `0x4000`. In a continuous read mode, the chip could take a command for an address [RUST-RAM].
3. The header of the installed application gives a size that ends below `0xC8000`. `fm1` makes the same check for its own partition [RUST-PARTITION].
4. No protection bit of the chip covers the store. The chip would ignore an erase without an error (note 2 of Table 6.1 in [UC25HQ80]).
5. TIMER4 counts, because every time limit depends on it.
6. The first page of each place reads the same through the window as with raw transfers. This finds a wrong plain range, a wrong base, and a wrong cache state at once.

The raw transfers of checks 1, 4, and 6 stop both cores for a short time, so they run before CPU1 and the audio start.

### 5.3. Before Each Operation

| Check | Where |
| --- | --- |
| The checks of the start have passed | Before the RAM routine |
| The RAM routine equals its original in flash, word by word | Before the RAM routine, because the original is unreadable later |
| Both halves of the audio buffer hold only zeros | Before the RAM routine |
| The caller runs on CPU0, both gates are closed, and CPU1 is held or has answered | In the RAM routine |
| The address, calculated in the routine from place and sector or page, lies in the store. An erase begins on a sector, and a program covers one whole page. | In the RAM routine, before `06` |
| The chip is idle and has accepted `06` | In the RAM routine, before the erase or program |

The bounds of the store are constants inside the instructions of the routine. A table in RAM could be overwritten, and one in flash cannot be read at that moment.

The routine sends only the commands `9F`, `05`, `35`, `03`, `06`, `04`, `20`, `02`, `66`, and `99`. It holds no command that erases more than a sector, and none that writes the status registers.

### 5.4. Rejected: Protection Bits of the Chip

The UC25HQ80 can refuse writes by itself. One setting protects `0x00000..0xC0000`, which covers the boot area and most of the firmware, and the command `50` makes it last only until the power goes off (Table 6.1 and Section 9.3 of [UC25HQ80]).

This is rejected for the first version, for three reasons:

- The same status registers hold the bit that the four-line read mode needs and bits that can be written only once. A mistake there could keep the unit from starting for good.
- The setting survives a reset of the cores. M-Flasher could then fail to write the firmware until someone switches the unit off.
- It does not cover the unit data, because only one range can be protected.

### 5.5. What Remains

A fault in other code can still write to the registers of SPI0, or jump into the RAM routine behind its check. No protection of the chip against this was found that the sources describe well enough. The backups, M-Bootloader, and REC at power-on remain the answer to it, and REC does not help if the boot area itself is damaged.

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

The checks are these:

1. **Commands.** The runner reads every byte that goes to the flash chip. It fails on a command that Section 5.3 does not name, on an address of an erase or program outside the store, and on an erase or program without the steps of Section 4.3.
2. **Wrong addresses.** The runner calls the linked RAM routine directly with every place, sector, and page number from 0 to 255 and with random words. It expects no `06` for a value outside the ranges.
3. **Controller off.** From the moment the controller is off, every fetch and read has to come from RAM, and interrupts have to be masked. The check of the clock switch already works in this way.
4. **Pattern.** The flash outside the store holds a pattern. After every scenario it must be unchanged. This is the row "Only the store is written" of `docs/design/flash-gate.md`.
5. **Start.** With an unknown chip, another base, a continuous read mode, a set protection bit, a stopped TIMER4, or an application that is too large, the image sends no `06` and still runs.
6. **Refusals.** The same holds for sound in the audio buffer, for a CPU1 that does not answer, and for a RAM routine with one changed bit.
7. **Stuck chip.** A chip that stays busy leads to `66`, `99`, and the reset, and never to a fetch from flash.
8. **Whole store.** The firmware saves, deletes, and loads projects over many restarts. The emulator cuts the power at each erase and each program in turn, and the store has to load the old or the new version.

### 6.3. What the Emulator Cannot Show

- The real times, and whether the chip accepts the commands at this speed of SPI0.
- Whether `flushinv` discards what it should, and whether CPU1 has a cache of its own.
- Whether the plain range works as the sources say, with the key and the bootloader of this unit.
- What a cut of the power leaves in the cells of the chip.
- What a listener hears, and what a USB host does during the pauses.

## 7. Questions for the Unit

### 7.1. Order

The first image on the unit stays without flash code, as Section 11.3 of `docs/design/recovery-core.md` requires, because the recovery functions have to be proven first. Storage follows in stages, and each needs the result of the one before:

| Stage | Build | Writes flash |
| --- | --- | --- |
| A | The first image of the bootstrap session, which also reports a few registers | No |
| B | A test build whose routine holds only the reading commands. `check-flash-code` confirms that `06`, `20`, and `02` are missing. | No |
| C | A test build whose store is the single sector `0xD0000..0xD1000` | One sector |
| D | A test build with the whole driver and the project store | The store |

Stage C uses `0xD0000`, because M-Flasher has already written and restored this sector on the unit (Section 4.6 of `docs/research/device-safety.md`). It is far from both ends of the store, and the store was blank on this unit.

Every stage follows the rules of `docs/design/device-access.md`: the gate, a silent build, nothing connected except the USB host, and a charged battery. For the first run of stage C and of stage D, the owner approves the build and is present (proposal, question 1). After each stage, M-Flasher reads the whole flash, and everything outside the installed package and the store has to equal the backup.

### 7.2. Measurements

| Number | Question | Measurement | Stage |
| --- | --- | --- | --- |
| U1 | In which state does M-Bootloader 3.1 leave the controller? | Read `0x40200`, `0x40204`, `0x4020C`, and `0x40300`, and send the values in a status message | A |
| U2 | Does the window descramble the store before the plain range is set? | Read a blank sector through the window. `FF` means plain, and noise means descrambled. | A |
| U3 | Does SPI0 work after the switch to 320 MHz? | Read the identifier 1,000 times, and count the answers that differ | B |
| U4 | Are protection bits set? | Read both status registers | B |
| U5 | Does the plain range work? | Set it, and compare the store through the window with raw transfers | B |
| U6 | How long does a raw read of 256 bytes stop both cores? | TIMER4 before and after | B |
| U7 | How long does an erase take on this chip? | 20 erases of the sector with TIMER4, both when blank and when programmed. The chip is rated for 100,000 erases. | C |
| U8 | How long does a page take? | 16 pages with TIMER4, and then zeros over the same pages, which the store relies on | C |
| U9 | Is `flushinv` needed, and does it work? | Read the sector through the window before a write, after it without `flushinv`, and after `flushinv`. Compare each with a raw read. | C |
| U10 | Do the audio output and USB survive the pause? | Count missed blocks, and exchange a keep-alive message after each erase | C |
| U11 | Does CPU1 stop and go on? | 1,000 raw reads with a running CPU1 that checks its own work. This needs an image that starts CPU1. | B, later |
| U12 | How long does a whole save take, and its longest step? | Save the usual and the largest project | D |
| U13 | Does a project survive a restart and a watchdog reset between two steps? | Reset with a test command after each step, and load | D |
| U14 | Does it survive a cut of the power during a write? | The owner switches the unit off during a save. Only the store is being written then. This comes last and only if the owner wants it (question 2). | D |

U7 and U8 decide the times in Section 7.7 of `docs/design/project-format.md`. If U5 or U9 fails, the driver has to read with raw transfers, and the interface changes (Section 4.4).

U1 and U2 only read, but they add code to the first image. If they change a file of the dependency list, they have to be in the image before the bootstrap session and not after it.

## 8. Open Questions

1. Does the owner want to approve the first build that writes flash by itself, and be present? This project recommends it. The rules would let agents flash it unattended once the attestation is complete, because the store lies in the application area. (Owner)
2. Does the owner want the test U14, which switches the unit off during a save? The boot area is not touched, but a flash chip that loses its power during an erase is outside what its data sheet promises. (Owner)
3. Does the screen stay on during a save? Its DMA reads RAM and may go on, but whether the display shows faults during the pauses is unknown.
4. Do both processors share one cache for data? No source that was read answers this.
5. What does the ROM do if the chip is still busy after the reset of the cores? felucca-bsp states that this is unknown [BSP-WAIT].
6. What does stock V15 do with projects of this firmware in the store? Its declared configuration area covers `0x93000..0xE9000`, and on this unit it used only `0xE8000`. After a return to V15, it could erase them, or find data that it does not expect (inferred). A restore of the backup clears the store.
7. Is suspending an erase worth its risk for saving during playback, which is a later feature? The UC25HQ80 has the commands, with at least 200 us between two of them (page 54 of [UC25HQ80]). They were measured only on the P25Q80 [WIKI-FLASH].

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
| `0x10804` | Count of TIMER4, 24 MHz | [RUST-RAM] |
| `0x10000` | Bit 4 resets the cores | [RUST-RAM] [BSP-FLASH] |

`fm1` sets the speed register to 3 and expects 15 MHz from a bus clock of 60 MHz [RUST-RAM]. After the switch to 320 MHz that bus runs at 53.3 MHz, which gives 13.3 MHz (calculated). The slowest limit of the UC25HQ80 is 50 MHz for the command `03` (page 52).

## 10. Security Considerations

The threat is a fault in this firmware, not an attacker. A crafted project cannot influence an address, because the store passes only a place, a sector, and a page. Physical access and the update path are out of scope.

- The module `flash` holds unsafe code for registers, for the assembly instructions, and for the slice of the window. Every other part is safe code.
- The driver adds no dependency and no build script. If code is taken over from `fm1` or felucca-bsp, its licence allows it.
- Section 5.5 states the residual risk.
- The key of the chip is never read or written. The tests in the emulator use a key of their own.

## 11. Operational Considerations

The device part supports only the FM-1. A Cargo feature, `flash-store`, is off by default and links the driver, so that images without it hold no flash code (proposal).

| Failure | Result | Recovery |
| --- | --- | --- |
| A check at the start fails | The firmware runs without storage and says so | Look at the reason in the status message |
| A check before an operation fails | `FlashError`, and nothing was written. The store tries another place. | Save again |
| The chip did not erase or program | The store finds it when it reads back, and tries another place | Save again |
| The chip stays busy for 2 s | The unit restarts. The stored project is the old or the new one. | Save again. Edits that were only in RAM are lost. |
| The power fails during a save | As above | As above |

## 12. References

Pages and code were read on 2026-12-24.

- [BSP-ACCESS] felucca-bsp, `chip/fm1_flash_access.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-FLASH] felucca-bsp, `chip/fm1_flash.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-FLASH-DOC] felucca-bsp, `docs/FLASH.md`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [BSP-WAIT] felucca-bsp, `chip/fm1_flash_wait.h`, at c72d40e, <https://github.com/hugelton/felucca-bsp>.
- [MBOOT-SPEC] M-Bootloader specification, 2026-12-21, <https://raw.githubusercontent.com/jvitkauskas/m-bootloader/main/docs/SPEC.md>.
- [RUST-PARTITION] fm1-rust, `fm1/src/storage/partition.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-RAM] fm1-rust, `fm1/src/storage/chip/ram.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RUST-STORAGE] fm1-rust, "Flash storage" in `fm1/README.md`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [UC25HQ80] UCUN Technology, "UC25HQ80 Ultra Low Power, 8M-bit Serial Flash Memory with Dual, Quad SPI", Version 1.2, 2022-01-04, <http://www.ucuntech.com/uploads/20220324/d8602ea203b2303c2162d067ce715c4c.pdf>.
- [WIKI-FLASH] FM-1 wiki, Flash Storage, 2026, <https://fm1-dev.github.io/wiki/Flash-Storage.html>.
