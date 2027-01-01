# FM-1 Hardware

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2027-01-01 |
| Applies to | The M-VAVE FM-1, for the design of the firmware and of the hardware crates |

## Abstract

The FM-1 is built on a JieLi AC791N system on chip with two 32-bit cores, 578 KB of SRAM, no external RAM, and 1 MiB of flash. This document records its processor, memory, audio path, controls, and connections as published sources state them, with the confidence of each claim. It lists the hazards that affect audio code, where the sources conflict, and what has to be measured on the unit.

## 1. Scope

This document covers the hardware. `docs/research/device-safety.md` covers flashing and recovery, and `docs/research/feasibility.md` covers what the hardware can carry.

This project has read the flash of one unit (Section 4.2), timed instructions on it (Section 2.2), measured the clock of its own firmware (Section 2.3), compared the time for its sound with the emulator, timed its caches, and timed both cores together (Sections 2.4 and 2.5), started CPU1 (Section 2.6), and read the battery count (Section 8). Every other figure in this document comes from a source, and "measured" means that the source says it measured. The research was done on 2026-12-22, and Section 2.1 on 2026-12-23. It has two parts. The first read web pages, mostly through a tool that summarizes them. The second read the repositories of the main projects, and its result is used wherever the two disagree.

The Evidence column uses these words:

- Code: read in the source code or the documentation files of the cited project's repository.
- Datasheet: read in the chip maker's datasheet.
- Web: read on a web page, and not checked in a repository.
- Inferred: concluded here, and stated by no source.

A table without an Evidence column rests on web reading. Section 3.4 of `docs/writing-documentation.md` defines the confidence levels.

## 2. Processor

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| Family | JieLi AC791N, internal name WL82 | [OPEN] | Web | High |
| Exact part | Probably AC7911B8 | Section 10 | Inferred | Medium |
| Cores | 2, pi32v2 instruction set, 32-bit | [DS11] [JLSDK] | Datasheet, Web | High |
| Clock under the V15 bootloader | 360 MHz | [BSP] `chip/fm1_clock.h` [WIKI-BOOT] | Code | High |
| Clock under M-Bootloader 3.1, which this unit has | 360 MHz by its source code and specification. The clock registers on this unit agree (inferred, Section 2.3). | [MBOOT] Section 3.2 | Code | High |
| Clock under the V16 bootloader | 320 MHz | [WIKI-BOOT] [EVENKEEL] | Code | High |
| Clock in download mode | 48 MHz, measured by this project (Section 2.2) | [MBOOT] Section 10.4 | Code | High |
| Rated clock | Up to 320 MHz. The vendor warns of an extreme risk above 396 MHz. | [DS11] [JL-CLOCK] | Datasheet, Web | High |
| Floating point | Single precision in hardware, double precision in software | [JL-FPU] | Web | High |
| Cost of `f32` operations | Add or multiply 1.6 to 2 cycles, divide 3 to 4, a multiply followed by an add 3 to 4. A multiply-add in another project's test took 4.9 to 5.3 (Section 10). | [ISA-PROBE] [ISA-PAIRS] [MATRYOSHKA] [EVENKEEL], measured by those projects | Code | High for add, multiply, and divide. Medium for multiply-add. |
| Cost of other instructions | 1 cycle for arithmetic on integers. A taken branch costs 6 cycles at the end of a loop and 9 forward on this unit in RAM (Section 2.2), and 6.3 to 10 in the sources (Section 2.1). | [ISA-LLVM] [ISA-PROBE] [EMU-COST] [MATRYOSHKA], measured by those projects | Code | High, except for branches |
| CPU SIMD | None documented. Section 3 describes the separate vector unit. | [JLSDK] | Web | Medium |
| Interrupts | 128 vectors, 4 priority levels, registered per core | [DS11] [JLSDK] | Datasheet, Web | High |

JieLi publishes datasheets and an SDK with some binary libraries. No register manual, instruction set manual, or errata sheet was found. The community reference [ISA] fills part of that gap.

### 2.1. Cost of Instructions

Two groups measured single instructions on an FM-1, with code and data in SRAM. A third timed whole loops and routines from a warm cache. The figures are cycles, so they leave out cache misses.

- pi32v2-isa timed blocks of 256 copies with the cycle counter of the core at 96 MHz [ISA-PROBE], and later loops with TIMER4 [ISA-LLVM].
- fm1-emu holds a cost model from another project's probes, in eighths of a cycle of 240 MHz [EMU-COST].
- matryoshka timed routines over blocks of 128 frames at 359.9 MHz, with interrupts off, and took the fastest of 8 runs [MATRYOSHKA].

The unit of [EMU-COST] is not a cycle of the processor. Times 1.5, its figures match the other source: 10.1 cycles for a divide, 2.1 for an `f32` addition, and 7.5 for a call. This fits a processor that ran at 360 MHz while the probes counted ticks of 240 MHz (inferred). The table shows the converted figures (calculated).

| Instruction | [ISA-PROBE] and [ISA-LLVM] | [EMU-COST], converted |
| --- | --- | --- |
| Integer arithmetic, move, shift | 1 | 0.9 |
| 32-bit constant in 6 bytes | 1.5 | 1.7 |
| Load | 2 | 1.9 |
| Store | 1.5 or 2 | 2.1 |
| 32-bit multiply | 2 | 2.8 |
| 64-bit product | 2 | 4.7 |
| Integer divide | 10 | 10.1 |
| `f32` add, subtract, multiply | 2, not pipelined | 2.1 |
| `f32` multiply-add, `f32` divide | 4, 4 | Not given, 3.9 |
| Branch, not taken | 1 | 1.3 |
| Branch, taken forward | 7.5 to 10 | 9.8 |
| Branch, taken backward | 7.5 to 10 | 7.1 |
| `goto` | 7.5 | 7.9 |
| Call, `goto`, and return together | 22.5 | 22.9 |
| Push and pop of one register | 6 | 6.8 |

An instruction that uses a result too early waits for it [ISA-LLVM]. In RAM at 48 MHz, this unit showed only half a cycle of wait for a loaded value (Section 2.2.2), and at 320 MHz the whole cycle (Section 2.5.6):

| Result of | Wait of a next instruction that uses the value | Wait of one that uses it in an address |
| --- | --- | --- |
| Integer arithmetic, move, shift, constant | 0 | 2 |
| Load, 32-bit multiply | 1 | 3 |
| `f32` arithmetic, 64-bit product, divide | 0 | Not measured |

An `f32` instruction that is marked to run in parallel with a load or a store costs what the longer of the two costs: 2 cycles for a multiplication with a load, and 4 for a multiply-add with a load [ISA-PAIRS]. That test ran on an SMK-37, whose AC791N belongs to the same family.

[MATRYOSHKA] measured these loops and routines, in cycles for each frame with the loop included:

| Loop or routine | Cycles per frame |
| --- | --- |
| One load and one integer addition | 10.3 |
| 8 dependent `f32` additions and subtractions | 23.2 |
| 8 dependent `f32` multiplications | 23.3 |
| 4 dependent `f32` divisions | 22.3 |
| 4 times an `f32` multiplication and an addition | 22.3 |
| One-pole filter | 18.4 |
| State variable filter | 21.4 |
| Oscillator with a parabolic sine | 28.5 |
| 2 to the power of x, as a polynomial of degree 5 | 48.6 |
| 2 biquad sections | 67.7 |

Subnormal numbers cost nothing extra there. The four arithmetic loops contain no load. With 2 cycles for an addition or a multiplication and 4 for a division, they leave 6.3 to 7.3 cycles for the branch that ends each pass, with its counter (calculated). The first loop also leaves 6.3 after 4 cycles for the load, the addition, and the counter or a wait. The smaller costs that [MATRYOSHKA] gives for single operations come from subtracting this first loop, whose load and addition the others do not have (inferred).

The emulator of matryoshka has a timing model with similar costs: 7.5 cycles for a taken branch, 2 for a load or a store, and 1.6 for an `f32` addition [MATRYOSHKA-EMU]. Two numbers of the model are fitted to measurements: 720 cycles for a cache miss, and 0.1 cycle more for each instruction on either core while both work. Three builds that the fit did not use had 88 to 120 phases each. The mean times of the model were 1.03, 0.95, and 0.95 times those of an FM-1, with errors of 5.5 to 9.0% rms.

These waits and the price of a taken branch show that the processor is pipelined (inferred). No document of the chip maker about its pipeline was found, and the datasheet [DS11] does not mention one.

The cost of a branch does not depend on the directions that it took before, so no branch prediction shows. This holds for a short loop in RAM at 48 MHz. This project measured the same loop with branches that are always taken, never taken, alternating, and random (Section 2.2.2). Alternating and random directions cost the same, exactly the mean of always and never. [EMU-COST] measured 7.1 cycles for a taken backward branch and 9.8 for a forward one, and explains the difference with a prediction of loops. This project measured 6 and 9. The cost can depend on the direction of the jump without any prediction, and the cause of the difference is not known. The instruction set has `btbclr`, whose name suggests a branch buffer and whose effect is open [ISA-GAPS].

One point is open. Two independent additions took 2 cycles [ISA-PROBE]. The compiler of [ISA-LLVM] can mark an instruction to run in parallel with a 16-bit load or store, and its authors measured a gain of about 4%.

The hardware loop `rep` has no branch. One `rep` runs its body at most 32 times, and no interrupt is taken inside it [ISA-PROBE]. With a count of 32 or more in a register, code has to jump back to the `rep` (Section 5.9 of `docs/design/benchmark.md`).

The chip maker gives about 2.41 CoreMark/MHz and describes its runs as dual-core, at 320 MHz [JL-BENCH] (web, Medium).

### 2.2. Measurements on This Unit

Two versions of the timing program (`docs/design/ram-timing.md`) ran on 2026-12-23. The first one timed single instructions and older kernels, and the second one also the loads. Compare no kernel of one with the other: the kernels changed in between, and level 3 changed its meaning. In the first version it raised the whole program, and in the second only `vave-dsp` and `vave-mod`.

#### 2.2.1. First Version

This project measured the figures of this section on 2026-12-23, on the unit of Section 4.6 of `docs/research/device-safety.md`. The program was `vave-ram-timing` at commit `ab7fa1e`, once built with `opt-level = "s"` and once with `opt-level = 3`. The SHA-256 of the two files start with `5220218c` and `e2ccf667`.

The method is that of `docs/design/ram-timing.md`. The program ran in download mode on CPU0, with code and data in SRAM and therefore without a cache. The cycle counter of the core and TIMER4 both timed each sample. They agreed within 0.03 cycles for each instruction, and their ratio gave a clock of 48.00 MHz. Each figure is the median of 24 samples, or of 8 for `mod-full-8`, less an empty sample.

The kernel `mod-full-8` exists only in the measured versions. The present kernel `mod-two-tracks` runs 4 voices on each of 2 tracks, so its cost is another one.

A sample of single instructions holds 256 copies. The largest and the smallest sample differed by at most 3 cycles. Both builds gave the same figures within 0.02 cycles:

| Instruction | Cycles |
| --- | --- |
| Integer addition | 1.00 |
| 32-bit constant in 6 bytes | 1.50 |
| Branch, not taken | 1.00 |
| Branch, taken forward over one instruction | 9.00 |
| Loop that is only a branch with its counter, for each pass | 6.00 |
| Loop of an addition and a branch, for each pass | 7.00 |
| Load from one address | 2.02 |
| Load, and an addition that uses the value | 3.02 |
| Store to one address | 2.01 |
| `f32` addition, `f32` multiplication | 2.01, 2.01 |
| `f32` multiply-add, `f32` divide | 4.01, 4.01 |
| Call and return | 15.02 |

These figures agree with those of [ISA-PROBE] and [ISA-LLVM], except for three points:

- A branch that ends a loop costs 6 cycles, less than any source gives.
- A taken forward branch costs 9 cycles, which lies between 7.5 and 10.
- A load and an addition that uses its value cost 3 cycles, so no wait shows. The table of waits in Section 2.1 would give 4.

Compiled kernels cost this much. All outputs were equal to those of the emulator, bit for bit:

| Kernel | Unit | `"s"` | 3 |
| --- | --- | --- | --- |
| Oscillator | Cycles per frame | 54.2 | 23.6 |
| Filter | Cycles per frame | 91.4 | 88.5 |
| EQ | Cycles per frame | 279.9 | 269.5 |
| Drum hit, a compressed sample with a tone of 2 oscillators | Cycles per frame | 526.7 | 340.8 |
| Modulation of 8 voices on one track, the old kernel `mod-full-8` | Cycles per control tick | 58,025 | 36,897 |

Interrupts were not masked, but the samples show no sign of a periodic one:

- All 24 samples of the EQ took the same time, 0.7 ms, and so did those of the filter.
- The samples of the drum hit and the modulation vary about as much in the emulator, which has no interrupts. The largest and the smallest sample differ by this many cycles:

| Kernel | Unit at `"s"` | Emulator at `"s"` | Unit at 3 | Emulator at 3 |
| --- | --- | --- | --- | --- |
| Drum hit | 409 | 394 | 471 | 459 |
| `mod-full-8`, the old kernel | 1,020 | 907 | 563 | 478 |

An interrupt that adds the same time to every sample would not show in this comparison. The second version measured that directly.

These limits apply:

- The clock was 48 MHz. Whether a load or a store takes the same number of cycles at 320 MHz is open.
- The figures hold no cache miss, no work of CPU1, and no DMA for audio.
- One unit was measured, and each build ran once.
- Every load and store used one address, and every branch had a constant direction.

#### 2.2.2. Second Version

The program was built from commit `a9cd1b7`, and each of its two builds ran once, on the same unit and by the same method. The SHA-256 of the two files start with `d4c0a3df` for `"s"` and `188f0d2a` for 3. Each load has 8 samples, one for each block. All outputs were equal to those of the emulator, bit for bit.

The instructions of the first version gave the same figures again. These are new, and both builds gave the same figures:

| Case | Cycles |
| --- | --- |
| Load, and an addition that does not use the value | 2.52 |
| Loop with a branch that is always taken, for each pass | 16.02 |
| The same loop with a branch that is never taken | 11.01 |
| The same loop with alternating directions | 13.52 |
| The same loop with random directions | 13.52 |

- An addition that uses the loaded value costs half a cycle more than one that does not. Two loads in a row cost 2.02 each. The cause is not known.
- A sample of 239,987 cycles, which is 5 ms, took 3 cycles more than expected at both levels. No interrupt shows in it.

The single kernels cost this much:

| Kernel | Unit | `"s"` | 3 |
| --- | --- | --- | --- |
| Oscillator | Cycles per frame | 21.1 | 13.1 |
| Filter | Cycles per frame | 53.7 | 50.5 |
| EQ | Cycles per frame | 183.1 | 157.9 |
| Drum hit | Cycles per frame | 176.2 | 183.7 |
| Modulation of 8 voices on one track, the old kernel `mod-full-8` | Cycles per control tick | 18,365 | 16,185 |

A block of each load cost this many cycles on CPU0. Section 5.1 of `docs/design/benchmark.md` describes the loads. These figures include the 51 cycles of an empty sample, which the figures of the instructions and single kernels leave out:

| Load | Slowest at `"s"` | Mean at `"s"` | Slowest at 3 | Mean at 3 |
| --- | --- | --- | --- | --- |
| Full load, `load` | 1,310,682 | 1,166,450 | 1,176,281 | 1,036,094 |
| Full load without the fade of replaced hits | 1,098,481 | 1,066,978 | 970,340 | 939,685 |
| Busy load, `load-busy` | 1,018,594 | 1,004,408 | 886,694 | 874,406 |
| One break track | 186,421 | 167,342 | 173,031 | 153,090 |
| One drum track | 344,849 | 284,225 | 324,119 | 265,584 |
| One synthesizer track | 200,855 | 197,032 | 179,676 | 176,439 |

- The fade of the replaced hits adds 212,201 cycles to the slowest block at `"s"` and 205,941 at 3. In the mean of 8 blocks it adds 99,472 and 96,408, by the sums of the stages.
- Level 3 takes 10% off the slowest block of the full load and 13% off that of the busy load (calculated).

These limits apply, besides those of the first version:

- One core rendered each load alone, from RAM, without a cache and at 48 MHz. The figures are therefore no proof that a load fits at 320 MHz.
- The kernels are those of commit `a9cd1b7`. Since then, the busy load has got 2 drum hits that replace others, a ring-down has taken the place of the fade of the replaced hits, and the break track plays one slice that replaces another.

### 2.3. Clock of the Firmware on This Unit

This project measured the clock on 2026-12-24, in the session of Section 4.9 of `docs/research/device-safety.md`, which names the unit, the build, and the commits. The firmware measures it at each start by timing 32,768 additions with TIMER4 (Section 3.4 of `docs/design/clock-and-status.md`).

- The result was "the firmware switched the clock to 320 MHz", so the switch from 360 to 320 MHz works on this unit.
- The clock was 319.9 to 320.2 MHz, if an addition takes one cycle. The records in RAM after two proofs held 2,457 and 2,458 ticks of the 24 MHz crystal, which are 320.1 and 319.9 MHz (calculated). The status answers after restarts gave 319.9 and 320.2 MHz, and the latter means 2,456 ticks (calculated).
- The firmware switches only if it finds the clock registers as the V15 bootloader leaves them, apart from reserved bits. M-Bootloader 3.1 therefore hands over that state, which means 360 MHz (inferred). The speed before the switch was not measured.

One unit was measured, with the test build.

### 2.4. Sound and Display Compared With the Emulator

On 2026-12-27, this project ran the silent test build of commit `520f8086` on its unit. The branch of that commit is not merged. The build computes the simple sounds of `vave-demo`. The firmware timed its own blocks of 256 frames, and its status message gave the mean of each interval of about 5 s. While the song played, the means were 90 to 105% of the time of a block.

The table compares the unit with two figures from a profile of the same build in the emulator, made by this project. The plain count takes one cycle for each instruction. The calibrated estimate uses the costs of single instructions from Section 2.2, as the estimates in Section 5.5 of `docs/design/benchmark.md` do. All shares are of the time of a block:

| State of the song | On the unit (measured) | Plain count | Calibrated estimate | Unit divided by plain count (calculated) | Unit divided by calibrated estimate (calculated) |
| --- | --- | --- | --- | --- | --- |
| Stopped | 67% | 28% | 43% | 2.4 | 1.6 |
| Scene 15 | 93% | 43% | 63% | 2.2 | 1.5 |
| Scene 17 | Up to 105% | 49% | 73% | Up to 2.1 | Up to 1.4 |

- The scenes were matched to the intervals by the times in a video. The row of scene 15 holds the interval that fits it best.
- While the song was stopped, about 451,000 cycles of a block are missing from the calibrated estimate (calculated for 320 MHz). Misses of the instruction cache are the likely cause (inferred).
- The display fell from 25 pictures per second while the song was stopped to between 0 and 2 while it played. The main loop draws only when no block is due, so nearly no time was left for drawing.
- Blocks came late in the intervals whose mean was above 100%.

The model of Section 2.5.9 gives 0.95 times the measured mean while the song is stopped, and 1.8 to 1.9 times while it plays (Section 8.2 of `docs/design/instrument.md`).

One build ran on one unit. The clock was not recorded with these figures. Section 2.5 holds the measurement of the full sound engine.

On 2026-12-29, the release build of commit `7d7a40aad` ran on the unit. It is the first build with sound that plays the real engine and renders the synthesizers on CPU1. The status message gave these values while the song was stopped (measured):

- The mean block took 27.2% of its length and the slowest one 29.0%. No block was late.
- The display had 24 pictures per second. This count leaves out the water (Section 8.2 of `docs/design/instrument.md`).
- No fault was set, so CPU1 had started and rendered. The bits for a plug and for a stereo output were 0.

No value was read while the song played. One unit ran the build. Neither its revision nor the clock from the status message was recorded.

On the same day, the release build of commit `d65a4c5c6` ran on the unit. It adds the insert effects with their options, the modulators, the 8-point interpolation of the breaks, and a list for the code in RAM from the scenes with all of this. In the first 34 s after its start, with no song playing, the status message gave these values (measured):

- The mean block took 30.3% to 30.4% of its length and the slowest one 32.8%. No block was late.
- The display had 25 pictures per second.
- The clock was 320.1 MHz, and no fault was set.

This is about 3 points more than the build before it needed at rest. No measurement says which of the changes causes it.

The same start of this build then ran for more than 5 hours. After 19,388 s, with a song that the owner had set up, the status message gave these values (measured):

- The mean block took 39.2% of its length and the slowest one since the answer before 43.1%.
- No block had been late since the start.

Nobody recorded the settings of that song, or whether it played at that moment. These values therefore cannot be compared with the model for a scene (Section 8.2 of `docs/design/instrument.md`).

At about 20:45 UTC on the same day, the release build of commit `82b225696` was written, and its write was verified. It adds a sound for each chop, FM and noise for the drum kit, and the modulators for the effects, the mixer, and the sampler. At 26 s after its start, the status message gave these values (measured):

- The mean block took 30.9% of its length and the slowest one 33.2%.
- No block was late.

The write covered 173 sectors, `0x04000..0xB1000`. That of commit `d65a4c5c6` covered 168 sectors, `0x04000..0xAC000`.

The owner played this build on the same day and noticed no dropouts of the sound. The owner has not yet judged the breaks, the headphones, and the new drum sounds. At 1,717 s after its start, the status message gave these values (measured):

- The mean block took 39.3% of its length and the slowest one 43.1%.
- No block had been late.

Nobody recorded whether a song played at that moment, so these values cannot be compared with the model for a scene either.

At about 03:13 UTC on 2026-12-31, the release build of commit `dd77b7a55` was written. It renders the reverb on CPU0. In the first 38 s after its start, the status message gave these values (measured):

- The mean block took 29.7% of its length and the slowest one 32.9%. No block was late.
- The display had 25 pictures per second.

Nobody recorded whether a song played, so these values cannot be compared with the model for a scene either.

The write covered 180 sectors, `0x04000..0xB8000`. By 2026-12-31, no release build had been measured while it played a known scene, and none with the reverb on CPU1 had run on the unit.

### 2.5. The Sound Engine Compared With the Estimate and With a Model of the Cache

On 2026-12-27, this project timed the songs of the real engine on its unit. The build was the silent test build of commit `1e7c2bbe`, whose package has a SHA-256 that starts with `87be2845`. Section 3.2 of `docs/design/instrument.md` describes the method. This build had only the songs, the loop, and the stages in a row, in 54 reports with three values each. The unit ran 109 rounds at 319.9 MHz, by the status message. The interrupts took 15.9% of the time (calculated from the loop of known length).

#### 2.5.1. Times

The figures are thousands of cycles for a block of 128 frames, calculated from ticks of the crystal at 320 MHz. The estimate is the calibrated value of `just device-cost`. The slowest block is the one with the largest mean over all rounds. The factor is the slowest block without the share of the interrupts, divided by the estimate (calculated):

| Song | Part | Estimate | Mean (measured) | Slowest (measured) | Factor |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | CPU0 | 280 | 691 | 862 | 2.59 |
| `song-busy` | CPU1 | 575 | 1,611 | 1,845 | 2.70 |
| `song-busy` | Both | 855 | 2,303 | 2,707 | 2.66 |
| `song-load` | Both | 898 | 2,321 | 2,862 | 2.68 |
| `song-drums` | CPU0 | 361 | 809 | 987 | 2.30 |
| `song-drums` | CPU1 | 662 | 2,150 | 2,484 | 3.16 |
| `song-drums` | Both | 1,023 | 2,958 | 3,472 | 2.85 |
| `song-slowest` | CPU0 | 461 | 1,059 | 1,239 | 2.26 |
| `song-slowest` | CPU1 | 708 | 2,510 | 2,895 | 3.44 |
| `song-slowest` | Both | 1,169 | 3,569 | 4,134 | 2.97 |

One core rendered both shares, so the rows for CPU1 are not times of CPU1.

One block of `song-busy` ran each stage three times in a row, in thousands of cycles (measured):

| Stage | Factor in the song | First run | Second run | Third run |
| --- | --- | --- | --- | --- |
| Sampler | 2.91 | 284 | 162 | 138 |
| First synthesizer | 2.39 | 367 | 308 | 308 |
| Second synthesizer | 2.06 | 313 | 305 | 312 |
| Drum kit | 3.91 | 884 | 787 | 792 |
| Sum of the tracks | 2.19 | 61 | 33 | 31 |
| Delay | 1.60 | 102 | 66 | 64 |
| Reverb | 1.79 | 162 | 98 | 97 |
| Limiter | 1.54 | 25 | 15 | 16 |

- The last runs of the four mixer stages are within 5% of their estimate with the share of the interrupts. The costs of single instructions from Section 2.2 therefore also hold at 320 MHz for code that is in the cache (inferred).
- The synthesizers and the drum kit gain little or nothing from a run directly before. Their code goes round once in each control tick of 32 frames and needs more lines than its places in the cache can hold (inferred from the model below).

#### 2.5.2. Model of the Cache

The emulator runner can let the time of the chip pass: the calibrated cost of each instruction, and a fixed cost for each line that a model of the caches lacks. The interrupts then come as often as on the chip. The image times itself as on the unit, and it was the same file, bit for bit.

The cost of a miss was fitted to the means of `song-busy` and to the runs in a row, for 218 shapes of the cache, each with a cache of its own for constants and with a shared one. The fit used a recording of 7 rounds and least squares of the relative errors, in which each value of the song had half the weight of a run in a row. These are the root mean squares of the errors that remain, for the best shapes and for some others:

| Shape | Constants | Cycles for a miss | Error of the fit |
| --- | --- | --- | --- |
| 28 KiB, 7 ways, 64 bytes, least recently used | Own cache | 408 | 9.2% |
| 32 KiB, 8 ways, 64 bytes, first in first out | Shared | 434 | 9.7% |
| 32 KiB, 8 ways, 64 bytes, least recently used | Shared | 483 | 9.9% |
| 32 KiB, 8 ways, 64 bytes, least recently used | Own cache | 520 | 10.9% |
| 32 KiB, 8 ways, 64 bytes, random | Own cache | 462 | 16.3% |
| 32 KiB, 8 ways, 32 bytes, least recently used | Own cache | 326 | 18.5% |

- The model takes 32 KiB in 8 ways with lines of 64 bytes and a cache of its own for constants. That is the shape that the sources give (Section 10), and not the one with the smallest error. The differences between the first four rows are too small to choose by them.
- Lines of 32 bytes and random replacement fit clearly worse in this size.
- A miss costs 408 to 520 cycles in these four shapes. Section 4.2 gives 411 (1.29 us at 320 MHz, calculated) and 480 from other projects.

The songs that were not fitted show the error of the model. The values are for the slowest block. "Recording" is calculated from the 7 rounds, and "live" is what `just song-times-model` gave in 2 to 3 rounds. The recipe now runs the model of Section 2.5.9:

| Song | Fitted | Unit | Recording | Error | Live | Error |
| --- | --- | --- | --- | --- | --- | --- |
| `song-busy`, both | Yes | 2,707 | 2,596 | -4% | 2,542 | -6% |
| `song-load`, both | No | 2,862 | 2,792 | -2% | 2,736 | -4% |
| `song-drums`, CPU0 | No | 987 | 912 | -8% | 889 | -10% |
| `song-drums`, CPU1 | No | 2,484 | 2,462 | -1% | 2,417 | -3% |
| `song-drums`, both | No | 3,472 | 3,374 | -3% | 3,306 | -5% |
| `song-slowest`, CPU0 | No | 1,239 | 1,105 | -11% | 1,090 | -12% |
| `song-slowest`, CPU1 | No | 2,895 | 2,843 | -2% | 2,801 | -3% |
| `song-slowest`, both | No | 4,134 | 3,949 | -4% | 3,891 | -6% |

With the one factor of `song-busy`, `song-drums` would come out 7% too low and `song-slowest` 11% (calculated). The model is therefore only a little better for a whole song, but it also tells the stages apart, whose factors go from 1.5 to 4.0.

By the model, the slowest block of `song-busy` splits like this, in thousands of cycles (calculated):

| Part | CPU0 | CPU1 | Both |
| --- | --- | --- | --- |
| Instructions of the song | 288 | 587 | 874 |
| Missing lines, at 520 cycles | 405 | 924 | 1,330 |
| Instructions of the interrupts | 122 | 270 | 392 |
| Sum | 815 | 1,781 | 2,596 |
| Lines loaded | 779 | 1,777 | 2,557 |

- Misses take half of the block. The song runs code from about 1,200 different lines, so each one is loaded about twice.
- Nearly all missing lines hold instructions. Constants in flash account for at most 6 lines of a block. The songs play their recordings from RAM, so they do not show what samples in flash cost.
- Without any miss, the song and the interrupts would take 1,040, which is 0.93 times the 1,114 of both cores (calculated).

These limits apply:

- The model is too low for the synthesizers, by 9 to 19% in the live run, also in the runs in a row. It is too high for the limiter, by up to 52%, and for the delay in the songs. The totals are better because these errors partly cancel. The causes are not known.
- The shape was chosen with the same figures to which the cost was fitted, and all songs share the same code. Other code can lie outside these errors.
- One unit and one build were measured, on one core. The work of the other core, the drawing, and DMA to the display are not in the figures.

#### 2.5.3. Prediction for the Next Image

The second image holds the same songs, and an engine that runs each insert over a whole block, so that the parts of a track evict each other less. This prediction was written on 2026-12-27, before the image ran on the unit. A run of it has to test the prediction, so nobody changes the figures afterwards.

The figures are thousands of cycles for the slowest block, and in the last column for the mean of all blocks. The models ran 2 to 3 rounds. "Old engine" is the same image without the change of the inserts. The expected figure is the measured one of the first image times the ratio of the model with 32 KiB for the new engine to the one for the old engine, so that the error of the model for the old engine drops out (calculated):

| Song | Part | Measured, first image | Old engine, 32 KiB and 520 cycles | New engine, 32 KiB and 520 cycles | New engine, 28 KiB and 408 cycles | Expected slowest block | Expected mean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | CPU0 | 862 | 762 | 717 | 675 | 811 | 591 |
| `song-busy` | CPU1 | 1,845 | 1,776 | 1,424 | 1,436 | 1,480 | 1,223 |
| `song-busy` | Both | 2,707 | 2,538 | 2,141 | 2,111 | 2,284 | 1,813 |
| `song-load` | CPU0 | 1,008 | 996 | 916 | 847 | 926 | 620 |
| `song-load` | CPU1 | 1,853 | 1,779 | 1,459 | 1,446 | 1,520 | 1,227 |
| `song-load` | Both | 2,862 | 2,775 | 2,375 | 2,293 | 2,450 | 1,846 |
| `song-drums` | CPU0 | 987 | 892 | 780 | 774 | 863 | 646 |
| `song-drums` | CPU1 | 2,484 | 2,464 | 1,908 | 1,887 | 1,923 | 1,535 |
| `song-drums` | Both | 3,472 | 3,356 | 2,688 | 2,661 | 2,780 | 2,180 |
| `song-slowest` | CPU0 | 1,239 | 1,156 | 992 | 1,005 | 1,064 | 838 |
| `song-slowest` | CPU1 | 2,895 | 2,906 | 2,190 | 2,161 | 2,182 | 1,729 |
| `song-slowest` | Both | 4,134 | 4,062 | 3,182 | 3,169 | 3,239 | 2,562 |

- The kits gain the most, and the tracks with synthesizers less. The mixer runs the same code as before.
- The change that lets a track fade out before it loads a patch is new in the second image too. It is in both model columns with 32 KiB and not in the measurement, so the expected figures of `song-load` are less certain.
- By this prediction, no song fits into the time that both cores together may use, which is 1,113.6 thousand cycles.

#### 2.5.4. Second Image and Its Prediction

The second image ran on the unit on 2026-12-27, for 200 rounds at 320 MHz. It is the silent test build of commit `a7c0abca`, whose package has a SHA-256 that starts with `28e67766`. The interrupts took 17.0% of the time (calculated from the loop). The figures are thousands of cycles (measured), and the errors are the measurement against the expected figures of Section 2.5.3 (calculated):

| Song | Part | Slowest block | Against the expected one | Mean | Against the expected one | Factor to the estimate |
| --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | CPU0 | 774 | -5% | 582 | -2% | 2.35 |
| `song-busy` | CPU1 | 1,548 | +5% | 1,281 | +5% | 2.26 |
| `song-busy` | Both | 2,322 | +2% | 1,862 | +3% | 2.29 |
| `song-load` | CPU0 | 950 | +3% | 608 | -2% | - |
| `song-load` | CPU1 | 1,555 | +2% | 1,282 | +4% | - |
| `song-load` | Both | 2,505 | +2% | 1,890 | +2% | 2.34 |
| `song-drums` | CPU0 | 870 | +1% | 651 | +1% | 2.04 |
| `song-drums` | CPU1 | 2,008 | +4% | 1,664 | +8% | 2.54 |
| `song-drums` | Both | 2,878 | +4% | 2,315 | +6% | 2.36 |
| `song-slowest` | CPU0 | 1,079 | +1% | 857 | +2% | 1.97 |
| `song-slowest` | CPU1 | 2,353 | +8% | 1,971 | +14% | 2.78 |
| `song-slowest` | Both | 3,432 | +6% | 2,828 | +10% | 2.46 |

- The prediction holds within 6% for the slowest block of both cores and within 8% for a share. The means are off by up to 14%. The songs with two drum kits take more than expected, so the change of the inserts gained less there.
- Against the first image, the slowest block of both cores takes 12 to 17% less.
- No song fits, as predicted. The slowest block takes 2.1 to 3.1 times the 1,114 thousand cycles of both cores.

#### 2.5.5. First Model From the Small Cases

This model replaced the one of Section 2.5.2, and Section 2.5.9 replaces it in turn. Its values stay here because the predictions of Section 2.5.7 come from it. The songs of the second image had no part in its fit, so they are its test. It has caches of 32 KiB in 8 ways with lines of 64 bytes, least recently used, one for instructions and one for constants. Everything else comes from the small cases:

| Part | Value | Evidence |
| --- | --- | --- |
| Missing line of instructions after a jump | 546 cycles | Fitted to cases whose misses are certain |
| Missing line of instructions behind the one before it | 435 cycles | The same |
| Missing line of constants, alone | 355 cycles | The same |
| Missing line of constants behind the one before it | 392 cycles | The same |
| Instructions of an interrupt | 1.2 times their cost elsewhere | Fitted to the loop |
| Lines that an interrupt uses besides those that the emulator sees | 32 | Chosen by the cases near the size of the cache |
| Costs of instructions | Those of the second image | Measured |

The error of the fit is 11% (root mean square). The number of additional lines is the least certain value. Between 16 and 40, the cases near the size of the cache fit almost equally well, with 21 to 22%. With 64 lines, the songs would come out within 2%, but these cases would fit worse, with 28%. A choice by the songs would take away their use as a test, so 32 stays.

The small cases show this (measured, with the interrupts):

- Straight code runs at full speed again up to 24 KiB. At 28 KiB it takes 4 times as long as at 24 KiB, and at 32 KiB 8 times.
- 8 functions whose starts lie 4 KiB apart stay in the cache, and the ninth makes it miss. This gives 8 ways.
- 16 KiB of code and 16 to 24 KiB of constants stay in the cache together. Both therefore have caches of their own. A model with a shared one has an error of about 50% there.
- Other rules of replacement were tried: tree, one bit for each way, first in first out, random, and mixtures. All fit worse as a whole. The unit still misses less than the model where a loop is slightly larger than the cache, so its rule is not exactly least recently used, and the true rule is open.
- Beside a transfer to the display, four cases took 1,300 to 2,800 cycles more and one took 800 less. Restarts of the case after the interrupt of the transfer can explain this, so no cost of the transfer itself shows. The transfers were too short to exclude one.

The errors for the slowest block of each song follow, against the unit. The model computed them from a recording of 15 rounds and spreads the interrupts evenly. The model of Section 2.5.2 is in the first row of each pair, from the run in the emulator:

| Song | Model | CPU0 | CPU1 | Both | Track 1 | Track 2 | Track 3 | Track 4 | Sum | Delay | Reverb | Limiter |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | Old | -7% | -8% | -8% | -4% | -11% | -18% | -9% | +12% | +8% | +5% | +33% |
| `song-busy` | New | -8% | -6% | -7% | -5% | -10% | -14% | -6% | -4% | +1% | 0% | +9% |
| `song-load` | Old | -4% | -6% | -5% | -2% | -4% | -11% | -8% | +11% | +4% | +8% | +21% |
| `song-load` | New | -6% | -5% | -5% | -6% | -6% | -9% | -5% | -3% | -2% | -1% | +4% |
| `song-drums` | Old | -10% | -5% | -7% | -7% | -15% | -8% | -7% | +19% | +6% | -2% | +25% |
| `song-drums` | New | -10% | -3% | -5% | -8% | -12% | -5% | -5% | -1% | +3% | -1% | +5% |
| `song-slowest` | Old | -8% | -7% | -7% | -6% | -11% | -10% | -7% | +5% | +1% | +2% | +27% |
| `song-slowest` | New | -6% | -4% | -5% | -6% | -6% | -6% | -5% | -8% | -4% | -2% | +5% |

Track 1 is a sampler in the first two songs and a synthesizer in the others. Track 2 is a synthesizer. Track 3 is a synthesizer in the first two songs and a drum kit in the others. Track 4 is a drum kit. The stages in a row of `song-busy` have these errors with the new model:

| Stage | First run | Second run | Third run |
| --- | --- | --- | --- |
| Sampler | -2% | -10% | +1% |
| First synthesizer | -7% | -7% | -9% |
| Second synthesizer | -6% | -6% | -7% |
| Drum kit | -6% | -8% | -12% |
| Sum of the tracks | +8% | +7% | +3% |
| Delay | +6% | -5% | -5% |
| Reverb | +1% | 0% | +3% |
| Limiter | +12% | +5% | +9% |

- The limiter is mostly explained. Its error falls from 21 to 33% to 4 to 9%.
- The drum kits are mostly explained, with 5 to 6% too little in the songs.
- The synthesizers are explained only in part. They come out 6 to 14% too low, also in the runs in a row. A synthesizer track without notes, or without modulation, comes within 3%, so the error grows with the amount of code (calculated). More lines that are pushed out than the model assumes are therefore a more likely cause than the cost of an instruction (inferred).
- The root mean square of the errors is 6% for the stages of the songs and 7% for the stages in a row.

`just song-times-model FILE` ran the image with this model for only 2 to 3 rounds, in which an interrupt falls into a short stage by chance. Its totals for both cores are 5 to 7% too low, as in the table. Its single stages scatter much more, with a root mean square of 13%, which is no better than with the old model. The live figures therefore serve for totals only.

#### 2.5.6. Best Rates That the Core Has Reached

This table is for lower bounds. It holds the lowest cost that a case on the unit has shown. A bound from it is valid only for instructions that this table lists, because the cases of the last list are missing. The figures at 320 MHz are the smallest times of the third image, with the code in the cache and no interrupt, unless a row says otherwise. A smallest time is exact to one tick or 13 cycles, which is under 1% of most cases. Each case takes about 390 cycles besides its passes, which are taken off (calculated). The figures of Section 2.2 are for RAM at 48 MHz.

| Operation | Best cost in cycles | Where |
| --- | --- | --- |
| Integer addition, logic, shift, move | 1, so one instruction for each cycle | Both |
| Integer operation marked to run with a load | 0 beside the 2 of the load, also if it uses the value that the load before it read | 320 MHz |
| `f32` addition or multiplication | 2, also when four independent sums take turns, so they are not pipelined | Both |
| `f32` multiply-add | 4, also when four chains take turns | Both |
| `f32` sum of products from RAM, with the multiply-add marked beside a load | About 7 for each element with two loads, against 8 without the mark, and the jump of the loop besides | 320 MHz |
| `f32` division | 4 | Both |
| 32-bit product | 2, and 1 more before its value is used | Both |
| 64-bit product, upper half | 2, and 1 more before its value is used | 320 MHz |
| Load of 32 bits and a 64-bit multiply-accumulate beside it | 3.2 for each value | 320 MHz |
| Integer division | About 19 | 320 MHz. The table of Section 2.1 gives 10. |
| Load from RAM of 8, 16, or 32 bits | 2, and 1 more if the next instruction uses the value, so up to 2 bytes for each cycle | 320 MHz. Section 2.2 gives half a cycle for this wait. |
| Read where each address comes from the one before | 6 with one operation on the value | 320 MHz |
| Store to RAM of 8, 16, or 32 bits | 1 alone or in twos, so up to 4 bytes for each cycle. About 1.4 for each of 8 in a row | 320 MHz. The table of Section 2.1 gives 1.5 to 2. |
| Load, operation, and store of the same word in one instruction | 2.5, against 4 in three instructions | 320 MHz |
| Condition over the next instructions | 1, and 1 to 2 more when they run | 320 MHz |
| Jump back at the end of a loop | 6 | Both |
| Jump forward | 9 | Section 2.2 |
| Jump to an instruction of 4 bytes that does not start at a multiple of 4 | 1 more than the jump | 320 MHz |
| Missing line of 64 bytes, instructions | 484 in order and 746 after a jump | 320 MHz (fitted, Section 2.5.9) |
| Missing line of 64 bytes, constants | 473 when most of the line is read | 320 MHz (fitted, Section 2.5.9) |

- The compiler writes each load and store of 64 bits as two accesses of 32 bits, so no case has shown the speed of a true 64-bit access.
- No case shows two integer instructions in a cycle without a load or a store. The loop `TwoSums` takes one cycle for each of its 16 operations.
- The stores fit a RAM that takes one write in 1.5 cycles and lets the core go on while one write waits (inferred). For n stores in a row, this gives n and half a cycle for each one after the second.
- Evenkeel gives 6.8 cycles for a load of 16 bits from RAM and 5.2 for a multiply-add in a chain, at 360 MHz ([EVENKEEL] `firmware/main.c`, code, High). This unit confirms neither.
- The costs of [ISA-LLVM] agree: 2 for a load, 2 for `f32` additions and products, about 2 more for the block after a condition, and 1.5 for a store.

These cases are missing for a proof of a lower bound. Section 5.8 of `docs/design/benchmark.md` says which of them a new image can hold, and Section 5.9 there plans the others:

- Two integer instructions without a load or a store in one packet. The compiler marks no such pair in the new cases.
- True loads and stores of 64 bits.
- Dual 16-bit instructions, which the compiler does not emit, and a multiply-add of 16 bits with saturation. The authors of fm1-emu give 1.2 cycles for the latter ([EMU] `docs/paper/fm1-paper.tex`, code, Medium).
- The hardware loop `rep`, which saves the 6 cycles of the jump.
- `copex`, which felucca-bsp gives about 16 cycles for a sine and a cosine ([BSP] `docs/ACCEL.md`, code, Medium).
- `pfetch`, of which the authors of fm1-emu say that it halves a miss if it comes a microsecond before the use (same paper, Medium).
- What the second core costs, on the bus, the flash, and the caches.

#### 2.5.7. Expected Values of the Third Image

The model of Section 2.5.5 ran the image with 180 cases and the engine of `main` for 2 to 8 rounds. These values were written before the image ran on the unit. The totals of this model were 5 to 7% too low for the second image, so the unit should take that much more:

| Slowest block, thousand cycles | CPU0 | CPU1 | Both | Expected on the unit, both |
| --- | --- | --- | --- | --- |
| `song-busy` | 728 | 1,518 | 2,246 | 2,360 to 2,420 |
| `song-load` | 896 | 1,534 | 2,452 | 2,580 to 2,640 |
| `song-drums` | 833 | 2,011 | 2,844 | 2,990 to 3,060 |
| `song-slowest` | 1,008 | 2,283 | 3,291 | 3,460 to 3,540 |

These cases test the assumptions of the model (thousand cycles, with the interrupts):

| Case | Model | What another value shows |
| --- | --- | --- |
| `code(26)`, `code(29)`, `code(31)` | 69, 198, 269 | Which rule replaces a line, and how many lines an interrupt uses |
| `whole(24), lines(24)` | 48 | About 320 more if code and constants shared one cache of 32 KiB, because all their 768 lines would then miss (calculated) |
| `Mix(FloatSum)`, `Mix(FloatSumsApart)` | 31, 29 | Whether sums that take turns overlap |
| `ShiftedOperation` beside `Operation` | Equal, apart from the interrupts | Whether the place of a loop costs anything |

#### 2.5.8. Third Image

The third image ran on the unit on 2026-12-27, for 400 rounds at 320 MHz. It is the silent test build of commit `1590431c`. The interrupts took 16.4% of the time (calculated from the loop). The figures are thousands of cycles (measured):

| Song | CPU0, slowest | CPU1, slowest | Both, slowest | Expected in Section 2.5.7 | Both, mean |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | 786 | 1,607 | 2,392 | 2,360 to 2,420 | 1,921 |
| `song-load` | 953 | 1,643 | 2,596 | 2,580 to 2,640 | 1,955 |
| `song-drums` | 897 | 2,108 | 3,005 | 2,990 to 3,060 | 2,382 |
| `song-slowest` | 1,163 | 2,427 | 3,590 | 3,460 to 3,540 | 2,948 |

- Three totals are in the expected range, and `song-slowest` is 1% above it.
- No song fits. The slowest block takes 2.1 to 3.2 times the 1,114 thousand cycles of both cores (calculated).

One block of `song-busy` ran each stage three times in a row, in thousands of cycles (measured):

| Stage | First run | Second run | Third run |
| --- | --- | --- | --- |
| Sampler | 242 | 124 | 109 |
| First synthesizer | 302 | 223 | 215 |
| Second synthesizer | 235 | 223 | 215 |
| Drum kit | 647 | 571 | 563 |
| Sum of the tracks | 61 | 33 | 31 |
| Delay | 102 | 63 | 64 |
| Reverb | 167 | 102 | 98 |
| Limiter | 24 | 15 | 16 |

The cases answer the questions for which they were made:

- **Places.** Where a loop starts matters by one rule only. A taken jump costs 1 cycle more if it goes to an instruction of 4 bytes that does not start at a multiple of 4. An instruction of 2 bytes there costs nothing. The heads of loops, called functions, and the instruction after a call follow this rule.
- **Sizes.** Straight code of up to 20 KiB runs again without a miss in its smallest time. At 24 KiB, its mean is 2.6 times its smallest time, and from 28 KiB on the misses take most of the time. Constants of 32 KiB still fit almost without a miss, and those of 33 KiB take 4.5 times as long.
- **Caches.** 24 KiB of code and 24 KiB of constants in turn took 57 thousand cycles. In one shared cache of 32 KiB, all 768 lines would miss, for about 320 thousand more (calculated). One core therefore has a cache for each. Section 2.5.13 shows what both cores share.
- **Order.** Code from the last line to the first takes about as long as in order: 78 against 75 thousand cycles for 8 KiB. For constants, both directions are equal within 1%.
- **Place in a line.** Four reads spread over a missing line of constants take about 400 cycles for the line, one read takes about 460, and a line of which every word is read delays the core by about 200 to 270 (calculated). The core therefore goes on while the rest of the line arrives (inferred). A read from the last word of each line took next to nothing in its smallest time and 6 thousand cycles in the mean, which no rule here explains.
- **Transfer to the display.** Beside a transfer, the means of `first code(4)`, `first shuffled(4)`, `Copy`, and `again code(16)` were 7.2, 2.6, 1.1, and 0.9 thousand cycles higher. The one interrupt at the end of a transfer can explain this, and so can a shared bus. The smallest times of these cases were not kept, so the two cannot be told apart.
- **Unexplained cases of the second image.** The limiter alone and the chain of reads are within 2% of the instruction costs in their smallest times, so interrupts raised their means. The loops with branches fit within 3% with the rule for places. They always contain an interrupt, so this is less certain.

#### 2.5.9. Present Model

This model is the one of `just song-times-model`. It keeps the shape of the caches of Section 2.5.5 and gets its values from the third image. The songs had no part in the fit, so they are its test:

| Part | Before | Now | Evidence |
| --- | --- | --- | --- |
| Missing line of instructions after a jump | 546 | 746 | Fitted to the smallest times of cases whose misses are certain |
| Missing line of instructions behind the one before it | 435 | 484 | The same |
| Missing line of constants | 355 and 392 | 473 | The same |
| Time of the instructions in an interrupt | 1.2 | 1.2 | Fitted to the loop |
| Lines that an interrupt uses besides those that the emulator sees | 32 | 0 | The cases that run code of about the size of the cache again |
| Costs of instructions | Second image | Section 2.5.6 | Measured |

- The fit used the 15 cases that run or read 4 to 8 KiB after other code or constants, or the parts of the sound for the first time. It leaves an error of 2.4% (root mean square). It includes a start of 829 cycles for each case.
- 11 cases that read constants with gaps were left out. The value for constants misses some of them by far, by up to 136%. The songs load at most 6 lines of constants in a block, so this hardly matters for them.
- The costs of the instructions give the smallest times of most loops within 2%, after the 390 cycles for each case. These stay unexplained: a sum of two rows of 16 bits (9% too low), the same with a limit (7% too high), a sum of products of 16 bits (13% too high), one of the two places of the `f32` sum of products (9% too high), the oscillator (6% too low), and `exp2` (3% too high).
- Few cases have many misses after a jump, so 746 is less certain than 484.
- The 21 cases that run code again and take more than 20 thousand cycles come out 4% too high on average without additional lines for the interrupts, and 28% too high with 32. The additional lines of the first model made up for a miss that was too cheap.

The errors for the slowest block of each song follow. "Recording" is calculated from 10 rounds with the interrupts spread evenly. "Live" is what `just song-times-model` gave on 2026-12-27:

| Song | Way | CPU0 | CPU1 | Both | Track 1 | Track 2 | Track 3 | Track 4 | Sum | Delay | Reverb | Limiter |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | Recording | +1% | +1% | +1% | +8% | -4% | -7% | 0% | +2% | +13% | +7% | +17% |
| `song-busy` | Live | +2% | -2% | -1% | +8% | -4% | -11% | 0% | +15% | +24% | +12% | +34% |
| `song-load` | Recording | +4% | +1% | +2% | +9% | +2% | -5% | +1% | +6% | +6% | +10% | +20% |
| `song-load` | Live | +5% | -1% | +1% | +11% | +2% | -6% | -1% | +30% | +5% | +14% | +59% |
| `song-drums` | Recording | -1% | +2% | +1% | +3% | -7% | 0% | +2% | +4% | +4% | +6% | +13% |
| `song-drums` | Live | -1% | +3% | +1% | +4% | -8% | +1% | +3% | +25% | +10% | +10% | +29% |
| `song-slowest` | Recording | -6% | +1% | -1% | -1% | -12% | -1% | +1% | -6% | +19% | +10% | +24% |
| `song-slowest` | Live | -7% | +2% | -1% | -3% | -12% | -1% | +1% | +23% | +12% | +10% | +39% |

- The totals of both cores are within 2% of the unit, in both ways. The first model was 5 to 7% too low for the second image. The common cause was the cost of a miss.
- The totals are better than the stages, because errors cancel. The second synthesizer comes out up to 12% too low. The short stages of the mixer come out too high, and more so in the live run, where an interrupt falls into them by chance in few rounds.
- The mean of all blocks comes out 1% too low for the first three songs and 4% for `song-slowest` (recording).
- An interrupt takes 10.5 thousand cycles beside the loop, which keeps its lines in the cache. In a song, it finds 5 to 6 of its lines pushed out. It then takes about 13.5 thousand cycles, or 21% of the time instead of 16.4% (calculated). A calculation that spreads the figure of the loop over a song is 4 to 8% too low for this reason.

What remains open is smaller. It shows in the runs in a row and in the tracks with fewer parts:

- Tracks that run again directly after themselves come out too low: the drum kit by 10 to 12%, a kit without hits by 11%, and a sampler by up to 9%. The delay, the reverb, and the limiter have small loops and are within 4% there.
- A higher price of a miss does not reduce these errors, and 5% more for the instructions reduces them only from 8.6 to 7.9% (root mean square, calculated).
- Thirteen other rules of replacement do not help either. Some fit the sizes of code better, with 16% against 21%, but not the songs.
- Misses of both caches at once are not the cause in the songs, because a block has at most 6 missing lines of constants beside 1,300 to 2,070 of code (calculated).
- A transfer to the display is not the cause either. The measurement draws nothing while the songs run, and the USB port carries only the status messages.
- A write-back would need a cache that holds changed lines. The songs write only to RAM, which no source describes as cached, so this is unlikely (inferred). No case tests it.

The likely causes that remain are lines that the unit loses and the model keeps, and pairs of instructions that no small case holds. Section 5.8 of `docs/design/benchmark.md` lists cases that can separate them.

By this model, the mean block splits like this without the interrupts (calculated):

| Part | `song-busy` | `song-slowest` |
| --- | --- | --- |
| Missing lines of code | 47%, about 1,300 lines | 50%, about 2,070 lines |
| `f32` additions, subtractions, and multiplications | 15% | 16% |
| Loads | 9% | 8% |
| Jumps, calls, and returns | 11% | 9% |
| Waits for a value | 4% | 4% |

#### 2.5.10. What Makes Code Fast on This Chip

This list is for everyone who writes code for the audio path. The costs are cycles at 320 MHz with the code in the cache, from Section 2.5.6. It is ordered by what the songs can gain. None of the figures proves a limit.

1. **Use few lines of code.** Half of a block goes into missing lines. A line of 64 bytes costs about 480 cycles behind the one before it and about 750 after a jump, which is as much as 240 or more `f32` additions.
   - Finish a whole block in one loop before the next loop starts.
   - Keep the code that repeats well under 24 KiB. Constants have a cache of their own, which holds 32 KiB.
   - Unroll or inline only if the longer code still fits.
   - Keep the code of the interrupts short. In a song, each one loads 5 to 6 lines again, 29 to 43 times in a block (calculated).
2. **Jump less.** The jump at the end of a loop costs 6, a taken jump forward 9, and a call or a return 7 to 8 each. Four values in a pass save 4.5 cycles for each value. A condition over a few instructions without a jump costs 1, and 1 to 2 more when they run.
3. **Put an integer operation beside a load.** Both take 2 together, and the wait for the value of the load before disappears. The compiler marks such pairs with `#` in the disassembly.
4. **Do not interleave `f32` sums.** An addition or a multiplication costs 2, a multiply-add 4, and a division 4, and none of them is pipelined. A multiply-add beside a load brings a sum of products from 8 to about 7 cycles for each element. A load, a multiplication, and a store take 6 for each value.
5. **Sum integer products in 64 bits.** A load with a 64-bit multiply-accumulate takes 3.2 cycles for each value. A load, a 32-bit product, and an addition take 5.2. Two loads of 16 bits, a product, and an addition take 8.
6. **Avoid integer divisions.** One costs about 19. A product costs 2, and 1 more before its value is used, also for the upper half of 64 bits.
7. **Spread stores.** One or two in a row cost 1 each, and longer rows about 1.4 each. Changing a word in place with one instruction costs 2.5, against 4 for the load, the operation, and the store.
8. **Avoid chains of reads.** A read whose address comes from the read before takes 6 for each step.
9. **Do not copy with `memcpy` in the audio path.** The one of `compiler_builtins` copies a word in each pass, for about 11 cycles. Written-out loads and stores of several words in a pass need about 3 to 4 for each word (calculated, not timed). An unaligned source takes longer (not timed).
10. **Align the heads of loops last.** A jump to an instruction of 4 bytes that does not start at a multiple of 4 costs 1 more. This is less than 1% of a song (calculated).

11. **Use the hardware loop `rep` for short sums of integers.** The compiler does not write it by itself. It halves the time of a sum of 16-bit values, and with the instruction for two products it takes less than a fifth of the time for a sum of products (Section 2.5.12).
12. **Put the code that misses most into RAM.** With 91 KiB of the engine there, the songs take about a third of the time that they took from the flash (Section 2.5.11). A part of this gain comes from a faster engine and shorter interrupts.

#### 2.5.11. Fourth Image, With Code in RAM

The fourth image ran on the unit on 2026-12-28, twice for 400 rounds at 320 MHz, before and after a reset by the watchdog. It is the silent test build of commit `5882dd4d`, which runs 81 functions of the engine from RAM and has the shorter interrupt of the panel (Section 5.6 of `docs/design/benchmark.md`). The figures are thousands of cycles of the first run (measured). One core rendered both shares, so the figures leave out what CPU1 adds.

| Song | CPU0, slowest | CPU1, slowest | Both, slowest | Both, slowest, third image | Both, mean |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | 290 | 547 | 832 | 2,392 | 764 |
| `song-load` | 408 | 556 | 964 | 2,596 | 783 |
| `song-drums` | 357 | 632 | 988 | 3,005 | 917 |
| `song-slowest` | 462 | 692 | 1,155 | 3,590 | 1,062 |
| Limit | 371 | 742 | 1,114 | 1,114 | |

- `song-busy` and `song-drums` fit on both cores. `song-drums` needs 0.96 times the limit of CPU0 (calculated).
- `song-load` needs 0.87 times what both cores have, but 1.10 times the limit of CPU0. `song-slowest` needs 1.04 times what both cores have and 1.25 times the limit of CPU0 (calculated).
- The second run gave the same figures within 0.1% for the slowest blocks of both cores, so no old code stayed in a cache after the reset by the watchdog (inferred).
- The model of Section 2.5.9 predicted both cores within 4%. For CPU0 it was 5% to 8% too low in three songs and right in `song-slowest` (calculated from Section 5.6 of `docs/design/benchmark.md`).
- The interrupts took 3.8% of the time beside the loop, against 16.4% in the third image. The model gave 4.2%.
- One block of `song-busy` ran each stage three times in a row. The third run took 0.98 to 1.00 times the first one, and 0.85 times for the sampler. In the third image, the third run of the sampler took 0.45 times the first one, and that of the kit 0.87 times. Few misses are left (inferred).
- The first block after the rest of the main loop took 741, and the next one 727.

#### 2.5.12. Single Instructions, the Interrupt, and the Counters of Stalls

The same image timed single instructions on 2026-12-28, for 64 rounds with the interrupts on (measured). The figures are the smallest cycles for each element of 32, with the loop of 16 repeats around them, which takes 0.5. No result was wrong, also for the counts 1 to 32.

| Work | Code of the compiler | With the instruction |
| --- | --- | --- |
| Sum of 16-bit values | 11.3 | 5.2 with `rep` |
| Sums of 16-bit products for two channels | 47.0 | 8.4 with `rep` and the instruction for two products |
| Cosine and sine of an angle | - | 32.1 with `copex`, and the conversion of the angle |

The test build is optimized for size in this place, so the compiler can do better at another level.

The three cases with `pfetch` show nothing. A read of a line that should have missed took 10 cycles, so at least one round found all lines in the cache, and the report keeps only the smallest time. The 46 cycles for each `pfetch` are therefore those for a line that is probably there already (inferred).

The interrupts have these parts (measured):

| Part | Runs | Mean cycles | Largest |
| --- | --- | --- | --- |
| Scan of the panel | Every 200 us | 1,384 | 20,493 |
| Blanking of the lights | Every 200 us | 102 | 2,400 |
| USB | Every 1 ms | 3,522 | 25,573 |
| Recovery core | Every 1 ms | 960 | 8,493 |

Together they take 3.7% of the core (calculated), which agrees with the 3.8% beside the loop.

The counters of stalls counted cycles of waiting and not misses (inferred from the counts). The bits 0 to 2 of `DBG_CON` were clear before and set meanwhile, and no fault followed:

| Work, with interrupts masked | Counter of code | Counter of reads | Counter of writes | All cycles |
| --- | --- | --- | --- | --- |
| Additions | 694 | 12 | 1 | 96,754 |
| 64 missing lines of constants | 965 | 28,225 | 4 | 31,075 |
| 128 missing lines of code | 65,049 | 24 | 4 | 67,474 |

That is 441 cycles for each line of constants and 508 for each line of code (calculated). The model of Section 2.5.9 has 473 and 484.

#### 2.5.13. Both Cores Together

The test build of commit `b549b84f` timed the songs on one core and on both on 2026-12-28, in the evening session of Section 4.11 of `docs/research/device-safety.md`. It runs 78 functions of the engine from RAM (Section 5.6 of `docs/design/benchmark.md`). CPU0 rendered the first two tracks, and CPU1 the other two and then the mixer. The figures are thousands of cycles for a block of 928.8, in 20 rounds at 320 MHz (measured). A slowest value is the largest mean of one block over all rounds, and each part has its own slowest block:

| Song | One core, mean | One core, slowest | Both cores, mean | Both cores, slowest | CPU0, slowest | Tracks on CPU1, slowest | Mixer on CPU1, slowest |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 767 | 836 | 506 | 553 | 279 | 384 | 163 |
| `song-load` | 778 | 859 | 507 | 550 | 288 | 380 | 163 |
| `song-drums` | 928 | 999 | 586 | 616 | 347 | 451 | 163 |
| `song-slowest` | 1,067 | 1,160 | 629 | 672 | 455 | 482 | 191 |

"Both cores" is the time from the start of the work on CPU0 to the end of the mixer. The work of the sequencer comes before it and is not in any figure. The interrupts are in the figures of one core and of CPU0.

- **All four songs finish within a block on both cores.** The slowest one takes 0.72 of it. Both cores are 1.51 to 1.73 times as fast as one (calculated).
- **CPU1 decides the length of a block.** In the mean, its tracks and the mixer take all of the time but 3 thousand cycles, so CPU0 always finishes first (calculated).
- **The cores do not slow each other measurably in the songs.** The means of the three shares add up to 0.96 to 0.97 times the mean of one core (calculated). The interrupts, which take 3.8% of one core, now delay only the share of CPU0, and this explains most of the difference (inferred).
- **CPU1 read the shared RAM correctly.** No block had another digest than on one core. The run was short, so it does not replace the long test of question 2 in Section 11.
- **The change of the patch load works.** The share of CPU0 in the slowest block of `song-load` was 288, against 408 with the build of Section 2.5.11. The model had predicted 285.

CPU0 then ran code or read constants from the flash while CPU1 did other work. The table shows thousands of cycles for a run on CPU0, and in brackets the factor to a held CPU1 (measured):

| CPU0 | CPU1 held | CPU1 waits | CPU1 reads RAM | The same work | Other work, equally large | Runs of CPU1 for each run of CPU0, other work |
| --- | --- | --- | --- | --- | --- | --- |
| 20 KiB of code | 8.7 | 8.4 (0.96) | 8.9 (1.02) | 8.8 (1.01) | 191.2 (22.02) | 1.13 |
| 12 KiB of code | 5.2 | 5.7 (1.09) | 5.1 (0.98) | 5.5 (1.05) | 7.0 (1.34) | 2.43 |
| 20 KiB of constants | 9.8 | 9.6 (0.97) | 10.0 (1.01) | 10.0 (1.02) | 11.3 (1.15) | 0.09 |
| 12 KiB of constants | 5.9 | 5.8 (0.99) | 6.2 (1.04) | 5.7 (0.97) | 6.1 (1.04) | 0.80 |

The runs of CPU1 also count those during the four runs with which CPU0 fills the cache before it is timed. Factors within about 10% of 1 say nothing, because an interrupt more or less changes a run by that much (inferred).

- **Both cores share one cache for code (inferred).** Twice 20 KiB of different code do not fit into 32 KiB, and the same 20 KiB for both cores do. Only the different code is slow. Each of its 320 lines then costs 570 cycles more in a run (calculated), so all of them miss.
- Twice 12 KiB fit by their size, and CPU0 still takes 1.34 times as long. One core alone also begins to miss at 24 KiB (Section 2.5.8), so this agrees with one shared cache.
- **The constants probably share a cache too (inferred, Medium).** CPU0 took only 1.15 times as long for 20 KiB, but CPU1 then finished about one run while CPU0 did 12. With the same constants, it finished 1.11 runs for each run of CPU0. CPU0 seems to have kept its lines, and CPU1 to have missed most of its own. The test did not time CPU1, and 4 KiB of the constants are the same for both cores, so this does not prove it.
- A second core that reads RAM costs nothing that these cases can show.
- The songs do not show the effect because their busiest code is in RAM (inferred). Code from the flash that runs on one core can push out the code of the other one.

#### 2.5.14. The Reverb on Each Core

The test build of commit `504e81346` timed the songs again on 2026-12-30, with its present engine and with the reverb on each core (measured, 20 rounds at 320 MHz, 0 wrong blocks). In both ways, CPU0 renders the drums and the sampler and CPU1 the synthesizers. In `song-drums` and `song-slowest`, CPU0 has two kits. The rest of the mixer follows on CPU0. The figures are thousands of cycles for a block of 928.8, with the reverb on CPU0 and then on CPU1:

| Song | Block, mean | Block, slowest | Saved in the slowest block | Tracks of CPU0, mean | Tracks of CPU1, mean | Reverb, mean | CPU0 waits, mean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 534.5, 473.6 | 617.7, 528.0 | 89.7 | 358.3, 359.0 | 297.3, 297.0 | 86.4, 81.5 | 1.2, 26.3 |
| `song-load` | 540.9, 486.8 | 618.5, 540.7 | 77.8 | 364.0, 363.6 | 310.4, 309.7 | 86.9, 81.5 | 1.4, 34.7 |
| `song-drums` | 640.9, 556.1 | 691.9, 603.6 | 88.3 | 465.0, 466.5 | 304.8, 304.2 | 86.4, 82.2 | 1.2, 1.2 |
| `song-slowest` | 693.3, 607.0 | 754.4, 673.3 | 81.1 | 493.0, 494.9 | 402.1, 401.2 | 99.9, 96.6 | 1.7, 13.1 |

- **The reverb on CPU1 shortens the slowest block of every song**, by 78 to 90 thousand cycles, which is 8.4% to 9.7% of a block (calculated). The slowest song then takes 0.72 of a block and not 0.81.
- **The reverb slows no track.** The means of the tracks of both cores change by at most 0.4% (calculated). The shared cache for code therefore costs nothing that these songs can show. Their busiest code is in RAM.
- The reverb itself takes 3% to 6% less time on CPU1 (calculated). The interrupts run on CPU0, which probably explains it (inferred).
- The emulator gave 27 to 69 thousand cycles for the same image, without the misses of the cache. It was too low in every song.
- Each track of the songs has three insert effects, a filter between two distortions without options. The scenes of the release build have others, so this does not measure them.

The silent test build of commit `0cce7fb0d` of the branch `feature/block-scheduler` repeated this on 2026-12-31 (measured, 20 rounds at 320 MHz, 0 wrong blocks). The figures are in the same units, with the reverb on CPU0 and then on CPU1:

| Song | Block, mean | Block, slowest | Saved in the slowest block | Tracks of CPU0, mean | Tracks of CPU1, mean | Reverb, mean | CPU0 waits, mean |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 516.1, 458.4 | 593.0, 504.6 | 88.4 | 339.9, 339.9 | 283.1, 283.1 | 85.8, 80.9 | 1.6, 29.6 |
| `song-load` | 520.0, 467.7 | 593.8, 504.7 | 89.1 | 343.3, 341.7 | 293.7, 292.5 | 86.1, 80.9 | 1.5, 37.0 |
| `song-drums` | 621.5, 536.0 | 665.5, 577.8 | 87.7 | 446.2, 445.6 | 289.7, 289.0 | 85.6, 81.9 | 1.6, 1.5 |
| `song-slowest` | 656.7, 564.7 | 709.3, 621.8 | 87.5 | 455.3, 456.5 | 359.2, 357.6 | 100.3, 95.5 | 2.0, 8.7 |

- In both builds, the reverb on CPU1 makes the mean block of a song 10% to 14% shorter (calculated).
- The tracks do not change here either. Their means differ by at most 0.5% (calculated).

With the older division of Section 2.5.13, in which CPU1 also computes the mixer, the slowest blocks of the build of commit `504e81346` took 582.5, 583.6, 643.4, and 710.3. They are 4% to 6% longer than with the build of that section (calculated). The engine has changed since then, and which change costs this time is not measured.

The test of the shared cache ran again with the build of commit `504e81346`. Factors are to a held CPU1 (measured):

| CPU0 | Other work, equally large, on 2026-12-28 | The same on 2026-12-30 |
| --- | --- | --- |
| 20 KiB of code | 22.02 | 14.46 |
| 12 KiB of code | 1.34 | 1.01 |
| 20 KiB of constants | 1.15 | 1.22 |
| 12 KiB of constants | 1.04 | 1.12 |

The large code still becomes many times slower, so the cache for code is shared. Twice 12 KiB cost nothing this time, so the slowdown of Section 2.5.13 may depend on where the linker puts the functions (inferred).

#### 2.5.15. Tracks That Change the Core

The silent test build of commit `0cce7fb0d` ran on the unit on 2026-12-31, for 20 rounds at 320 MHz. For the first time, every track and the reverb changed the core in every block. No block had a wrong digest (measured). The figures are thousands of cycles for a block of 928.8, for CPU0 and then for CPU1:

| Song | Track | Mean | Slowest | CPU0 to CPU1, mean (calculated) |
| --- | --- | --- | --- | --- |
| `song-busy` | Sampler | 116.9, 107.5 | 166.3, 155.8 | 1.09 |
| `song-busy` | Synthesizer | 152.9, 140.9 | 175.6, 159.1 | 1.09 |
| `song-busy` | Synthesizer | 150.2, 139.3 | 168.7, 156.6 | 1.08 |
| `song-busy` | Drums | 221.1, 207.4 | 242.6, 227.2 | 1.07 |
| `song-load` | Sampler | 120.4, 108.8 | 170.8, 158.0 | 1.11 |
| `song-load` | Synthesizer, which loads a patch | 163.2, 150.7 | 210.0, 195.4 | 1.08 |
| `song-load` | Synthesizer | 150.2, 139.7 | 170.2, 157.3 | 1.08 |
| `song-load` | Drums | 222.4, 207.9 | 241.0, 228.6 | 1.07 |
| `song-drums` | Synthesizers | 160.9, 151.1 and 153.1, 144.1 | 190.9, 178.9 and 177.2, 165.8 | 1.06, 1.06 |
| `song-drums` | Drums | 222.6, 208.8 and 218.0, 205.6 | 242.5, 226.0 and 230.5, 219.5 | 1.07, 1.06 |
| `song-slowest` | Synthesizers | 200.8, 189.4 and 186.6, 176.9 | 238.9, 225.8 and 217.3, 205.5 | 1.06, 1.05 |
| `song-slowest` | Drums | 228.7, 214.0 and 222.3, 209.9 | 250.5, 234.9 and 240.7, 229.7 | 1.07, 1.06 |

- **A move costs a track no time that these figures show.** The drums and the sampler of `song-busy` took 338.0 on CPU0 while they moved and 339.9 where they stayed, and both synthesizers 280.2 and 283.1 on CPU1 (the sums are calculated from the means).
- A track takes 1.05 to 1.11 times as long on CPU0. The interrupts explain only a part of it, as in Section 2.7.
- 4,096 reads of RAM took 68.38 thousand cycles from 4 KiB and 68.32 from 64 KiB (measured). More memory costs nothing, so no data cache of up to 32 KiB lies in front of the RAM of the engine (inferred).

The same run timed the division by instrument again, with the reverb on each core (Section 2.5.14).

The demo song took 65.6 thousand cycles in the mean from the start of a block to its first exchange, and 231.4 at most, in 1,024 blocks (measured). The emulator gave 26.8 and 52.1 for the same image, without the misses of the cache. This build does not report which block took 231.4. The next one does (Section 2.5.16).

In the test of the shared cache, other work of the same size on CPU1 made 20 KiB of code 12.51 times as slow, 12 KiB of code 1.40 times, 20 KiB of constants 1.35 times, and 12 KiB of constants 1.12 times (measured). Two cores that run much different code from the flash at once are therefore the danger, and not the move of a track.

#### 2.5.16. The Division by the Patches

The silent test build of commit `1dd219a7b` ran on the unit on 2026-12-31, three times for 8 rounds at 320 MHz. It compared the present division of the tracks with the one that the table of costs gives for the patches of a song (Section 5.9 of `docs/design/benchmark.md`). No block of the three runs had a wrong digest (measured).

Each cell gives the mean and the slowest block in thousands of cycles, as the median of the three runs. In the first five songs, the present division gives the drums and the sampler, or both kits, to CPU0. In the others, it gives tracks 1 and 2 to CPU0. The changes are the medians of the changes in each run. They were predicted before the run by a simulation from the times of single tracks, and by the emulator:

| Song | Present division | By the patches | Change (measured) | Change by the simulation | Change by the emulator |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | 452.0, 514.8 | 414.3, 507.9 | -8.3%, -1.7% | -9.0%, -3.3% | -7.6%, -6.7% |
| `song-load` | 467.3, 532.6 | 428.1, 508.6 | -8.4%, -4.5% | -10.1%, -7.4% | -8.3%, -7.5% |
| `song-drums` | 527.2, 570.2 | 471.4, 524.7 | -10.4%, -8.0% | -11.3%, -9.5% | -9.7%, -8.6% |
| `song-slowest` | 550.8, 606.4 | 524.0, 582.4 | -4.9%, -4.0% | -6.3%, -7.2% | -5.2%, -4.2% |
| `Changing` | 736.5, 791.2 | 682.6, 757.7 | -7.3%, -4.2% | None | -10.3%, -4.0% |
| `TwoChops` | 500.3, 543.5 | 453.9, 512.4 | -9.3%, -5.7% | -11%, -11% | -9.1%, -9.0% |
| `ThreeKits` | 720.4, 787.8 | 693.7, 770.0 | -3.6%, -2.3% | -5%, -4% | -0.6%, -0.6% |
| `KitWithChop` | 684.5, 747.2 | 624.4, 707.8 | -8.8%, -5.3% | -18%, -19% to -23% | -4.9%, -7.0% |

- **Every song gets shorter, in the mean and in the slowest block.** The three runs agree within 0.6 points in each mean. The slowest block of `Changing` varies most, from -3.0% to -6.9%.
- **The mean of `song-slowest` misses the limit of -5% that was set before the run.** The three runs gave -4.77%, -4.86%, and -4.94%. The predictions were -5.2% and -6.3%.
- **The gain of the slowest block was predicted too high in most songs.** For `song-busy`, -3.3% and -6.7% were predicted, and -1.7% was measured. Section 6.2 of `docs/design/instrument.md` explains this block.
- For the songs with expensive effects, the simulation used the table of costs, because no times of their tracks exist. It gave 779 to 800 for the mean of `ThreeKits` with the division by the patches, and the emulator gave 646. The unit took 693.7. For `KitWithChop`, the two gave 588 to 599 and 528, and the unit took 624.4.

With tracks 1 and 2 on CPU0 (`Division::FIXED`), the first five songs took 521.6, 523.8, 582.1, 617.4, and 726.1 in the mean, and 589.1, 586.0, 623.9, 662.3, and 831.3 in the slowest block. The firmware has its tracks in another order, so these figures do not describe it.

**Two full voices of the sampler fit beside a busy song.** With the time before the first exchange, `TwoChops` took at most 785.2 with the present division and 753.6 with the one by the patches, the highest value of the three runs. A block has 928.8.

The demo song took 76.7 to 76.8 thousand cycles in the mean before its first exchange, and 231.0 to 232.0 at most, always in block 0. After the first 16 blocks, the largest times were 125.0, 123.3, and 129.8, in the blocks 188, 62, and 877 (measured).

### 2.6. CPU1, TIMER4, and RAM at a Reset

This project measured these values on 2026-12-28 with the test builds of commits `5882dd4d` and `b549b84f`, in the sessions of Sections 4.10 and 4.11 of `docs/research/device-safety.md`. The table holds the first session. The recovery core reads the registers at each start before it changes them.

| Last reset | Control register of TIMER4 | Count of TIMER4 |
| --- | --- | --- |
| By the watchdog, in the proof `failed-starts` | 0 | 198,950,726 |
| By the watchdog, step 1 | 0 | 197,065,089 |
| By the watchdog, step 3 | 0 | 197,932,354 |
| By the watchdog, step 4 | 0 | 199,669,164 |
| Core reset into download mode, and then the restart by M-Flasher | 0 | 720,443 and 720,951 |

- **TIMER4 stops at a reset and keeps its count.** This holds for a reset by the watchdog and for a core reset. The last two counts are 30.0 ms, which is the wait of the recovery core before it asks for download mode (calculated). Neither the ROM nor M-Bootloader changed the count.
- **The watchdog waited 8.32 s** after its last feed in step 4 (calculated from the counts).
- **CPU1 works on this unit.** A loop of 24 cycles in RAM made 110,904,383 passes in the 199,627,605 ticks between the last feed and the stop of TIMER4, which is 24.000 cycles for each pass (calculated).
- **CPU1 stopped together with TIMER4.** The loop stored the count of TIMER4 in each pass, which takes 1.8 ticks. Its last value was one tick below the count that stayed. Its counter then stood still, and the hold bit was set. The values do not show whether the watchdog itself stopped both or something directly after it (inferred).
- **The hold works.** In step 3, the counter stood at 156 directly after the hold, 10 ms later, and after the reset. The hold only writes when the bit is clear, so the bit read as clear while CPU1 ran (inferred).
- The control register of CPU1 read `0x01000002` at every start of both sessions whose record was read.
- The 512 bytes from `0x01C7F600` kept their contents over a reset by the watchdog.

The second session repeated these steps with a loop that also stores the control register of TIMER4 in each pass, and then ran real work on CPU1 (measured, unless marked):

- **CPU1 stops at a reset by the watchdog.** The last count that CPU1 stored was 196,537,605, and the count that stayed was 196,537,608. The control register that CPU1 stored last was 9, so TIMER4 still ran in its last pass. A CPU1 that ran on past the reset would have stored 0. Its counter then stood still at 72,776,457, which is one pass for each 36.0 cycles (calculated).
- **The watchdog waited 8.19 s** after its last feed this time (calculated).
- **The other counts of TIMER4 agree with the table.** It kept 196,836,496 after the proof `failed-starts`, and 720,440 and 721,138 after the core resets.
- **CPU0 works beside an endless loop on CPU1.** The unit answered for 14 s, and the loop went on. The `7D` message then led to download mode. CPU1 was held there, and its counter stood still. Whether a core reset without a hold stops CPU1 was not tested.
- **CPU1 takes the exception for its own illegal instruction, and CPU0 does not.** CPU1 stored the cause 2 from `0x01EEF2D4` and the address `0x01C5BBC8`, which lies in the code of the worker in RAM. The register for faults that both cores share read 0. CPU0 went on and reported the fault without a reset. Other kinds of faults were not tried.
- **After 12 s without power, nothing was left.** The reset cause was power-on, the count of starts was 1, and the mailbox had lost its mark (step 9).

### 2.7. Data That Passes Between the Cores

A core that takes over data from the other one needs two things. No cache may hold an old copy, and the word that announces the data must not become visible before the data.

| Finding | Source | Evidence | Confidence |
| --- | --- | --- | --- |
| The cache for constants serves the flash. After 7 of its 8 ways were taken away, reads of more than 16 KiB of the flash took 57 times as long. | [BSP] `chip/fm1_cache_ram.h`, measured by the project Optimist | Code | Medium |
| The SDK gives an address below `0x4000000` no second address that bypasses the cache. It gives one to the addresses above, where external RAM lies. The main RAM is at `0x01C00000`. | [JL-CPU] `NO_CACHE_ADDR` | Code | High for the macro |
| The main RAM goes through no data cache. | Reads from 4 KiB and from 64 KiB take the same time (Section 2.5.15). It is also inferred from both rows above, and from the audio output: its DMA unit reads blocks from the main RAM that CPU0 has written with no other step than `csync` ([RUST-BSP] `fm1/src/audio.rs`), and the unit plays them. | Inferred | Medium |
| The registers of the caches exist once for both cores | [BSP] `chip/fm1_cache_ram.h` | Code | High |
| 1,000 messages from CPU0 to CPU1 arrived with no old data, with `csync` around the data and without it. The exchange around them used `csync` in both cases, so this proves no rule. | [ISA-APP4], measured by that project | Web | Medium |
| 1,000 runs in which each core stored a word and then read that of the other one never gave two old values, with the same limit | [ISA-APP4], measured by that project | Web | Medium |
| `lockset` keeps the other core out until `lockclr`. With it, two cores raised a counter 2,000 times without a loss, and without it to 1,455. | [ISA-APP4], measured by that project | Web | High for one FM-1 |
| Whether `lockset` orders other accesses, whether it is fair, and what happens if a core is held while it has the lock | [ISA-GAPS] calls the first two open. No source names the third. | - | - |
| `testset b[ADDRESS]` followed by `ifeq` is the lock of the SDK, with `csync` before and after it | [JL-CPU] `arch_spin_lock` | Code | High for the use, none for a test on an FM-1 |
| The pinned compiler turns `fence(SeqCst)` into `csync`. It adds no `csync` to a load or a store of any ordering. A read-modify-write calls a function that masks interrupts, takes `lockset`, and runs `csync` before and after the access. | Compiled and disassembled by this project on 2026-12-30 | Code | High |

If the main RAM did go through the one cache that both cores share, both cores would still see the same lines (inferred). What remains open is the order in which one core sees the writes of the other one.

The runs of Section 2.5.14 show this for the exchange of this project:

- 1,920 blocks were rendered on both cores in three ways, and each had the bits of the block of one core (calculated from 20 rounds of 4 songs with 8 blocks).
- In each block, CPU1 read events, patches, and blocks of sound that CPU0 had just written, and CPU0 read the sound of two tracks and the echoes that CPU1 had just written.
- At each of the 240 starts, CPU0 had created and rendered all tracks, and CPU1 then went on with the state of two of them, 11,872 bytes each. These are 480 moves of a running track from CPU0 to CPU1.
- No running track moved from CPU1 to CPU0, because each start overwrites everything. The reverb and its line did not move back and forth either. They stay on one core during a song, and only what was sent and the echoes pass between the cores.

The run of 2026-12-31 closed the gap of the last point (Section 2.5.15). In 640 blocks, each of the four tracks changed its core at every exchange between two blocks of a song. These are 280 moves of each track in each direction (calculated), and each block had the bits of the block of one core.

The runs therefore show no error of the exchange on this unit. They do not prove an order, and they lasted seconds.

The runs also give the speed of the cores. The same track took 1.05 to 1.11 times as long on CPU0 as on CPU1 (Section 2.5.15). The interrupts of 3.8% explain only a part of it.

## 3. FFT and Other DSP Units

The chip has a fixed-point unit that computes FFTs and vector operations. Community projects have driven it on an FM-1 [EMU-102] [DOCK].

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Registers | CON `0x1EE0400`, CADR `0x1EE0404`, CONST `0x1EE0408` | [DOCK] | High |
| Operation | CADR points to a descriptor in internal RAM. CON starts the job and reports that it is done. | [DOCK] [JLSDK] | High |
| Sizes | 10 to 2,048 points, with factors 2, 3, and 5 | [EMU-102] [JLSDK] | High |
| Format | 32-bit integers with a 29-bit data path. Results wrap at plus or minus 2^28. | [EMU-102] | High |
| Scaling | The forward transform is not scaled. The inverse is divided by 2^floor(log2 N). | [EMU-102] | High |
| Time for a real FFT | 256 points in 8.6 us, 1,024 points in about 40 us | [EMU-102], measured by that project | High |
| Vector operations | Add, multiply, complex multiply, multiply-accumulate, dot product, and maximum on 8, 16, and 32-bit integers | [JLSDK] | High |
| Sharing | The vendor driver takes one lock for FFT and vector jobs, so jobs from two cores run one at a time | [JLSDK] | High |
| Hardware EQ | About 26 to 34 cycles per sample and section | [EMU-102] | Medium |
| Hardware sample rate converter | About 700 cycles per output sample and channel | [EMU-102] | Medium |

The cycle counts of [EMU-102] are ticks of a 240 MHz clock, not CPU cycles. A 256-point real FFT takes 2,068 ticks, which is about 3,100 CPU cycles at 360 MHz (calculated).

No source shows this unit doing audio processing on the FM-1. fm1-tona drives it for a spectrum display only [TONA].

## 4. Memory

### 4.1. RAM

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| Total SRAM | 578 KB | [JLDOC] | Web | High |
| Main region | `0x01C00000..0x01C80000`, 512 KiB, with the top reserved | [BSP] `chip/fm1_flash_policy.h` | Code | High |
| Usable in the h1 layout | 475,136 bytes, which is 464 KiB. h1 uses 416,220 of them. | [H1] `docs/ARCHITECTURE.md` | Code | High |
| Usable with fm1-rust | One region of 496 KiB, of which up to 480 KiB is left after the default stacks | [RUST-BSP] | Code | High |
| Read time | About 35 ns for a 32-bit read, perhaps with loop overhead included | [WIKI-MEM] | Web | Medium |
| External RAM | None | [OPEN] [WIKI-HW] | Web | High |
| Data cache as RAM | 1 to 7 of the 8 ways, 4 KiB each, at `0x01F28000` | [BSP] `chip/fm1_cache_ram.h` | Code | High |

### 4.2. Flash

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| Size | 1 MiB of SPI NOR flash, for code, samples, projects, and the unit's own data | [BSP] | Code | High |
| Chip identifiers | `0x856014` (Puya P25Q80) or `0xB36014` (UC25HQ80, on newer units) | [BSP] `chip/fm1_flash.h` | Code | High |
| Execution | Code runs in place from a window at `0x02000000`, through the cache | [WIKI-MEM] [OPEN] | Web | High |
| Cache miss | 473 to 746 cycles at 320 MHz on this unit, or 1.5 to 2.3 us (Section 2.5.9). Other projects: about 1.29 us for a 64-byte line, or roughly 50 MB/s (derived). Another project cites about 480 cycles for 64 bytes of sequential code, which is 1.33 us at 360 MHz (calculated). | [EMU] [MATRYOSHKA-EMU] | Code | Medium |
| Sector erase | 4 KiB in 17 to 18 ms with interrupts off. On this unit, two erases took 14.5 and 15.0 ms (Sections 4.2.2 and 4.2.3). | [WIKI-FLASH], and measured by this project | Web | High |
| Page program | 1.70 ms with interrupts off. On this unit, the longest of 16 pages took 2.15 ms in one run and 2.70 ms in another (Sections 4.2.2 and 4.2.3). | [WIKI-FLASH], and measured by this project | Web | Medium |
| Sliced erase | 21 to 25 ms per sector, with interrupts off for at most about 1 ms at a time | [WIKI-FLASH] | Web | Medium |

The flash controller has its registers from `0x40200` on. The driver of the project store writes some of them (`docs/design/flash-storage.md`). Its half that reads ran on the unit on 2026-12-30, in the test build `vave-firmware-store-read` of commit `1a2ecd60a`. It turned the controller off, read the chip through SPI0, and turned the controller on again, many times in 16 looks. Its half that writes erased and programmed one sector on the same day, in the test build `vave-firmware-store-sector` of commit `d4f163fd6`, and another sector on 2027-01-01 (Section 4.2.3). The test build reads `SFC_CON` and `SFC_BAUD` in the test of CPU1 (Section 5.9 of `docs/design/benchmark.md`). On this unit, `SFC_CON` read `0x809803B5` and `SFC_BAUD` read 1 on 2026-12-28 (measured by this project). That is quad output, a pause field of 9, and the smallest divider.

The looks of 2026-12-30 showed this (measured by this project, with the whole result in Section 4.2.1):

- `SFC_CON` read `0x009803B5` or `0x809803B5`. Bit 31 is 1 while the controller moves data ([BSP] `chip/fm1_flash.h`, code, High). Every other bit was the same in all 16 looks, also after the driver had written the word back.
- The chip gave the identifier `0xB36014` and the status registers `00` and `02` each time. No protection bit is set.
- SPI0 read the same bytes as the window at four places of the application, once the window showed them without descrambling. It read them at the clock setting of the driver, after the switch to 320 MHz.
- A look with the identifier, both status registers, and 5 pages of 256 bytes took at most 41,667 ticks of the 24 MHz crystal, or 1.74 ms (calculated). Both cores have no flash in that time.
- The store for projects as it was then, `0xC8000..0xDC000`, is blank. The looks found that for the first page of each of its five places, and a backup made after them for the whole range.

Sources state this about both registers:

- `SFC_CON` at `0x40200` holds the read mode in bits 11 to 8, and `SFC_BAUD` at `0x40204` the divider ([BSP] `chip/fm1_flash.h`, code, High). M-Bootloader writes the mode words `0x00280381` for quad output, `0x00260581` for quad input and output, and `0x00260781` for the continuous form ([MBOOT] section 3.6, web, Medium). It says that the stock configuration reads with quad output and that the other modes are not verified on hardware.
- Skiff sets `SFC_BAUD` to 1 for its switch to 320 MHz, which gives 80 MHz. It also sets bits 23 to 20 of `SFC_CON` to 9, for a chip select that is high for 45 ns ([SKIFF-CLOCK], code, High). The switch of this project changes neither register. If the divider was 2 before, the flash clock fell from 90 to 80 MHz with it (inferred).
- The chip maker recommends 60 to 80 MHz for the flash clock [JL-CLOCK] (web, High).

With quad output at 80 MHz, the 64 bytes of a line take 128 clocks, which are 512 cycles of the core. With the command, the address, and 9 clocks between two reads, they take 177 clocks or 708 cycles (calculated). The misses of this unit cost less than either. The core may go on before the whole line has arrived (inferred). A divider of 1 stands for 80 MHz by the source for Skiff above, and nobody has measured the clock.

Execution from flash stops while the flash is erased or programmed, so all code that runs during that time must be in RAM [BSP].

This is the stock V15 layout, as the community wiki states it ([WIKI-FLASH], code, High). Each range excludes its end.

| Range | Stock use |
| --- | --- |
| `0x00000..0x04000` | Boot area: flash header, bootloader, and configuration with the chip key |
| `0x04000..0x93000` | Application |
| `0x93000..0xE9000` | Configuration store. On one unit its data was at `0xE8000`, with radio calibration in it, of which one record is measured per unit. |
| `0xE9000..0xEA000` | Bluetooth address and pairing |
| `0xEA000..0xFC000` | User patches and resources |
| `0xFC000..0xFF000` | None listed. Firmware of the Felucca family keeps settings here, and h1 has two sectors at `0xFC000` ([H1] `app/app.h`). |
| `0xFF000..0x100000` | Unit data named `key_mac` |

V16 lays the flash out differently, and its application ends at `0xA9000` [WIKI-REC]. Community firmware uses the ranges above `0x93000` in its own ways, so data from an earlier firmware can be anywhere there.

This project read the whole flash of this unit twice on 2026-12-22, with identical results. The unit ran stock V15, which the owner had reinstalled after community firmware. The method is in Section 4.5 of `docs/research/device-safety.md`. The board revision and the clock were not recorded. The flash chip is `0xB36014`.

Later on the same day, M-Bootloader replaced the stock content of `0x00000..0x04000`, and nothing else changed (Section 4.6 of `docs/research/device-safety.md`). The table shows the state before that.

| Range | Content on this unit |
| --- | --- |
| `0x00000..0x94000` | In use |
| `0x94000..0xE8000` | Blank, which means that every byte is `FF`. This includes the range where an update is staged. |
| `0xE8000..0xF2000` | In use. `0xE8000` starts with `55 AA AA 55`, as on the unit in [WIKI-FLASH], and has 143 bytes that are not `FF`. The sector at `0xE9000` has 10. |
| `0xF2000..0xFA000` | Blank. Since 2027-01-01, `0xF7000..0xF8000` holds a test pattern (Section 4.2.3). |
| `0xFA000..0xFE000` | In use. The settings of h1 may be what is left at `0xFC000` (inferred). |
| `0xFE000..0x100000` | Blank, including `key_mac` |

The unit works with `key_mac` blank. No source that was read says whether that is normal on an FM-1. These three come closest (code, Medium):

- The stock package holds only `FF` for this sector ([BASE-BLE] Section 1).
- With no factory address there, stock V15 makes a Bluetooth address at its first start and stores it at `0xE9000`. The fm1-base project saw this in an emulator ([BASE-BLE] Section 11).
- M-Unbricker describes the sector as the factory Bluetooth address "where present" ([UNBRICKER] `rescue/README.md`).

#### 4.2.1. The Chip Read Beside the Running Firmware

The build of commit `1a2ecd60a` ran on the unit on 2026-12-30 (measured, as the coordinating agent reported it):

| Value | Result |
| --- | --- |
| Refusal, looks, looks that differ | 0, 16, 0 |
| Identifier | `0xB36014` |
| Status registers | `00` and `02`, so no protection bit is set, and quad output is on |
| `0x40200` | `0x009803B5` in every look, and bit 31 was also 1 in some |
| Address test, with the addresses `0x04000`, `0x6A5C3`, `0x95A3C`, and the end of the application | All four places match in every look |
| First pages of the five places | All blank, with the CRC-32 `0x94AF80BC` |
| Longest look | 41,667 ticks of the 24 MHz crystal, which are 1.74 ms (calculated) |

No block of sound came late after the start. The whole flash was compared afterwards. Between the backup from just before the write and the one of 03:49 UTC, after the build had run, only `0x04000..0xA6000` differs, which is the range of the package. From `0xB1000` on, the flash is the same as in the first backup of 2026-12-22, and `0xC8000..0xDC000` is blank. The build therefore changed nothing but its own package.

#### 4.2.2. The First Sector Written by the Firmware

The build of commit `d4f163fd6` wrote the sector on the unit on 2026-12-30 (measured, as the coordinating agent reported it). The order went out at 09:13:48 UTC, and the end was seen at 09:14:25:

| Value | Result |
| --- | --- |
| Looks before the write | As in Section 4.2.1, with a longest look of 41,690 ticks |
| State, refusal, operations | `done`, 0, 17 |
| CRC-32 of the sector through the window | `0xAFCAEEC3`, which is that of the pattern |
| Erase | 346,871 ticks of the 24 MHz crystal, which are 14.5 ms (calculated) |
| Longest page | 51,692 ticks, which are 2.15 ms (calculated) |
| Late blocks | 1, during the write |
| Battery count | 621 before and 620 after |

The cause of the late block was not looked for. An operation masks interrupts for longer than a block lasts, so it probably comes from the write (inferred).

The backups of the whole flash from 09:11 UTC, before the write, and from 09:46 UTC, after it, differ only in `0x04000..0xB0000`, the range of the package, and in `0xD5000..0xD6000`. That sector was blank before, and its CRC-32 in the second backup is `0xAFCAEEC3`. The build therefore changed nothing but its package and its sector.

#### 4.2.3. A Sector of the Present Store

On 2027-01-01, the build `vave-firmware-store-sector` of commit `ab1a82eaf` wrote the sector `0xF7000..0xF8000` on the unit, the second sector of the place `0xF6000..0xFA000` (measured by this project, at 319.9 MHz by the status message). It is the first build on the unit whose writing routine has the step of Section 5.7 of `docs/design/flash-storage.md`. M-Flasher had verified the package.

The looks at the start gave this:

| Value | Result |
| --- | --- |
| Refusal, looks, looks that differ | 0, 16, 0 |
| Identifier and status registers | `0xB36014`, `00` and `02` |
| `0x40200` | `0x009803B5` in every look, and bit 31 was also 1 in some |
| Address test, with the addresses of Section 7.1.3 of `docs/design/flash-storage.md` | All four places match |
| First pages of the five places | Those of the two places in `0xF2000..0xFA000` are blank. The CRC-32 of all five is `0x47A59BE6`, as calculated from the backups before the run. |
| Longest look | 43,280 ticks of the 24 MHz crystal, which are 1.80 ms (calculated) |

The order to write went out between 02:13:36 and 02:13:49 UTC, and the end was seen at 02:13:58:

| Value | Result |
| --- | --- |
| State, refusal, operations | `done`, 0, 17 |
| CRC-32 of the sector through the window | `0xAFCAEEC3`, which is that of the pattern |
| Erase | 359,359 ticks, which are 15.0 ms (calculated) |
| Longest page | 64,776 ticks, which are 2.70 ms (calculated) |
| Late blocks | 1, counted from the restart before the write until after its end |
| Battery count | 624 before and after |

The longest page took 0.55 ms more than in the run of Section 4.2.2 (calculated). The cause was not looked for.

The backups of the whole flash from before and after differ only in `0x04000..0xB8000`, the range of the packages, and in `0xF7000..0xF8000`. That sector was blank before, and its CRC-32 in the second backup is `0xAFCAEEC3`. The build therefore changed nothing but its package and its sector.

The run shows that the driver with the step can erase and program one blank sector of the present store. It does not show these things:

- How the driver behaves over many writes, or on a sector that holds data.
- That a project can be saved. The project store has not run on the unit.
- What a cut of the power does to a write.
- That the step stops a wrong command. Only the trials in the emulator test this.

## 5. Audio Output

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Path | I2S (ALNK0) with DMA to an external stereo DAC, 24-bit | [OPEN] [BSP] | High |
| DAC | Probably a Cirrus Logic CS4344, read from a photo | [WIKI-AUDIO] | Medium |
| Sample rate | 44.1 kHz nominal, 24 MHz / 544 = 44,117.6 Hz actual | [BSP] `boards/fm1/fm1_audio.h` | High |
| Block in the vendor SDK | 128 frames, which is 2.9 ms | [OPEN] | High |
| Sample format | Interleaved stereo, signed Q23 in 32-bit words | [BSP] | High |
| Outputs | 3.5 mm stereo jack, and a built-in speaker that a plug in the jack mutes | [MAN] | High |
| Channels of the speaker | The left one only | Observed by the owner on the unit on 2026-12-29 | High |
| Jack detection | PB5 reads 0 when a plug is inserted, and bounces for about 150 ms | [BSP] `boards/fm1/fm1_jack.h` | High |
| Analogue inputs | None | [OPEN] | High |

With nothing plugged into the jack, the unit plays through the built-in speaker. fm1-rust states that a plug mutes the speaker ([RUST-BSP] `fm1-audio/README.md`), and an owner reports the speaker working ([WIKI-TEAR]) (code and web, High). That a plug mutes it was not tested here.

The built-in speaker plays only the left channel. The owner heard this on 2026-12-29 with the first build with sound on the unit: sounds that were panned hard to the right could not be heard at all. No source was found that says so. Firmware therefore has to put both channels into the left one while the speaker plays (Section 6 of `docs/design/instrument.md`).

Firmware can silence the speaker by sending zeros, which silences the jack too. No source shows a pin that mutes the speaker or its amplifier. PC6, which one source calls a codec reset, is the I2S data line ([WIKI-AUDIO], code, High).

The chip reads MASTER through an ADC on pin PB6, so its position changes the volume only when the firmware applies it ([WIKI-CTRL], code, High). When the firmware hangs, the DMA repeats the last block unless something clears the run bit of the output ([BSP] `boards/fm1/fm1_audio.h`, code, High).

## 6. Controls and Display

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Keys | 27, from F3 to G5, each with an LED | [MAN] [OPEN] | High |
| Key velocity | No dedicated sensor. Community code derives velocity from the ADC on all keys, and pressure on the lower 20. | [WIKI-CTRL] | Medium |
| White and black keys | 16 white and 11 black | [RUST-BSP] `fm1/src/panel/state.rs`, code | High |
| Buttons | 14, each with an LED | [MAN] | High |
| Names of the buttons | OCT-, OCT+, FX, SEL, ENV, LFO, EDIT, GLO, HOME, SAVE, ARP, SEQ, PLAY/STOP, and REC. This is the order of the button numbers in the code, not the layout of the panel. | [RUST-BSP] `fm1/src/panel/controls.rs`, code | High |
| Encoders | 7, endless, with no push switch | [MAN] [WIKI-CTRL] | High |
| Names of the encoders | SELECT, PRESETS, ALGORITHM, and 1 to 4 | [RUST-BSP] `fm1/src/panel/controls.rs`, code | High |
| MASTER | Potentiometer, 10-bit | [OPEN] [BSP] | High |
| Screen | 1.54 inch, 240 x 240 pixels, RGB565, ST7789 class | [MAN] [OPEN] | High |
| Screen bus | Write-only SPI with DMA. A full frame takes about 77 ms at 12 MHz. | [BSP] [EMU] | High |
| Panel revisions | Newer units need the vendor's full start-up sequence and perhaps a 12 MHz bus | [WIKI-DISP] | Medium |

These pins and registers drive the panel. The Evidence column of this table is always Code, and no row was measured by this project:

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Rows of the lights | PA9, PA10, PH6, and PH9. The wiki reports them as seen on hardware. | [RUST-BSP] `fm1/src/panel.rs`, [BSP] `boards/fm1/fm1_input.h`, [WIKI-CTRL] | High |
| Rows of the switches | PA0, PA5 to PA8, and PB7. The wiki reports them as seen on hardware. | The same | High |
| Pins of the display | PC10 data, PC9 clock, PC8 data or command, PC7 select, on SPI1 | [BSP] `boards/fm1/fm1_lcd_hw.h` | High |
| Register `0x51020`, `JL_IOMAP->CON1` | Bit 4 selects the pins of SPI1: 0 for those on port A, and 1 for the other group, with PC9 and PC10. The display needs 1. | [JLSDK] `asm/spi.h` and `WL82.h`, [BSP] `boards/fm1/fm1_lcd_hw.h` | High |
| Start-up of the newer panel | A list of 95 bytes in the encoding of its source, with waits of 150 ms, 100 ms, and 120 ms. felucca-bsp reports that newer units show wrong colours or nothing without it. | [BSP] `boards/fm1/fm1_lcd_init.h`, at c29b169, read on 2026-12-24 | Medium |

The commands `FA`, `FC`, and `FE` of the ST7789V program its permanent memory, and the data sheet asks for an external supply of 7.5 V for it [ST7789V]. No source that was read uses them on an FM-1.

The flash chip of this unit is of the kind that others found in units with the newer panel [WIKI-DISP], so it probably has that panel (inferred). Nobody has tested it.

The backlight pin PA2 also enables the key matrix ([BSP] [WIKI-DISP], Medium), so firmware cannot turn the backlight off and still read the keys (inferred).

## 7. Connections

| Item | Value | Source | Evidence | Confidence |
| --- | --- | --- | --- | --- |
| USB | Full speed, 12 Mbit/s, in every FM-1 project found | [BSP] `chip/fm1_usb.h` | Web | High |
| USB endpoints | EP0 plus four in community code, which puts audio on EP4 | [BSP] | Web | High |
| USB audio | h1 sends 10 channels at 44.1 kHz, from the unit to the host only | [H1] `README.md` | Code | High |
| Largest audio packet | 920 bytes for 10 channels of 16-bit audio, of 1,023 allowed per 1 ms | [BSP] `chip/usb.c` | Web | High |
| Host support for 10 channels | macOS, iPadOS, and Linux. Windows may refuse it. | [HORTATOR] | Web | Medium |
| USB host mode | The port supplies no power | [WIKI-USB] | Web | Medium |
| MIDI | USB, Bluetooth LE, and a 3.5 mm TRS input. There is no TRS output. | [MAN] [BSP] | Web | High |
| Radio | Bluetooth and Wi-Fi in the chip | [DS11] | Datasheet | High |

## 8. Power and Debugging

| Item | Value | Source | Confidence |
| --- | --- | --- | --- |
| Battery | 3.7 V, 2,000 mAh. The unit runs from it, so cutting USB power does not reset the unit. | [MAN] [LUNAR] | High |
| Power switch | Slide switch that cuts the chip's power with the battery in, according to one project | [LUNAR] | Medium |
| PB1 | Battery measurement. Held low for 8 s it resets the chip, so firmware never drives it low. | [BSP] [DS11] | High |
| Watchdog | 1 ms to 32 s, with a direct reset option | [JL-WDT] | Medium |
| Debug header | None found on the board. The vendor keeps its debug interface for internal use. | [WIKI-HW] [JL-SDTAP] | Medium |

The core has a cycle counter at `0x01EEE218`, and counters of stalls for fetches, reads, and writes at `0x01EEE200`, `0x01EEE208`, and `0x01EEE210` ([BSP] `chip/fm1_perf.h`, code, High). They stand still until bits 0 to 2 of `DBG_CON` at `0x01EEE344` are set. The file says that nobody knows whether these bits are safe while an application runs, because they may also arm fault exceptions. The chip maker's SDK has code that sets bits 0 to 2 for CPU0 and bits 8 to 10 for CPU1 and then reads the counters of both cores, but `#if 0` turns it off [JL-DEBUG]. It shows that the maker foresaw this use and not that it is safe. The probe of [ISA-PROBE] set the bits for short tests in an application of its own, which ran from RAM with one core, and reports no fault from them. The timing program of this project set them too, in the ROM of this unit at 48 MHz (Section 2.2), and no fault followed.

The state of knowledge about these counters is this:

- The same three bits start the cycle counter and the counters of stalls. The wiki does not know whether the counters of stalls count cache misses, or whether the bits are safe while an application runs ([WIKI-PERF], web, Medium).
- An issue of felucca-bsp reports 360,031 counts in a millisecond at 360 MHz and still calls the safety of the bits open ([BSP-18], web, Medium).
- On this unit, the bits were set for less than 1 ms at a time in the test build, without a fault. The counters count the cycles of waiting (Section 2.5.12).

With no debugger, all feedback comes through USB, the screen, the LEDs, and the audio output.

Firmware reads the battery as a raw ADC count on PB1. fm1-rust samples it about ten times per second and gives no voltage for it ([RUST-BSP] `fm1/src/panel/controls.rs`, code, High). The wiki leaves open what a count means in volts [WIKI-PWR].

fm1-base measured it with a meter on the battery of one FM-1 ([BASE-VOLTS], measured by that project, Medium):

- One count is 6.61 mV. Ten readings from 3.65 to 4.14 V lie within 5 mV of this scale.
- The count reads about 6.5 to 8 counts too high while the unit charges.
- Below 522 counts (3.45 V), the reading of that unit stopped falling, although the battery went on down.

Nobody has checked the scale on this unit. Other firmware shows 0 to 3 bars, with these thresholds:

| Count | Bars from here on | Volts by the scale of fm1-base (calculated) |
| --- | --- | --- |
| 531 | 1 | 3.51 |
| 561 | 2 | 3.71 |
| 591 | 3 | 3.91 |

- fm1-base calls them the thresholds of the stock firmware, and changes a bar only when the count is 4 past its threshold ([BASE-BATT], code, Medium). This project has not checked them in the stock firmware.
- X0X, Felucca, Elixir, Hortator, Skiff, Loom, Sloop, and Ravel use the same thresholds ([X0X-BATT] [FELUCCA-BATT] [ELIXIR-BATT] [HORTATOR-BATT] [SKIFF-BATT] [LOOM-BATT] [SLOOP-BATT] [RAVEL-BATT], code, High). Evenkeel names them too, and calculates a percentage from them ([EVENKEEL-BATT], code, High). Several of these projects name each other as the source, so they are not independent.
- fm1-rust warns of a low battery after three readings below 557, and ends the warning after three at or above 565 ([RUST-BATT], code, High). These counts are the threshold of 561 with the 4 counts of fm1-base.

On this unit, the count was 620 at the start of the session of Section 4.9 of `docs/research/device-safety.md` and 617 about 65 minutes later (measured by this project on 2026-12-24). The unit charged during some pauses in that time, so the two counts do not show how long the battery lasts. By the scale of fm1-base, 620 is about 4.10 V, and 565, the limit of the flash gate, is about 3.73 V (calculated).

With the 5 V off and the timing image running, the count fell from 597 to 578 in 3 h 42 min (measured by this project on 2026-12-27). That is about 5 counts per hour (calculated). It is one part of the discharge curve and does not show how long a full battery lasts.

When the 5 V came on, the count rose almost at once (measured by this project on 2026-12-27):

| Time | Count |
| --- | --- |
| About 11 minutes before the 5 V came on | 575 |
| About 5 s after | 581 |
| A few seconds later | 582 |
| 40 s after | 583 |

This agrees with the 6.5 to 8 counts of fm1-base. The voltage of a battery is higher while current flows into it, so the rise does not show how much charge went in (inferred).

The chip has no known signal that shows charging:

- fm1-base found that the 5 V detector and the charger registers read 0 with USB power connected. A dump of the whole P33 block was the same with and without it. By that source, the charger is a separate chip with its own LED ([BASE-BATT], measured by that project, Medium).
- fm1-rust reports a test of one FM-1 with the same result: the flags stayed clear, and connecting and disconnecting USB changed nothing visible ([RUST-BATT], measured by that project, Medium).
- On this unit, the three flags of the status message, `external_power`, `charger_enabled`, and `charge_full`, stayed at `no` throughout this measurement, although the 5 V was on (measured by this project on 2026-12-27). They therefore do not show the charging.
- fm1-rust reads whether 5 V is present and the flags of the charger inside the chip. It warns that a separate charger on the board may work independently of these flags ([RUST-BSP] `fm1/src/power.rs`, code, High).
- Stock V13 reads bit 1 of `0x51004` around each battery reading. The wiki reports that FM-1-RE takes it for a charger or USB flag, and calls that a guess ([WIKI-PWR], code, Low).

The other projects therefore show whether a USB host has configured the unit, in place of the level. Felucca, Skiff, Loom, Ravel, and Evenkeel show a bolt, Sloop and Hortator let the bars move, and Elixir shows the word USB. fm1-base notes that this state "says data, not charge" ([BASE-PLAT], code, High).

## 9. Hazards for Audio Code

- CPU1 misreads shared RAM now and then on some units, more often under load. felucca-bsp gives each job a check word and runs only the next job number. Its default on a failure is a crash record and a reboot, with an option to continue on one core ([BSP] `chip/fm1_cpu1.h`, code, High).
- Some units misread flash and SRAM at the bootloader's core voltages when both cores are busy (web, Medium). fm1-rust raises both supplies at start-up and states that it cannot confirm the voltages under load ([RUST-BSP], code, High).
- One project reports that two cores at 360 MHz crashed on some units and that 320 MHz did not ([SKIFF], web, Medium). Section 4.6 of `docs/research/device-safety.md` describes a similar report under M-Bootloader.
- 64-bit multiplies inlined among loads can leave a register one bit off. In felucca-bsp's tests on an FM-1, 16-bit loads beside such multiplies crashed the firmware within a minute, and 32-bit loads gave 2 errors in 4 billion. The same multiplies in functions that are not inlined ran for 8 minutes without a fault. The tests ran at 360 MHz, and the source does not know whether 320 MHz is free of the fault ([BSP-CPU], measured by that project, code, Medium). The Rust compiler does not avoid the pattern (Section 2.4 of `docs/research/rust-toolchain.md`).
- Misaligned loads and stores fault ([DOCK-3], web, Medium).
- Code that runs from flash is slow on a cache miss. DUB-1's peaks fell by 6 to 35% after its hot code moved to SRAM ([WIKI-PERF], web, Medium).
- USB DMA can write past the end of its buffer, according to fm1-rust ([RUST-DMA], web, Medium).

## 10. Conflicts Between Sources

| Topic | Conflict | Handling |
| --- | --- | --- |
| Exact part | AC7911B [AROUM] or AC7911B8 [FELUCCA-NOTE]. The AC7911B datasheet lacks pins that working FM-1 code uses. | AC7911B8 is assumed. Nothing in the design depends on it. |
| Clock by bootloader | The web research credited felucca-bsp with both figures. Its code names 360 MHz for M-VAVE's bootloader and does not mention V15 or V16. | The wiki and Evenkeel are cited for the versions. |
| CPU clock in tools | FM-1-RE, fm1-tona, and fm1-emu assume 240 MHz | The device figures stand. An emulator result at the default clock is not a device timing. |
| Raised core voltage | The web research said that felucca-bsp raises the voltage before it starts CPU1. Its code defines the functions and never calls them. | Section 9 credits fm1-rust, whose documentation describes the step. Evenkeel also raises both supplies. |
| Core voltage values | 1.60 V and 1.38 V by register setting [BSP], or 1.40 V and 1.20 V by probe [WIKI-PWR] | Open |
| Core count | FM-1-RE says one core | Two. The datasheet and running firmware agree. |
| DAC | FM-1-RE describes the chip's internal DAC | External I2S DAC, as working code uses |
| Floating point | One project says there is no FPU [FOMA] | There is one. The vendor's documentation and [ISA] agree. |
| Data cache | 24 KB, 32 KB, and different ways and line sizes in different sources | 32 KiB in 8 ways, from felucca-bsp's code and the chip maker, who gives the same for the instruction cache [JL-BOARD]. The line size is open: `cache.h` of the SDK defines `CACHE_LINE_COUNT` as 32 [JL-CACHE], and a probe found 64 bytes ([EMU] `XipCache`). The model of [MATRYOSHKA-EMU] uses 4 ways of 64-byte lines, which fitted an FM-1 better than 8 ways of 32-byte lines. The small cases on this unit fit 32 KiB in 8 ways with lines of 64 bytes, and one cache each for instructions and constants (Section 2.5.5). |
| SRAM total | 578 KB in all, 512 KiB in the main region | Both can hold. No source itemizes the difference. |
| High-speed USB | Excerpts of the AC7911B8 datasheet list it, on other pins | Full speed is assumed. No source shows those pins wired. |
| USB endpoints | A vendor header allows 5. Community code uses EP0 to EP4. | Consistent if the 5 includes EP0 (inferred) |
| `f32` multiply-add | 3.0 cycles for a multiply followed by an add, equal to a divide in the same test [MATRYOSHKA], or 4.9 to 5.3 cycles [EVENKEEL] | 4 cycles, which [ISA-PAIRS] measured for a multiply-add and for a multiplication followed by an addition. The loop of [MATRYOSHKA] fits it when the branch costs 6.3 cycles (Section 2.1). The gap to [EVENKEEL] is unexplained. A divide also costs 4 cycles [ISA-PROBE]. This unit gave 4.01 for both (Section 2.2). |
| Address of Hortator | Version 0.25.0 at codeberg.org/armin/hortator, or version 1.0.1 at github.com/DeadActive/hortator, which the catalogue of fm1-emu also names | Open. Web research found the note on Windows at both addresses. |
| Integer divide | 10 cycles [ISA-PROBE] [EMU-COST] or 65 to 70 [AUN] | 10 cycles in the estimates, because two separate probes agree (Section 2.1). This unit took about 19 at 320 MHz (Section 2.5.6). The cause of the difference is open, and the time may depend on the operands. |
| Load of 16 bits from RAM | 2 cycles [ISA-LLVM] or 6.8 at 360 MHz [EVENKEEL] | 2 cycles, and 1 of wait, which this unit confirms (Section 2.5.6) |
| Number of caches | felucca-bsp has one set of registers for both cores ([BSP] `chip/fm1_cache_ram.h`), so both may share the caches | Both cores share the cache for code, and probably the one for constants (inferred from Section 2.5.13). The model of Section 2.5.9 describes one core alone. |
| Taken branch | Section 2.1 | 6 cycles at the end of a loop and 9 forward, which this unit gave in RAM (Section 2.2). A changing direction is open. |
| Battery voltage | 3.7 V [MAN] or 5.7 V in one press review | 3.7 V. The review looks like an error. |

## 11. Open Questions

Questions 1 to 9 and 13 to 18 need the unit. The first five shape the design.

1. Which panel revision does this unit have? The clock that M-Bootloader 3.1 sets, which was also part of this question, is in Section 2.3.
2. Does its CPU1 misread shared RAM in a long two-core memory test? In three runs of 20 rounds and three of 8 rounds of the songs it did not (Sections 2.5.13 to 2.5.16).
3. How fast can code stream samples from flash while code also runs from flash?
4. What do the FFT unit and the hardware EQ cost from Rust, and what does `f32` code cost at 320 MHz from flash on CPU1? Section 2.5 answers the last part for the sound engine, with its busiest code in RAM and on both cores.
5. Does 10-channel USB audio run while the DAC plays?
6. Can CPU1 use the FFT unit, and does the unit need aligned buffers?
7. What is the interrupt latency while both cores and DMA use SRAM?
8. How loud is the speaker at full scale, and what does the headphone amplifier deliver?
9. Does the slide switch cut the chip's power? The RAM lost its records while the unit was off for a few seconds (Section 4.9 of `docs/research/device-safety.md`), which suggests that it does (inferred).
10. Are the two addresses given for Hortator the same project?
11. Is a blank `key_mac` normal on an FM-1, or did this unit lose its content (Section 4.2)? Backups of other units would show it.
12. Answered: no signal is known that shows the chip whether the battery charges (Section 8).
13. Do both cores share the cache for constants, as they share the one for code (Section 2.5.13)? A test has to time both cores, with constants that do not overlap.
14. Which clock does the flash of this unit use? The read mode and the divider are known (Section 4.2).
15. Are the bits of the counters of stalls safe in an application for a longer time (Section 2.5.12)?
16. What does `pfetch` cost and save? The cases of Section 2.5.12 do not show it.
17. Does a running track that moves from CPU1 to CPU0 keep every bit over a long run (Section 2.7)?
18. Does `testset` exclude the other core on an FM-1, and what happens to `lockset` when the hold stops a core that has it (Section 2.7)? Only a claim by both cores would need the answer.

## 12. References

Pages were read on 2026-12-22 unless an entry says otherwise. A date in an entry is the date of the source, and "undated" means that it shows none. "main" and "master" are the default branches on that day.

- [AROUM] fm1-custom-fw, undated, <https://github.com/aroum/fm1-custom-fw/blob/main/REVERSE_ENGINEERING.md>.
- [AUN] aun issue 538, 2026-12-13, <https://github.com/toyoshim-i/aun/issues/538>.
- [BASE-BATT] fm1-base, `plat_battery` and `plat_battery_charging`, at a40f9e8, read on 2026-12-27, <https://github.com/charlesvestal/fm1-base/blob/a40f9e8d9f907b8fb741e09f60bc1379c7a21ae1/device/plat_fm1.c>.
- [BASE-PLAT] fm1-base, comment of `plat_battery_charging`, at a40f9e8, read on 2026-12-27, <https://github.com/charlesvestal/fm1-base/blob/a40f9e8d9f907b8fb741e09f60bc1379c7a21ae1/include/plat.h>.
- [BASE-VOLTS] fm1-base, battery voltage, at a40f9e8, read on 2026-12-27, <https://github.com/charlesvestal/fm1-base/blob/a40f9e8d9f907b8fb741e09f60bc1379c7a21ae1/device/batt_volts.h>.
- [BASE-BLE] fm1-base, `docs/bt/BLE-HW-FACTS.md`, main, <https://github.com/charlesvestal/fm1-base>.
- [BSP] felucca-bsp, main at c72d40e, and `chip/fm1_flash.h`, `chip/fm1_cache_ram.h`, and `docs/ACCEL.md` at 5e54988, <https://github.com/hugelton/felucca-bsp>.
- [BSP-18] felucca-bsp, issue 18, opened 2026-10-30 and closed, read on 2026-12-27, <https://github.com/hugelton/felucca-bsp/issues/18>.
- [BSP-CPU] felucca-bsp, `docs/CPU.md`, main, <https://raw.githubusercontent.com/hugelton/felucca-bsp/main/docs/CPU.md>.
- [DOCK] fm1-dock, `probes/hwdsp.c`, undated, <https://raw.githubusercontent.com/joakimeriksson/fm1-dock/main/probes/hwdsp.c>.
- [DOCK-3] fm1-dock pull request 3, 2026-10-25, <https://github.com/joakimeriksson/fm1-dock/pull/3>.
- [DS11] JieLi, AC7911B datasheet V1.4, 2025-01-13, <https://gitee.com/Jieli-Tech/fw-AC79_AIoT_SDK/raw/release/AC79NN_SDK_V1.2.0/doc/datasheet/AC791N%E8%A7%84%E6%A0%BC%E4%B9%A6/datasheet/AC7911B_Datasheet_V1.4.pdf>.
- [ELIXIR-BATT] Elixir, at da9417e, read on 2026-12-27, <https://github.com/dmajka/elixir/blob/da9417eca9453e227a42b40f313aef5e5c097767/firmware/src/master.c>.
- [EMU] fm1-emu, master, <https://github.com/joakimeriksson/fm1-emu>.
- [EMU-COST] fm1-emu, comment of `op_cost8` in `crates/fm1-core/src/lib.rs`, at c782d1e, read on 2026-12-23, <https://github.com/joakimeriksson/fm1-emu>.
- [EMU-102] fm1-emu pull request 102, merged 2026-10-28, <https://github.com/joakimeriksson/fm1-emu/pull/102>.
- [EVENKEEL] Evenkeel, 2026-12-04, <https://github.com/BestChickCorea/evenkeel-fm1>.
- [EVENKEEL-BATT] Evenkeel, and the bolt in its `README.md`, at 0d94e78, read on 2026-12-27, <https://github.com/BestChickCorea/evenkeel-fm1/blob/0d94e7830dd6727c1de5042b1d83c391a13abce1/firmware/main.c>.
- [FELUCCA-BATT] Felucca, at b8e9fde, read on 2026-12-27, <https://github.com/hugelton/Felucca/blob/b8e9fde1197b7491d96a0f1cd992a5b0729f3ff4/firmware/src/ui_draw.c>.
- [FELUCCA-NOTE] Article by Felucca's author, undated, <https://note.com/kurogedelix/n/n225a8e2374cd?hl=en>.
- [FOMA] foma, undated, <https://github.com/konsumer/foma>.
- [H1] h1, main, <https://github.com/jakehandy/h1>.
- [HORTATOR] Hortator 0.25.0, 2026-10-27, <https://codeberg.org/armin/hortator>.
- [HORTATOR-BATT] Hortator, at 44c9ad4, read on 2026-12-27, <https://github.com/DeadActive/hortator/blob/44c9ad4aa57bebf63f412bd552e57143c30b4065/firmware/src/ui_draw.c>.
- [ISA] pi32v2-isa, main, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-PROBE] pi32v2-isa, exception and timing probe, 2026-11-15, <https://raw.githubusercontent.com/jvitkauskas/pi32v2-isa/main/hw/fm1-2026-11-15-excprobe/README.md>.
- [ISA-APP4] pi32v2-isa, `hw/fm1-2026-10-24-app4/README.md`, "Shared lock and finite ordering probes", at afcf24b, read on 2026-12-30, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-GAPS] pi32v2-isa, `docs/GAPS.md`, at 705af5e, read on 2026-12-23, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-PAIRS] pi32v2-isa, hardware run on an SMK-37, 2026-12-10, at 705af5e, read on 2026-12-23, <https://github.com/jvitkauskas/pi32v2-isa/blob/main/hw/smk37-2026-12-10-fp-pairs/README.md>.
- [ISA-LLVM] pi32v2-isa, `docs/LLVM.md`, "Instruction costs" and "Waits for a result", 2026-12-20, at 705af5e, read on 2026-12-23, <https://github.com/jvitkauskas/pi32v2-isa>.
- [JL-BENCH] JieLi, BenchMark, undated, read on 2026-12-23, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/BenchMark.html>.
- [JL-BOARD] JieLi, overview of the board, undated, read on 2026-12-23, <https://doc.zh-jieli.com/AC79/zh-cn/master/board_description/board_overview/index.html>.
- [JL-CPU] JieLi SDK V1.0.3, `include_lib/driver/cpu/wl82/asm/cpu.h`, third-party mirror, read on 2026-12-30, <https://raw.githubusercontent.com/jeffreywugz/fw-AC79_AIoT_SDK/release/AC79NN_SDK_V1.0.3/include_lib/driver/cpu/wl82/asm/cpu.h>.
- [JL-CACHE] JieLi SDK V1.2.0, `cache.h`, read on 2026-12-23, <https://gitee.com/Jieli-Tech/fw-AC79_AIoT_SDK/tree/release/AC79NN_SDK_V1.2.0>.
- [JL-CLOCK] JieLi, system clock, undated, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/system_clock.html>.
- [JL-DEBUG] JieLi SDK V1.2.0, `cpu_effic_init` in `cpu/wl82/debug.c`, read on 2026-12-23, <https://gitee.com/Jieli-Tech/fw-AC79_AIoT_SDK/blob/release/AC79NN_SDK_V1.2.0/cpu/wl82/debug.c>.
- [JL-FPU] JieLi, hardware floating point, undated, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/%E7%A1%AC%E4%BB%B6%E6%B5%AE%E7%82%B9.html>.
- [JL-SDTAP] JieLi, SDTAP, undated, <https://doc.zh-jieli.com/AC79/zh-cn/master/module_example/system/SDTAP.html>.
- [JL-WDT] JieLi, exceptions and watchdog, V1.1.0, <https://doc.zh-jieli.com/AC79/zh-cn/release_v1.1.0/module_example/system/exception.html>.
- [JLDOC] JieLi, AC79 overview, V1.0.3, <https://doc.zh-jieli.com/AC79/zh-cn/release_v1.0.3/getting_started/overview/index.html>.
- [JLSDK] JieLi SDK V1.0.3, third-party mirror, <https://raw.githubusercontent.com/jeffreywugz/fw-AC79_AIoT_SDK/release/AC79NN_SDK_V1.0.3/>.
- [LOOM-BATT] Loom, at 3442741, read on 2026-12-27, <https://github.com/Co-oscillator/Loom-FM-1/blob/3442741e86fd0e75b20339af80ee9fb589405140/firmware/src/ui_draw.c>.
- [LUNAR] Lunar Modulator, handoff notes, undated, <https://raw.githubusercontent.com/ip2k/lunar-modulator/main/HANDOFF.md>.
- [MAN] M-VAVE, FM-1 manual, undated, <https://m.media-amazon.com/images/I/A1WOydif9HL.pdf>.
- [MATRYOSHKA] matryoshka, `docs/measurements/2026-11-16-fpu.md`, 2026-11-16, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MATRYOSHKA-EMU] matryoshka, "The timing model" in `docs/EMULATOR.md`, and `tools/emu/timing.txt`, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MBOOT] M-Bootloader specification, 2026-12-21, <https://raw.githubusercontent.com/jvitkauskas/m-bootloader/main/docs/SPEC.md>.
- [OPEN] M-VAVE, FM1 Open SDK, main, <https://github.com/m-vave/fm1_open>.
- [RAVEL-BATT] Ravel, at 62626d9, read on 2026-12-27, <https://github.com/De-Pattern/Ravel_FM1/blob/62626d9dcf279014827601eaf54f19a744738cf7/firmware/fm1/src/plat_fm1.c>.
- [RUST-BATT] fm1-rust, "Battery and charging", at 75345c6, read on 2026-12-27, <https://github.com/fm1-rust/fm1-rust/blob/75345c6dc8616fd2a6e00dc426d9a11ee349c64d/fm1/README.md>.
- [RUST-BSP] fm1-rust, `fm1/README.md`, main at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [ST7789V] Sitronix, "ST7789V", data sheet, version 1.6, September 2017, read on 2026-12-24, <https://www.crystalfontz.com/controllers/uploaded/ST7789V_SPEC_V1.6.pdf>.
- [RUST-DMA] fm1-rust, USB DMA notes, main, <https://raw.githubusercontent.com/fm1-rust/fm1-rust/main/docs/usb-dma/README.md>.
- [SKIFF] Skiff releases, note for 2.7.1, 2026-11, <https://github.com/illuminus5/skiff/releases>.
- [SKIFF-CLOCK] Skiff, `firmware/hal/fm1_clk320.h`, at 8df2d05, read on 2026-12-27, <https://github.com/illuminus5/skiff>.
- [SKIFF-BATT] Skiff, at 8df2d05, read on 2026-12-27, <https://github.com/illuminus5/skiff/blob/8df2d05dd7ded400a22a272ad514db3619814a8b/firmware/src/ui_draw.c>.
- [SLOOP-BATT] Sloop, at bac9c05, read on 2026-12-27, <https://github.com/isod89/sloop-fm1/blob/bac9c05ea7627449405aa10e48da21d75b6c8c56/firmware/src/ui_draw.c>.
- [TONA] fm1-tona, `hwdsp.rs`, 2026-12-21, <https://raw.githubusercontent.com/domenukk/fm1-tona/main/crates/tona-core/src/hwdsp.rs>.
- [UNBRICKER] M-Unbricker, main, <https://github.com/jvitkauskas/m-unbricker>.
- [X0X-BATT] X0X, at ce13c53, read on 2026-12-27, <https://github.com/charlesvestal/fm1-x0x/blob/ce13c53c5c6d0effcdc4b87c4f4c41eed73d713b/firmware/src/app/plat_fm1.c>.

The community wiki at <https://fm1-dev.github.io/wiki/> is dated 2026. Its source is <https://github.com/fm1-dev/wiki>. These tags name its pages:

- [WIKI-AUDIO] Audio Output.
- [WIKI-BOOT] Boot Chain and Bootloaders.
- [WIKI-CTRL] Controls.
- [WIKI-DISP] Display, and Pinout.
- [WIKI-FLASH] Flash Storage.
- [WIKI-HW] Hardware Overview.
- [WIKI-MEM] Memory Map.
- [WIKI-PERF] Performance.
- [WIKI-PWR] Clocks and Power.
- [WIKI-REC] Recovery.
- [WIKI-TEAR] Teardown.
- [WIKI-USB] MIDI and USB.
