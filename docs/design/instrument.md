# The Instrument on the Device

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2027-01-01 |
| Applies to | The crates `vave-app` and `vave-panel`, and the display, the panel, and the main loop of `vave-firmware` |

## Abstract

The firmware images `vave-firmware` and `vave-firmware-test` run the interface and the demo song on the display, the keys, the knobs, and the lights of the FM-1. This document specifies how the portable crate `vave-app` and the hardware code divide this work, how the display starts, how one interrupt serves the panel, USB, and the recovery core, what the main loop does, and which checks run in the emulator.

## 1. Introduction

The owner decided that a unit with an audible build can be unplugged and played (OD-136). Everything else in this document is a proposal.

The sounds are the four tracks and the mixer of `vave-engine`, which `vave-demo` connects with the interface (Section 4.1 of `docs/design/interface-code.md`). Both cores render them (Section 6.1). In `vave-firmware`, the song is lost when the unit is switched off, because this image stores nothing. `vave-firmware-store` is the release build that saves projects (Section 7.1.5 of `docs/design/flash-storage.md`).

## 2. Terminology

- glue, service interrupt: As in Section 2 of `docs/design/recovery-core.md`.
- test build, audible build, release build: As in Section 3 of `docs/design/device-access.md`.
- dependency hash: As in Section 9.1 of `docs/design/device-access.md`.
- panel: The keys, buttons, knobs, and lights, and the potentiometer MASTER.
- step: As in Section 2 of `docs/design/interface-code.md`.
- start-up: The commands that set the display up after its reset.

## 3. The Crate `vave-app`

`App` holds the song, the interface, the picture, and the sounds. It is portable, and the firmware calls it only from the main loop:

| Call | What it does |
| --- | --- |
| `render` | Fills the next block of 256 frames, with the `Cores` that the caller passes (Section 6.1) |
| `set_stereo` | Chooses between the left and the right channel, and half their sum in both, which is the choice at the start (Section 6). Of the images, only `vave-prototype` calls it. |
| `set_headphones` | Takes the raw state of the switch in the headphone jack, once a millisecond, and chooses the output by it (Section 6) |
| `give_way` | Counts a late block and takes a voice away, first the second one of the sampler and then those of the pads (Section 4.2.10 of `docs/design/engine.md`). No voice of the pads comes back before the next start. |
| `take_refusal`, `has_whole_demo` | Tell whether an instrument has refused a setting, and whether the demo song fits and has all of its sounds and breaks. The builds that write to the log of the emulator ask for it. The load report tells it for every build (Section 3.1). |
| `set_battery` | Takes the battery count and whether a USB host has a connection, once a millisecond before `advance`. The interface shows them (Section 3.5 of `docs/design/interface-code.md`). |
| `offer_projects`, `choose_project`, `serve_projects` | Give the interface the list of projects, with the demo song as the first one or with those that are saved, and do what it asks for. `render` first fades the output out over a block. `serve_projects` acts only after four silent blocks, so that an output which repeats its two buffers during a write is silent. `vave-prototype` calls the first and the last one, `vave-firmware-store` the second and the last one, and the other builds none, because they cannot save. During a write, the caller passes what the panel tells to a `Pause`, which also draws. `App` does not count the block after such a pause as late. |
| `due_request`, `refuse_request`, `show_missing_storage` | Return the request that `serve_projects` would carry out now, end it as failed, and show the red sign of a failure at the start |
| `take` | Obeys an `Input`, which `Input::from_packet` reads from the packets of the panel |
| `advance` | Lets the time pass, once a millisecond |
| `lights` | Tells which lights are on and which ones pulse, one bit for each key and button, or that the whole panel is dark, which it is during the measurement of Section 3.2. None of them pulses yet, because the interface shows its slow pulse by switching the light on and off. |
| `draw_next` | Prepares the next part of a waveform, or draws the next step of a picture when it is due, and passes on each region that changed. The next picture is due 40 ms after the start of the last one, or once the water has been drawn if that takes longer. When both are due, they take turns, so a knob that turns all the time does not stop the pictures. On a page of an EQ, the steps after the start of a transfer compute the spectrum (Section 3.10 of `docs/design/interface-code.md`). In the 40 ms, it moves the water of the overview until all of it is new. The load report counts these steps like those of a picture, and does not count the water as a picture. |
| `note_block`, `take_load` | Collect and return the figures of the load report (Section 4.1 of `docs/design/clock-and-status.md`). `note_block` exists only with the feature `load-report`. |
| `note_start` | Takes the fourth value of the report (Section 3.1) |
| `play_demo` | Starts a scene as its key does, for the test command `17`. In the test build, the second call starts the measurement of Section 3.2. |

The crate exists so that most changes stay out of the dependency hash. The hash covers `main.rs`, but no safe crate of the workspace except `vave-recovery`, `vave-panel`, and the files `lib.rs`, `lights.rs`, and `limit.rs` of `vave-app`. The service interrupt uses `lights.rs` (Section 5.1). `lib.rs` is covered because it decides which functions the firmware calls. The interface can let a light pulse without a new bootstrap session, because `App::lights` is not covered. Of the crates with sounds and screens, `main.rs` names only `vave-app`, so other sounds and screens need no new bootstrap session, as long as `lib.rs` stays the same. The list of the functions that run from RAM is not covered either (OD-198). Section 3.5 of `docs/design/device-toolchain.md` gives its limits.

`App::new` gives the sampler the seven recordings in `assets/breaks/breaks.bin`. The release build holds the file behind its code (Section 5 of `docs/design/device-toolchain.md`), and the sampler reads it from the flash without a copy in RAM. Two images do without its 180,096 bytes, and compute the breaks of Section 4.1 of `docs/design/interface-code.md` into RAM instead:

- The test build, because of the feature `measurement`. It plays no sound that anybody hears.
- `vave-prototype`, which calls `App::with_computed_breaks`.

The set-up takes longer than a block, so the firmware creates the `App` before it starts the audio output.

The memory of an `App` lies in a `Storage`, which the firmware keeps in a static, because the main stack of 16 KiB could not hold it. Apart from the session and the four tracks, the parts of a `Storage` have no value at the start, so they take no space in the flash image (Section 3.1).

`App::new` sets the parts up one after another, each in a function of its own, so that no two temporary copies are on the stack at once. The session, which holds the song, and a track are too large for the stack. As constants, their start values would take room in the flash. Their memory therefore starts as zeros in the firmware, `vave-prototype`, and `vave-drawing-cost`, and `Session::start_anew` and `Track::start_anew` make them new where they lie. The rules for this are:

- `zeros.rs` of `vave-firmware` gives `Storage::with` constants of zeros. The compiler evaluates them and refuses a type that zeros do not fit. A session therefore holds an `Option` in place of an empty list of recordings, because a reference is never zero.
- The start-up code writes the zeros before anything else runs.
- `App::new` takes each part out of its cell, makes it new, and only then uses it. Neither an interrupt nor CPU1 has a reference to it before.
- `start_anew` names every field, so a new field that it forgets does not compile. Tests compare a used session and used tracks after the call with new ones.

### 3.1. Other Contents

A version of the crate can measure instead of running the interface, without a new bootstrap session. The hashed files leave these choices to it, and Section 3.2 uses them:

- Memory: `vave-app` defines the type `Storage`. All statics of the image together have 476 KiB. A static whose start value is not all zero is stored in the image as a whole, zeros included, and counts for the part from `0x01C40000` on, which has 220 KiB. Large values therefore start uninitialized in a `StaticCell` and are set up at run time. A value that the compiler does not build in place is first built on the stack or copied from a constant in flash. `just check-device-stack-depth` finds the first kind and `just device-size` the second.
- Other uses of this memory: the measurement of Section 3.2 takes the tracks, the mixer, and the memory of the delay and the reverb from the instrument, which it replaces for good, and it plays the songs with the sequencer of the session, which loses its project. The code in RAM takes up to 92 KiB of both figures (Section 3.5 of `docs/design/device-toolchain.md`).
- Values: the status message carries the blocks since the start and four numbers of 28 bits that `vave-app` chooses. `vave-app` also fills the numbers of the blocks and both times, so a measurement can use them for its results.
- Time: `App::new` takes a function that returns the ticks of the 24 MHz crystal. With the feature `load-report`, the first two values are times in these ticks: the longest input, and the longest call of `draw_next` with its transfer to the display, each since the last answer. Without it, both are 0 and nothing reads the clock. Bits 0 to 7 of the third value tell what has gone wrong since the start: bit 0 means that the demo song is not whole, bit 1 that an instrument has refused a setting, and bit 2 that CPU1 does not render, so both synthesizers and the reverb are silent (Section 6.1). Bit 2 is also set after a start that carries out a step of the test of CPU1. The checks of the instrument in the emulator accept only 0. The fourth value says why the last run stopped itself (Section 10 of `docs/design/recovery-core.md`). If it did not, the value is below 2^26. It is then the lower 26 bits of the setting of the counters of stalls that the last reset has left in a test build (Section 5.9 of `docs/design/benchmark.md`), and 0 in every other build. During a measurement, all four values are those of Section 3.2.

### 3.2. Measurement of the Real Engine

The second test command `17` since the start replaces the instrument with a measurement, until the next reset. `vave-app` then plays silence, takes no input, and leaves the whole panel dark, also PLAY and the test lights of Section 5.1. It draws only for the cases beside a transfer in step 6. The recovery core, USB, and the status message go on as before. Nothing writes to the flash.

Only the test build holds the measurement. The feature `recovery-test` of `vave-firmware` turns on the feature `measurement` of `vave-app`, which turns on `load-report`, and without which the crate has no dependency on `vave-kernels`. The image names only the features of `vave-firmware`, so `check-build-record` refuses a build in which another crate of the workspace has a feature, apart from these two, `load-report` in `vave-firmware-load`, and those of `vave-hal` in the builds that use its driver (Section 5.1 of `docs/design/flash-gate.md`). `just device-size` prints the flash and the static RAM of both builds, and Section 5 of `docs/design/device-toolchain.md` gives the limit for the flash. The memory is lent once, so only one `App` of a program can measure.

`SongPlayer` of `vave-kernels` plays the songs `song-busy`, `song-load`, `song-drums`, and `song-slowest` (Section 5.6 of `docs/design/benchmark.md`), one block of 128 frames in each call of `advance`. `Probes` of the same crate runs small cases, of which none uses the engine, so their times stay comparable when the engine changes. The audio output and the messages get their turn between two steps. A round consists of these steps:

1. All 8 blocks of each song, with the time of each of the four tracks and of the four stages of the mixer, which are the reverb, the sum, the delay, and the master.
2. The busy song again: the block 0 without a time, the block 1 after the rest of the main loop, and the block 2 directly after it.
3. One block of the busy song in which each stage runs three times in a row. The code of a stage whose loop fits into the cache is then there from the second run on.
4. A loop of known length, 32 times. Some runs meet no interrupt, so its smallest and its mean time show what the interrupts take.
5. The 180 cases of the next table, one after another. The mean and the smallest time of each are kept.
6. Five of these cases again, each directly after a region of a picture went to the display, while the transfer reads the RAM. Without a working display, they are left out and their values are 0.
7. Two more songs whose tracks are the usual ones with fewer parts. Each track runs three times in a row. The differences between the tracks show what the inserts, the modulation, and the notes cost.

| Group | Cases | What it shows |
| --- | --- | --- |
| Code | Straight code of 4 and 8 KiB after 32 KiB of other code, and 4 to 40 KiB again after itself | The size of the cache |
| Jumps | The first 64 bytes to 512 bytes of 8 functions of 1 KiB, and then the starts of 1 to 10 functions with a distance of 4 KiB and of 16 to 40 with a distance of 1 KiB | The cost of a missing line alone and after the one before it, the ways, and the sets |
| Table | Constants of 4 KiB after 32 KiB of others, 8 to 36 KiB again in order and in no order, 32 reads with a distance of 8 to 128 bytes, 4 to 9 reads with a distance of 4 KiB, and code and constants in turn | The same for constants, the length of a line, and whether both share a cache |
| Operations | 14 loops with one kind of instruction each | The cost of the instructions when their code is in the cache |
| RAM | Reads and writes of 8 to 64 bits, a read after a write, a chain of reads, and a copy | The cost of the RAM |
| Sound | The limiter, an oscillator, and a filter for 128 frames, first and again, and `exp2` | The same for code of `vave-dsp` |
| Shifted | A branch without `black_box`, and the 15 loops of operations at another place in the flash | Whether the place of a loop matters |
| Mixed | 17 loops with loads, stores, products, and sums beside each other, for 32, 16, and 64 bits and `f32`, each at two places | The cost of pairs of instructions and of chains |
| Misses | The starts of 8 functions, whole functions, and 4 KiB of constants, from the last to the first. Constants with a distance of 256 bytes in both directions, and from the word 8 or 15 of a line on. All 4 KiB of the constants with a distance of 16 and 4 bytes. Each case comes after other code or constants. | Whether a miss alone costs more than one in order, and whether the place in the line matters |
| Limits | 25 to 33 KiB of code or constants, 20 to 28 KiB of both in turn, and the limiter four times in a row | Which sizes still fit into the cache |

The groups from `Code` to `Sound` start with the loop, whose mean shows what the interrupts take then. The other four groups hold no such loop. A case runs once before its time is taken. The cases with other code or other constants before them run that instead. The functions of 1 KiB are exactly this long on the device and lie one after another. The two places of a loop differ in their distance from a multiple of 4 bytes. This depends on the lengths of the functions, which only the disassembly shows, and it was checked there for the build of 2026-12-27. The compiler writes the loop `FloatSum` in 46 bytes at one place and in 36 at the other, so its two times also differ by that.

The interrupts of the panel take turns after 10 us and after 190 us (Section 5.2). The smallest time of a case that is shorter than 190 us less the interrupt that reads the rows is therefore one without any. That is exact to one tick, which is 13 cycles.

The code of the cases has 40 KiB and the constants have 36 KiB. No case makes traffic on the USB port, because only the host can do this.

The rounds end after 400, which takes about 4 minutes by the model of the chip (calculated from rounds of 0.55 s), and the values then stay as they are. The command `keep-alive` of `vave-unit` asks for a status too and so takes a report each time. A collection without gaps therefore starts after it has ended. Each status message holds one of 109 reports with five values, and each answer gives the next one:

| Number of the status message | Content |
| --- | --- |
| First value | The number of the report in the lower 8 bits, and the finished rounds above them |
| Second to fourth value | The first three values of the report |
| Blocks since the start | The fourth one |
| Mean and slowest time of a block | The upper and the lower 14 bits of the fifth one |

The values of all reports in a row are these:

| Values | First of three | Second | Third |
| --- | --- | --- | --- |
| 0 to 131: 11 parts of each song, which are the share of CPU0, that of CPU1, both together, and the 8 stages | Mean of all blocks | Mean of the slowest block of the song | Largest single time |
| 132 to 134: the loop | Mean | Smallest | Largest |
| 135 to 158: the 8 stages in a row | Mean of the first run | Mean of the second one | Mean of the third one |
| 159 to 161: two blocks | Mean of the block after the main loop | Mean of the block directly after it | 0 |
| 162 to 341: the cases in their order | Mean | - | - |
| 342 to 346: the cases beside a transfer | Mean | - | - |
| 347 to 362: each track of the two songs with fewer parts | Mean of the first run, and mean of the third one | - | - |
| 363 to 542: the cases in their order | Smallest | - | - |

Mean times and the smallest ones are in sixteenths of a tick of the 24 MHz crystal, and the largest ones in ticks.

One core renders both shares, one after the other. The figures therefore leave out that both cores share the bus and the flash, what the exchange between them takes, and that each core has only its own share in its cache. They include the interrupts, which run only on CPU0 later.

`just check-device-song-times` runs this in the emulator and compares the numbers of instructions with those of `just device-cost`. They differ by at most 2% without the interrupts, and the check allows 3%. `just song-times FILE` prints the table for answers of the unit, and `just song-times-model FILE` compares them, with every case, with a model of the caches. Both need the source of the image that gave the answers, because the list of the cases comes from there. Section 2.5 of `docs/research/hardware.md` holds the results of four images.

Two other measurements of the test build use the same five places of the status message:

| Measurement | Start | Reports | Values in their order |
| --- | --- | --- | --- |
| Both cores | Step 8 of the test of CPU1 (Section 5.9 of `docs/design/benchmark.md`) | 44 | For each song, three values as above for the block on one core, the block on both, the share of CPU0, that of CPU1, and the mixer. For each of four kinds of work of CPU1 and four of CPU0, the mean time of a run on CPU0 and the runs of CPU1 meanwhile, both in units of 1/256. The four times without CPU1. The blocks that differ from those of one core. For each song with the tracks where the firmware has them, first with the reverb on CPU0 and then on CPU1, three values as above for the block, the tracks of CPU0, those of CPU1, the reverb, and the wait of CPU0. |
| Instructions | The test command `1E` | 7 | The smallest ticks of 9 cases. The wrong results. For the scan of the panel, the USB poll, the core, and the blanking of the lights, the mean and the largest time in an interrupt. The control register of the counters of stalls before and meanwhile. The four counters for three kinds of work. |

`just core-times FILE` and `just instruction-times FILE` print them as tables. `just check-device-core-times` lets `vave-unit` collect both from the test build in the emulator and prints the same tables. It fails if a report is missing or a result is wrong. Its times are numbers of instructions. The test build runs only one measurement of songs in a start.

The functions of the engine that cause the most cache misses run from RAM, and the rest runs from the flash (Section 3.5 of `docs/design/device-toolchain.md`).

The recovery core reads every message itself in the service interrupt, before the main loop sees it. The main loop takes at most 64 packets in a pass, so a host that never stops sending does not keep it from the audio.

## 4. The Display

### 4.1. Start-Up

The driver of `fm1` resets the display and sends six commands. It leaves the supplies, the porches, the gate voltages, and the gamma curves at the values that the controller has after a reset. felucca-bsp reports that units with a newer panel then show wrong colours or nothing [BSP-INIT]. This project has not seen this on its unit (Section 11 of `docs/research/hardware.md`).

`panel_setup.rs` therefore sends the start-up of felucca-bsp after `DisplayPort::init` and before the first picture. The table is `START_UP` in `crates/vave-panel`. It has the same bytes, order, and waits as `FM1_LCD_INIT` in `boards/fm1/fm1_lcd_init.h` at c29b169. The list goes out whether or not the display would work without it.

The table starts with another reset, so the display is reset twice. `init` waits for 370 ms and the table for another 370 ms. The display is therefore ready about 740 ms after the service interrupt starts (calculated), and then the instrument is set up.

In the emulator at 240 MHz, the main loop answers its first message 1,140 ms after a reset. The chip needs more cycles for the same instructions, and the time on the unit is not measured. The recovery core gives a start 5 s (Section 5.3 of `docs/design/recovery-core.md`).

The commands `FA`, `FC`, and `FE` program the permanent memory of the controller [ST7789V]. The table holds none of them, and `Steps` ends before one. The data sheet asks for an external supply of 7.5 V for the programming, which no source shows on the FM-1.

The table sends `A6 A1` with the command `D0`, which sets the supplies of the panel. The firmware keeps this published value, because felucca-bsp gives it for the newer panel, which this unit probably has (Section 6 of `docs/research/hardware.md`). No source that was found says what `A6` does or whether it is safe (question 5 in Section 9).

| Source | What it says |
| --- | --- |
| [ST7789V] | `A1` selects 6.8 V, -4.8 V, and 2.3 V |
| Data sheets of the ST7789V, ST7789VW, and ST7789V2 | The first byte is `A4`, as in most published lists, with fixed bits that have no stated meaning |
| [ST7789P3] | The first byte has a field for the start-up current of the charge pump, with `4` for normal and `7` for high power. `6` is not listed. |
| [TUYA] | The drivers of TuyaOpen for the ST7789 also send `A6 A1` |

`fm1` switches the display on after the first region that it has sent, and not after the first whole picture. The rest of the display can show old contents for the time of the first picture.

### 4.2. Registers

`panel_setup.rs` sends each byte through SPI1 and waits for its end. It writes `0x11D00`, `0x11D08`, and `0x50080`, which `DisplayPort::init` has set up. The driver of `fm1` writes the other two for a transfer from RAM, and the runner reads them to see what the display gets:

| Register | Change | Source |
| --- | --- | --- |
| `0x11D00` | Bit 14 acknowledges the end of a transfer. Clearing bit 0 switches SPI1 off after a timeout. | [BSP-SPI], [HAL-SPI] |
| `0x11D08` | The byte to send | [BSP-SPI], [HAL-SPI] |
| `0x11D0C` | The address of a transfer from RAM | [HAL-SPI] |
| `0x11D10` | The number of bytes, whose write starts the transfer | [HAL-SPI] |
| `0x50080` | Bit 7 selects the display, and bit 8 tells data from commands | [BSP-SPI], [HAL-GPIO] |

The clock stays at the value of `fm1`, the peripheral clock divided by 5. At 320 MHz this is about 10.7 MHz, so a whole picture needs at least 86 ms (calculated).

### 4.3. Failures

A byte that takes longer than 50 ms ends the start-up, and the driver of `fm1` has the same limit for a transfer. The firmware then runs without the display until the next reset. Nothing else runs in the main loop during that wait, so a display that stops during a song makes one block late, and the song has a gap of at most about 40 ms (calculated). The keys and the sound still work, and the status message says that the display is lost.

## 5. The Service Interrupt

TIMER2 is the only periodic interrupt. It gives each column of the panel a slot of 200 us, with two interrupts in it. After every fifth column it also polls USB, calls the recovery core, and sends answers, as Section 5.2 of `docs/design/recovery-core.md` specifies. The interval of the core is therefore 1 ms. A sweep over all 11 columns takes 2.2 ms.

`fm1` recommends 10,000 scans a second. The firmware makes 5,000, because each one takes time from the audio.

`scanner.rs` puts each press, release, and turn into a queue of 64 packets. No release is lost, because a lost one would leave a key held for good. When the queue is full, a release waits for room, and so does the last position of MASTER, but a new press or turn is lost. A press is also lost while a release waits, because it could overtake that release.

The scanner also stores the battery count, which it reads ten times a second, and it counts the milliseconds of TIMER4. The interrupt also stores whether a USB host has a connection, for `set_battery`. The main loop stores two words for the lights that are on and two for those that pulse, and whether the panel shows any light at all. Until it does so for the first time, the panel is dark. PLAY is green when it is on and red when it is off. When it pulses, it changes between green and dark.

The packets hold only numbers, in the order of the controls in `fm1`. `vave-app` gives them their meaning, so a changed meaning does not change the dependency hash.

### 5.1. Brightness of the Lights

The panel lights the LEDs of one column at a time, so a light that is on gets at most 1/11 of the time. The interrupt makes a light dimmer by leaving it dark in some sweeps. It changes what it shows only between two sweeps, so every column gets the same share. The scan rate and the reading of the keys stay the same.

`lights.rs` of `vave-app` holds the brightness of a pulse and spreads the lit sweeps. A pulse lasts 2,048 ms and moves between 1/4 and full brightness. It follows a raised cosine of the lightness L* of the CIE, so it looks even to the eye. The brightness changes at most every 32 ms.

A sweep takes 2.2 ms, so 455 sweeps fit into a second. A pattern of n sweeps then repeats 455 / n times a second (calculated):

| Brightness | The pattern repeats at |
| --- | --- |
| 1/4, the lowest one of a pulse | 114 Hz |
| Fractions with the denominators 5, 6, and 7 | 91, 76, and 65 Hz |

A pulse uses only the 15 fractions from 1/4 to 1 whose denominator is at most 7, so no part of a steady pattern is slower than 65 Hz. Its largest steps are from 6/7 to 1, which is 5.8 of the 100 units of L*, and from 1/3 to 2/5, which is 5.1 (calculated).

The alternative was a pattern of 4 sweeps with 1 to 4 lit ones, and a mixture of neighbouring patterns for the levels between them. It has finer steps, but the mixture adds slow changes. At a level of 21/64 it changes the brightness by 41% of its mean, up and down, at 36 Hz, and at 19/64 by 30% at 21 Hz (calculated). The eye sees changes at these rates.

While the panel shows lights, the test build adds some for a comparison on five buttons. GLO, which the interface lets pulse on every screen, has the look of the comparison too. Where it switches SEL on, for example in the choice of an engine, SEL is solid and does not blink. ENV, FX, and LFO have the look of the comparison also where the interface switches them on:

| Button | Light |
| --- | --- |
| FX | Pulses |
| SEL | Blinks slowly, on for 1.6 s of every 2 s |
| ENV | Steady at 1/7, which is dimmer than any pulse and repeats at 65 Hz |
| LFO | Steady at 1/4, 114 Hz |
| GLO | Steady at 2/7, 65 Hz |

The interrupt keeps two finished states of the LEDs, one with the pulsing lights dark and one with them lit, and picks one of them for each sweep. It builds both again only when the main loop has changed the lights, and never in the scan that ends a sweep, because that scan takes longest.

What the dimming alone costs is not counted. It is part of the cost of the slot in Section 5.2.

### 5.2. The Slot of a Column

The rows of the matrix carry both the lights and the contacts, so the lights have to be off while the contacts are read. After that the rows need time to settle, for which `fm1` waits 10 us [BSP-PANEL]. The scan of `fm1` waits inside the interrupt, which costs 3,200 cycles in each slot. The firmware keeps the time and leaves the interrupt in between:

| Interrupt | What it does | Next alarm |
| --- | --- | --- |
| Blank | Switches the lights off | After 10 us, or 240 ticks of 24 MHz |
| Read | Reads the rows, selects the next column, and lights it. Then it does the work at the end of a sweep, or the poll of every fifth slot. | After 190 us |

The alarm is set before the work, so a long poll moves no slot. It is set after the lights are off, so the rows get at least 10 us. No code waits for the timer, so a timer that stops cannot hold the interrupt.

The model of the cache (Section 2.5.9 of `docs/research/hardware.md`) gives this cost for all work of the interrupts, with USB and the recovery core, in the slowest blocks of the four songs. All values in the table are of the model and not measured. The loop of the measurement keeps the lines of the interrupts in the cache, so its share is smaller in a build whose songs push them out. With the scan of `fm1`, the unit took 16.4% beside the loop, and the model gives 16.5%.

| Build | Cycles in a slot of 64,000, model | Share of a core in a song, model | Beside the loop, model |
| --- | --- | --- | --- |
| Scan of `fm1` with its wait, engine in flash | 13,100 to 13,400 | 20.9 to 21.2% | 16.5% |
| Present scan, engine in RAM | 2,490 to 2,790 | 3.9 to 4.3% | 4.2% |

The model counts an access to a port like one to the RAM, and the figures of felucca-bsp are longer. The 240 reads and writes of a sweep take 17.8 us by those figures, or 0.81% of a core. The share beside the loop on the unit was expected to be up to about 5.0% (calculated), and it was 3.8% (Section 2.5.11 of `docs/research/hardware.md`).

A later change can switch some rows of a column off earlier, to dim single lights within the slot. It would set further alarms between Read and Blank, and leave the two interrupts as they are.

Two shift registers of the type 74HC595 select the column. The word of a column is the word before it, moved by one place, except in the columns 0 and 2. One clock is therefore enough for 9 of 11 columns. The columns 0 and 2 get all 16 bits, so a bit that is lost is made good within a sweep. felucca-bsp does the same on the FM-1 [BSP-INPUT]. The data line is written for the first bit of a column, because it may hold anything, and then only where the level changes.

The data sheets give these limits over the full range of temperature, in ns. Neither gives a value at 3.3 V, and the supply of the registers on the board is not known:

| Time | 2.0 V | 4.5 V |
| --- | --- | --- |
| Shortest pulse of either clock | 110 | 22 |
| Data before the clock, at least | 125 | 25 |
| Shift clock before the latch, at least | 110 | 22 |
| Latch until the outputs change, at most | 265 | 53 |

Each value is the longer one of [SN74HC595] and [74HC595]. Confidence is Medium, because one of the two was read in a copy.

The maker of felucca-bsp reports that edges from writes alone were too short on the board and selected the neighbouring column [BSP-INPUT]. Each edge is therefore a read and a write of the port, as in `fm1`. The code takes no lock for each edge, because only this interrupt changes the two ports. After each edge, it reads the port and writes the same value once more, which keeps the level.

felucca-bsp also takes no lock, and reports 3,125 ns for 14 of 16 bits, which is about 223 ns for a bit of three edges, or 74 ns for one read and write (calculated). A level of this firmware lasts for two of them:

| Time | Length, calculated | Needed at 2.0 V |
| --- | --- | --- |
| Clock high, clock low, and latch high | 149 ns | 110 ns |
| Data before the clock | 149 ns | 125 ns |
| Clock before the latch | 149 ns | 110 ns |

A sweep has 120 edges: 16 of the data, 82 of the clock, and 22 of the latch. The second read and write of each edge takes 8.9 us in a sweep of 2.2 ms, or 0.40% of a core. The data edges that are left out save 1.9 us, so 0.32% is left (calculated). The model without misses gives 3.2 to 3.6% for all interrupts in the slowest blocks. The lengths rest on the figures of another project and on no measurement on the unit (question 7 in Section 9).

`matrix.rs` of `vave-panel` holds what needs no hardware: the words, the positions, the filter of the contacts, and the decoder of the knobs. They follow `fm1`. A press counts after two closed sweeps and a release after eight open ones. `panel_lines.rs` holds the registers. The firmware lets `fm1` set up the pins and the converter, and keeps its `Controls` without calling its scan. `Changes::switches` gives the buttons before the keys, so a key that goes down in the same sweep as a button already has the meaning that the button gives it.

`panel_lines.rs` uses these registers:

| Register | Bits | Use | Source |
| --- | --- | --- | --- |
| `0x50000` | 1, 3, 4 | Latch, clock, and data of the shift registers | [BSP-PANEL], [BSP-INPUT] |
| `0x50000` | 9, 10 | Lights of the rows 1 and 2 | [BSP-PANEL], [BSP-INPUT] |
| `0x501C0` | 6, 9 | Lights of the rows 3 and 4 | [BSP-PANEL], [BSP-INPUT] |
| `0x50004` | 0, 5 to 8 | Contacts of the rows 0 and 1 to 4, low when closed | [BSP-PANEL] |
| `0x50044` | 7 | Contact of the row 5, low when closed | [BSP-PANEL] |
| `0x13100` | 0 to 2 | Divider of the clock of the converter: 6 for MASTER, 7 for the battery | [BSP-PANEL] |
| `0x13100` | 3 | Always 1. No source says what it does (question 8 in Section 9). | [BSP-PANEL] |
| `0x13100` | 4, 6, 7 | Switches the converter on, starts a conversion, and tells that it has ended | [BSP-PANEL] |
| `0x13100` | 8 to 11 | Channel: 4 for MASTER, 3 for the battery | [BSP-PANEL] |
| `0x13100` | 12 to 15 | Delay before the conversion: 15 for MASTER, 2 for the battery | [BSP-PANEL] |
| `0x13104` | 0 to 9 | Result | [BSP-PANEL] |

`fm1` also clears bit 14 of `0x11900` before each conversion. This firmware leaves the check out. `Controls::new` clears the bit at the start, and no code of the image sets it: the emulator rejects every other write to this register (Section 5.2 of `docs/design/clock-and-status.md`).

In a trial in the emulator, both scans gave the same result. Each of the 41 keys and buttons was pressed three times for 4.5 to 20 ms, with and without a song, and every press and release arrived once. Each knob turned by 30 clicks in both directions at 125 clicks a second, and no step was lost. A contact that closes for less than two sweeps, or 4.4 ms, can be missed by both.

A click of a knob has four states, and each needs a sweep, so a knob can turn by about 113 clicks a second without a jump over a state (calculated from 455 sweeps a second). The decoder makes good a jump over one state, as that of `fm1` does. Neither limit has changed.

### 5.3. Lights and Sound After a Hang

The interrupt lights one column at a time, so an image that stops leaves the lights of one column on, one to three of them (emulator). They then get their full current until the watchdog resets the unit after up to 8 s, which is about 11 times their usual mean. The audio output would also go on, because its DMA needs no processor and repeats the last two blocks. What stops the image for good therefore clears the four light bits and then the run bit of the output, which is bit 11 of `0x12E00`:

| What stops | Who clears the lights and stops the output |
| --- | --- |
| A panic, and each stop with masked interrupts | `stop::halt_masked` |
| An exception | `vave_exception_entry`, with three registers and no stack |
| TIMER2, or the interrupt never comes for another reason | The main loop. If the millisecond of the interrupt has not moved for 100 ms, it calls `halt_masked`. |
| The main loop alone, in a loop | Nobody. The interrupt goes on, so the lights stay dimmed, but the output repeats its last two blocks for up to about 10 s, until the reset. |
| The interrupt itself, in a loop | Nobody. The lights of one column stay on until the reset. |

The check in the main loop takes nothing from the recovery core. Only the interrupt feeds the watchdog and answers the host, so without it the unit was already on its way to the reset. The core cannot make the check, because it runs in the same interrupt. `fm1` clears the same run bit when its stream ends [BSP-AUDIO], and so does the recovery core on the way into download mode, which has worked on this unit (Section 8 of `docs/design/recovery-core.md`).

The stop should not click more loudly than the repeated blocks:

- The output falls once, from the last sample to rest, so this step is at most a quarter of full scale. The two blocks hold the same samples, and they also jump about 86 times a second, where the second one ends and the first one begins (calculated).
- The data sheet of the CS4344 says that its outputs discharge gradually when its master clock stops [CS4344]. Whether the run bit stops this clock is not known, and nobody has heard the stop on the unit.

`just check-device-recovery` checks that the output stands still from 20 ms after a panic, a masked stop, and an exception until the reset. The last one also runs in the release build during a scene.

In the emulator, no row had a light 20 ms after a panic, a masked stop, or an exception, or 170 ms after TIMER2 was stopped. The watchdog then reset the image.

### 5.4. Refused Code in RAM

If the processor may not run the code in RAM (Section 3.5 of `docs/design/device-toolchain.md`), the firmware goes on without the instrument. It plays silence, the display stays dark, and so does the whole panel, also PLAY and the test lights of Section 5.1. The recovery core, USB, and the status message work as before, and the status says why (Section 4.1 of `docs/design/clock-and-status.md`).

## 6. The Main Loop

Each pass does this:

1. It reports the path of the main loop to the recovery core, reads the supply flags when they are due, and takes the messages of the host.
2. If the audio output has room, it hands over the finished block, reports the path of the audio, and renders the next block.
3. It obeys the panel once a millisecond, with at most 64 packets each time. Every 40 ms it also sets the lights.
4. If the output had no room, it draws one step of a picture or of the water. The passes follow each other without a pause, so a block gets as many steps as its time allows.

The path of the audio is reported only when the output has accepted a block, and the path of the main loop only once in a pass. A picture or a song that never ends therefore leads to a watchdog reset.

A late block causes no reset. It is counted, and the sampler or the pads lose a voice. If the blocks take longer than they last, no picture is drawn, but the keys, the time, and the messages still work.

A look at the lights goes through the notes of the clip on the screen once for all keys. A look in a step editor costs the most, with 128 notes in the clip. `just device-drawing-cost` prints calibrated estimates for it, which are no measurements on the unit, and fails if a look needs more than 20% of a block of 128 frames.

The output holds two blocks of 256 frames, about 5.8 ms each.

`App::render` ends with the choice of the output, after the limiter of the mix and MASTER. Without a plug in the jack, the firmware plays half the sum of the left and the right channel in both outputs, because the built-in speaker plays only the left one (Section 5 of `docs/research/hardware.md`). Half the sum is never louder than the louder channel. A sound in the middle keeps its level, and one that is panned hard to a side loses 6 dB in its own channel.

With a plug in the jack, each output plays its own channel:

- The main loop reads the switch of the jack once a millisecond and passes the raw state to `App::set_headphones`.
- The switch bounces for about 150 ms, so the output becomes stereo only after a plug has been in for 250 ms without a break (proposal). It becomes mono as soon as one reading says that no plug is in.
- Each change fades over one block, which is 5.8 ms, so that it does not click.
- Mono is the state at the start. An input that wavers keeps the output mono, because it never stays at one level for 250 ms.
- An input that stays at 0 without a plug would give stereo, and the speaker would lose the right channel again. The firmware sets no pull on this pin, and nobody has read it on the unit yet. No message tells its state, so it can only be heard.

The last stage of a block depends on the build:

| Build | Last stage |
| --- | --- |
| Test build | Replaces every sample with 0, after the work to render it. The load report therefore shows the real load. |
| Audible build | `limit` of `vave-app` limits each sample to full scale and divides it by 4, so no sample is louder than -12 dB relative to full scale |

### 6.1. Both Cores

CPU0 and CPU1 render each block of 128 frames together (proposal). Measured with the songs of the test build on 2026-12-28, the slowest block needed 59 to 72% of its length this way (Section 5.9 of `docs/design/benchmark.md`). One core alone cannot keep up.

| Core | Work |
| --- | --- |
| CPU0 | Interrupts, USB, the interface, the sequencer, the patches, tracks 1 and 2 (the drums and the sampler), the mixer with its delay, and the display |
| CPU1 | Tracks 3 and 4, which are the synthesizers, and then the reverb of the mixer (PROP-20) |

A block goes through these steps, which `Sound::render_on` of `vave-demo` takes in order:

1. CPU0 brings the changes of the screens into the patches and the mixer, and lets the sequencer compute the events of the block.
2. CPU0 passes a job to CPU1. The job borrows tracks 3 and 4, the reverb, and its line for writing, and the events, patches, chops, loops, and what the tracks sent to the reverb in the last block for reading. CPU0 renders tracks 1 and 2 meanwhile and writes to nothing that the job borrows.
3. CPU0 waits until the job is done. It then adds the tracks, runs the delay, and mixes both effects into the output.

There is one hand-over for each block. CPU1 gets only the reverb of the mixer, so a failure of CPU1 cannot damage the sum, the delay, or the limiter. The hand-over is the one of the test of CPU1 (Section 5.9 of `docs/design/benchmark.md`): a request with a check word in RAM, and a number that CPU1 writes back.

The reverb does not wait for the tracks, because its echoes of a block never depend on what the tracks send in the same block (Section 14.1 of `docs/design/engine.md`). One core owns each part of it at any time:

| Part | While the job runs | Before and after the job |
| --- | --- | --- |
| State of the reverb, and its line of 32 KiB | CPU1 reads and writes them | CPU0 may change the decay and the level, which only stores the values. Only the job computes sound with this state. |
| What the tracks sent in the last block | CPU1 reads it | CPU0 writes that of the present block, after the job |
| Echoes of the block | CPU1 writes them | CPU0 reads them, after the job |

The types enforce this. The job holds a `ReverbWork`, which borrows the whole mixer, so the compiler refuses any use of the mixer before the job has ended. The hand-over synchronizes both cores at its start and at its end, as for the tracks.

CPU1 often finishes after CPU0 in a song with few drums, and CPU0 then waits. `just check-device-scenes` prints the wait, and Section 8.2 gives the gain.

The changes reach the tracks as follows:

- Notes, launches, and lanes come from the sequencer with their frames.
- Values of a sound, levels, pans, sends, and insert effects become changes of a patch. A new kind of insert comes with all of its values in one block, and its slot fades from the old effect to the new one. Each track takes at most 16 of them in a block, and the rest follows in the next blocks. No patch is loaded while the instrument plays, because a load makes a block expensive.
- Mutes, solos, throws, and MASTER go to the mixer of the engine, which fades them. So do the settings of the delay and the reverb.
- Chops belong to the session. The sampler reads them in the block that comes next.

The image starts CPU1 at every start, before the board, because the ROM can start it only early and once after a reset. A test build that was told to carry out a step of the test of CPU1 does not start it for the instrument. The core holds CPU1 at each start and on every way into download mode (Section 8 of `docs/design/recovery-core.md`), and a panic holds it too.

CPU1 can fail in four ways. It does not start, it takes an exception, it has not finished 20 ms after CPU0, or it has written to the lowest 256 bytes of its stack. CPU0 ends the wait early after an exception. The image then does the following:

- It holds CPU1 until the next reset. If the hold does not read back after a block, CPU1 could still write into the memory of the tracks and of the reverb, so the image stops with a silent output (Section 5.3), and the watchdog resets the unit. A CPU1 that does not answer at the start has been lent nothing, so the image then goes on in any case.
- It never reads tracks 3 and 4 or the reverb again. They are silent from this block on, and CPU0 plays the drums, the sampler, and the mixer with its delay. CPU0 does not take the reverb over, because CPU1 may have left it half written, and because CPU0 alone has the least time (proposal).
- It shows the icon and the level of both tracks in red on the overview, and sets bit 2 of the faults in the load report.

The synthesizers and the reverb stop without a fade, which can click. The limiter still bounds the output, so the click is no louder than the instrument. While CPU0 waits, the output repeats its two buffers for up to 20 ms.

Drawing gets the time that is left. CPU0 draws one step of a picture only in a pass of the main loop that played no block. CPU1 is idle then, so the shared code cache serves the drawing alone.

These files on the dependency list of the recovery core differ from those of commit `b549b84f`, so the dependency hash of a build is another one: `build.rs`, `main.rs`, `ram_code.rs`, `retained.rs`, `recovery.rs`, `stop.rs`, `exception_entry.rs`, `vector.rs`, and `second_core.rs` with `device.rs` and `steps.rs` in `vave-firmware`, `lib.rs` of `vave-app`, and the scripts `check-ram-code` and `device-build`. The code of the recovery core itself stays as it was attested.

### 6.2. A Division for Each Block

The owner decided on 2026-12-30 that a small scheduler shares the work of each block between both cores (OD-236). This section proposes how the firmware does it. Steps 1 to 5 of the table below are built, but step 5 is switched off: the constant `DIVIDING` in `crates/vave-demo/src/sound.rs` keeps the fixed division of Section 6.1. The kept division ran on the unit on 2026-12-31 without a wrong block and was faster in all eight songs, but it missed one limit of step 5 by 0.14 points (Section 2.5.16 of `docs/research/hardware.md`). Whether it is switched on in spite of this is open, and the owner decides it. With `Dividing::ByPatches` in its place, the firmware chooses the division by the patches. The first choice then comes with the first block, before any track sounds, and a later change of a patch can move a track while it sounds. Section 14.3 of `docs/design/engine.md` holds the jobs, what they wait for, and the function that chooses a division.

#### Expected Gain

A simulation compared the ways to divide the work. All of its figures are calculated:

- The first four songs use the times of each track on the unit (Section 2.5.15 of `docs/research/hardware.md`). The column "Fixed" gives the drums and the sampler, or both kits, to CPU0. This is the division by instrument that the unit has run (Section 5.9 of `docs/design/benchmark.md`), and the simulated mean is within 2% of the unit, and the slowest block within 4%. `Division::FIXED` divides these songs in another way, because their tracks have another order than those of the firmware.
- The other rows use the table of costs of the engine, which is an estimate. Four voices sound on each track, and 65.6 thousand cycles are added for the work of CPU0 before the tracks, which is the mean of the demo song on the unit.
- Each estimate of a job is wrong by a random amount of up to 10%. The table differs from the measured tracks by up to 14% (Section 14.3 of `docs/design/engine.md`).
- CPU0 needs 1.07 times as long as CPU1, where the unit showed 1.05 to 1.11, and each exchange costs 1.5 thousand cycles. That is inferred from the 1.2 to 2.0 thousand cycles that CPU0 waited where the other core was done first (Section 2.5.14 of `docs/research/hardware.md`).
- Slowdowns by the shared cache are not included.

Each cell gives the mean and the slowest block in thousands of cycles. A block has 928.8.

| Tracks | Fixed | Plan, one exchange | Plan, two exchanges | Two exchanges and stealing | Lower bound |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | 453, 499 | 449, 518 | 417, 518 | 416, 519 | 400, 455 |
| `song-load` | 461, 525 | 454, 546 | 419, 516 | 417, 506 | 406, 476 |
| `song-drums` | 533, 566 | 517, 581 | 480, 549 | 471, 548 | 460, 502 |
| `song-slowest` | 563, 640 | 572, 676 | 536, 628 | 526, 598 | 514, 576 |
| 4 synthesizers, usual patches | 560, 609 | 562, 609 | 512, 565 | 502, 555 | 492, 540 |
| 4 kits, usual patches | 671, 724 | 673, 722 | 630, 688 | 620, 678 | 607, 658 |
| 4 samplers, usual patches | 466, 535 | 469, 535 | 412, 486 | 402, 476 | 396, 464 |
| 2 kits and 2 synthesizers, expensive patches | 1,040, 1,106 | 954, 1,025 | 919, 991 | 897, 964 | 882, 941 |
| Expensive synthesizers, usual kit and sampler | 817, 876 | 693, 765 | 683, 740 | 682, 757 | 630, 688 |
| 4 kits, expensive patches | 1,086, 1,157 | 1,089, 1,189 | 1,063, 1,141 | 1,040, 1,114 | 1,021, 1,084 |

- **The plan with two exchanges shortens the mean block of the measured songs by 5% to 10%.** Their slowest block does not reliably get shorter. It changes by -3% to +4%, because a wrong estimate can choose a worse division. With exact estimates it falls by 3% to 9%.
- **The large gain is in songs whose expensive tracks share a core today.** With 2 kits and 2 synthesizers with expensive patches, every block is late today, and 16% are late with the plan. With expensive synthesizers beside usual tracks, the slowest block falls by 16%.
- **One exchange alone is hardly worth it for the measured songs.** They need the reverb beside the sum and the delay, and also other tracks on each core. Either change alone gives less or nothing.
- No division helps 4 kits with expensive patches. That song needs more than both cores have, so notes have to end.
- With errors of up to 30%, the plan still has the shorter mean in the measured songs, but their slowest blocks get 9% to 20% longer than with the fixed division. The estimates therefore have to be checked against the unit before the firmware uses the plan.

#### One Division for a Song or for Each Block

A simpler way chooses the division once from the patches, as if all voices sounded, and keeps it until a patch changes. The figures are calculated as above, with errors of up to 10%, but the lower rows have 0 to 4 voices for each track. Each cell gives the mean, the slowest block, and the share of late blocks:

| Tracks | Fixed | Kept for the song | Chosen for each block |
| --- | --- | --- | --- |
| `song-busy` | 453, 499, 0% | 427, 486, 0% | 417, 518, 0% |
| `song-drums` | 533, 566, 0% | 476, 533, 0% | 480, 549, 0% |
| 4 synthesizers, usual patches | 478, 582, 0% | 433, 528, 0% | 419, 526, 0% |
| 4 kits, usual patches | 551, 682, 0% | 506, 653, 0% | 478, 609, 0% |
| 2 kits and 2 synthesizers, expensive patches | 817, 1,067, 15% | 773, 954, 0.9% | 746, 957, 0.2% |
| 3 kits and a sampler, expensive patches | 851, 1,067, 15% | 827, 1,035, 12% | 781, 995, 2% |
| 4 kits, expensive patches | 912, 1,111, 43% | 871, 1,090, 27% | 828, 1,032, 8% |

In the measured songs, the kept division gives most of the gain or all of it, because their voices hardly change. For usual patches, no way has a late block. The choice for each block pays only with expensive patches and changing notes. Both ways need the same exchanges and the same marks for lost tracks, so the kept division was built first. The next section says why the choice for each block is not built.

The division that the firmware would keep comes from its table and not from a random error. In the times of the unit, it gives these blocks (calculated), beside those of `Division::FIXED` and of the division by instrument:

| Song | Fixed | By instrument | Kept | CPU1 gets, then the reverb beside the sum | Shorter mean than by instrument | Expected before the run |
| --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 517, 556 | 453, 499 | 413, 483 | The drums and the sampler | 41 | 43 |
| `song-load` | 518, 558 | 461, 525 | 414, 486 | The drums and the sampler | 47 | 47 |
| `song-drums` | 586, 619 | 533, 566 | 473, 512 | One kit and one synthesizer | 60 | 59 |
| `song-slowest` | 618, 673 | 563, 640 | 527, 594 | One kit and one synthesizer | 36 | 24 |

**The gain that was calculated before the run still holds.** The mean block gets 6% to 11% shorter than with the division by instrument, and the slowest one 3% to 10%. Against `Division::FIXED`, it is 15% to 20% and 12% to 17%. In the firmware, tracks 1 and 2 are the drums and the sampler, so for the instruments of `song-busy` and `song-load` the smaller gain is the one to expect. For these songs, the table finds the division with the shortest mean of all 48. The figures do not include misses that come when both cores run the code of the same instruments from the flash.

**The unit confirmed most of the gain in the mean, but not in the slowest block.** The mean of the four songs fell by 4.9% to 10.4%, and the slowest block by 1.7% to 8.0% (measured, Section 2.5.16 of `docs/research/hardware.md`, which also has the predictions).

#### What a Choice for Each Block Could Still Win

This calculation of 2026-12-31 asks what the best division of the same tracks would reach. The estimate of each track in each of the 8 blocks comes from the emulator. In the first five songs, it is scaled to the mean and the slowest block that the unit measured for the track on each core. No such times exist for the other three, so their tracks have the factors of the same instruments in the first four songs and one factor for the measured mean, which makes them less certain. Each cell gives the mean and the slowest block in thousands of cycles, all calculated. The last column knows each time exactly and leaves out the choice itself, which costs about 3 thousand cycles in each block (estimated):

| Song | Kept by the table of costs | Best kept for the mean | Best in each block |
| --- | --- | --- | --- |
| `song-busy` | 408, 495 | The same | 404, 469 |
| `song-load` | 418, 493 | The same | 414, 486 |
| `song-drums` | 461, 499 | The same | The same |
| `song-slowest` | 511, 555 | The same | The same |
| `Changing` | 677, 736 | The same | 653, 703 |
| `TwoChops` | 448, 538 | The same | 445, 509 |
| `ThreeKits` | 694, 734 | 667, 728 | 662, 728 |
| `KitWithChop` | 613, 708 | 590, 637 | 590, 637 |

For the kept division, the calculated mean is up to 3% below the unit. The slowest block lies between 5% below and 5% above it.

- **The slowest block of `song-busy` gains little because its two dear tracks stay together.** In block 4, a chop with a tail and new hits start at once. The sampler then takes 174 thousand cycles on CPU1 instead of about 82, and the drums take 223 instead of about 197. The present division has both on CPU0, and the kept one moves both to CPU1. This saves only what CPU1 is faster. In the other blocks, the sampler is cheap, so the same pair balances the cores and the mean falls by 8%.
- The table of costs cannot see this, because it gives the sampler one cost for all blocks.
- For that block, the drums and one synthesizer on CPU1 would be best, with 469 by the times of single tracks. The unit also timed this pair together, and from that time the block takes 497 (calculated). The gain is then about 2% and not 5%, before the cost of the choice.
- **In the first four songs, a choice for each block wins at most about 1% of the mean.** Its own cost takes most of this away, and in `song-drums` and `song-slowest` nothing is left to win.
- **Only `Changing` has a gain that the choice does not use up**, about 3% of the mean and 4% of the slowest block. The same model puts its slowest block with `Division::FIXED` 7% below the unit, so the calculation does not prove this gain.
- **`ThreeKits` and `KitWithChop` need better estimates and not more choices.** Another kept division would shorten their mean by about 4%, and the slowest block of `KitWithChop` by 10%.

**Step 6, a choice for each block, is not built.** In the main songs it wins 1% to 2% at most, and the choice itself costs most of that. A better estimate for `patch_cost` comes first (proposal), because it needs no work in the blocks.

It is worth another look when a song on the unit has late blocks with the kept division, and in these blocks one track costs far more than its mean. The load report of a silent test build counts the late blocks, and the measurement of single tracks shows the cost of each track (Section 5.9 of `docs/design/benchmark.md`). None of the measured songs has a late block, so none of them can test it. The work would then be:

- a function `Track::next_cost`, which estimates the next block of a track (Section 14.3 of `docs/design/engine.md`)
- a call of `Division::best` in each block, within about 3 thousand cycles
- a run on the unit, in which the song has fewer late blocks than with the kept division

#### Before the First Exchange

A better division shortens only what follows the first exchange. In the demo song, CPU0 works 65.6 thousand cycles before it in the mean, which is 7% of a block, and once 231.4, which is 25% (measured, Section 2.5.15 of `docs/research/hardware.md`).

- **The largest time belongs to the first block of the scene.** In three later runs, block 0 took 231.0 to 232.0 (measured, Section 2.5.16 there). The emulator, which counts instructions, gives 52.3 for this block against a mean of 27.1. The rest is probably code and constants that the cache does not hold yet, because this block runs the start of the scene and the sequencer for the first time (inferred).
- **Later blocks take at most about 130.** After the first 16 blocks, the largest times of the three runs were 123.3 to 129.8, each in another block. That is 14% of a block, and it can come again throughout a song.
- The interrupts cannot explain the first block, because they take a few percent of the time.

Whether `follow` and the sequencer belong into RAM, because they run from the flash, is open. It would shorten the later blocks too.

#### Plan or Stealing

The recommendation is a plan without stealing.

- A core that takes any free job makes `song-busy` slower than today, with 475 in the mean. CPU0 then takes the reverb and starts the sum late.
- Stealing has to be allowed only if the estimates promise an earlier end. With errors of 10%, this gives the same blocks as two lists without the wait between the two exchanges. The gain of up to 22 over the plan comes from that missing wait and not from stealing.
- With errors of 30%, stealing shortens the slowest block of `song-drums` and `song-slowest` by 5% to 7%. Better estimates avoid the same loss with less risk.
- Stealing needs a list that both cores change, a claim for each job, and a pointer to each track that both cores hold. The compiler can then no longer prove that one core owns a track. The claim needs new unsafe code in `device.rs`, so the dependency hash changes.

If the measurement on the unit shows blocks that end late because of wrong estimates, the question opens again. These are the ways to claim a job:

| Way | For it | Against it |
| --- | --- | --- |
| `testset` with `csync` before and after it | It locks one byte, and no other code uses that byte. A core that is held in between blocks only this job. | The compiler never emits it, so it needs assembly. Nobody has tested on an FM-1 whether it excludes the other core. |
| A read-modify-write of `core::sync::atomic` | Safe Rust, and its lock has been tested on another FM-1 | It takes `lockset`, which all such accesses share. If CPU1 is held while it has the lock, CPU0 could wait for ever at its next one. The worker of CPU1 therefore uses none (Section 4.2 of `docs/design/benchmark.md`). |
| Loads and stores alone, as in the algorithm of Peterson | No lock | It needs an order between a store and a later load of the other word, which no source promises |

Section 2.7 of `docs/research/hardware.md` has the sources. A model check of the claim would use `loom` 0.7.3 on the host, which has the MIT licence. `deny.toml` needs exceptions for it and for its dependencies, whose licences nobody has checked yet. The plan needs no model check of its own, because it claims nothing.

#### Course of a Block

1. CPU0 brings in the changes of the screens and computes the events, as today.
2. CPU0 estimates the jobs and chooses the division.
3. First exchange: CPU1 gets a job with its tracks, and with the reverb if the division says so. CPU0 renders the other tracks, and the reverb if it is there.
4. Second exchange, if the reverb is left: CPU1 renders it, and CPU0 adds the tracks and runs the delay.
5. CPU0 mixes both effects into the output and limits it.

Both exchanges are calls of `Cores::join`, which exists. If CPU1 gets no track and no reverb, CPU0 makes no exchange.

#### Who Owns What

| Memory | First exchange | Second exchange | Otherwise |
| --- | --- | --- | --- |
| A track with its voices, inserts, and audio | The core that renders it | CPU0 reads the audio of all | CPU0 |
| Events, patches, changes, chops, recordings, loops | Both read | Nobody | CPU0 writes |
| State and line of the reverb, and its echoes | The core that renders it | CPU1 | CPU0 |
| What the tracks sent in the last block | The core with the reverb reads | CPU1 reads | CPU0 |
| What the tracks send in this block | Nobody | CPU0 writes | CPU0 |
| Sum, delay, and its line | Nobody | CPU0 | CPU0 |

The types enforce this without unsafe code. The four tracks are split into two lists of `&mut Track`, so a track is in one list or in the other. The job borrows its list until `join` returns. For the second exchange, the mixer splits itself into a part for the sum and one for the reverb, each with its own bus. The compiler refuses a program in which both cores hold the same part.

`render` returns only after both exchanges. A change of the song, a load, a new instrument, a control, or a write to the flash therefore never meets a job that runs. No such rule has to be added.

#### Memory Order

A track that changes its core always passes through CPU0 at an exchange. The barriers are these:

| Direction | The core that gives | The core that takes | Exists |
| --- | --- | --- | --- |
| CPU0 to CPU1 | `csync` between the job and the request | `csync` after it has read the request and before it reads the job | Both |
| CPU1 to CPU0 | `csync` between the end of the job and the number that reports it | `csync` after it has read the number and before it reads the track | Both |

The barrier after the request is a `fence(SeqCst)` at the start of `Job::run` in `crates/vave-app/src/cores.rs`, which the pinned compiler turns into `csync`. The check word covers only the three words of the request and not the data of the job. The builds that ran on the unit up to 2026-12-30 lack this barrier, and no error has been seen from that. The file is not on the dependency list, so the barrier changes no hash.

The RAM of the engine goes through no data cache that reads could show (Section 2.5.15 of `docs/research/hardware.md`), so no cache has to be flushed.

#### Hold, Loss, and Watchdog

- `Cores::join` stays as it is, with its limit of 20 ms after CPU0 has finished, its hold, and its stop of the image if the hold fails. A CPU1 that was lost is never asked again, so one block waits at most once.
- The watchdog is fed as today. Two exchanges add no wait to a block without a failure, except the one that the table above counts.
- After a loss in the first exchange, the tracks and the reverb of that job may be half written. CPU0 never reads them again. With the fixed division, these are always tracks 3 and 4 and the reverb. With another one it is any set, so `Sound` keeps a mark for each track and one for the reverb, and the screen shows the marked tracks in red. CPU0 goes on with a reverb that was not part of the job.
- After a loss in the second exchange, only the reverb is lost, and all four tracks are whole.
- CPU0 alone cannot render four tracks in time. If fewer than two tracks are lost, CPU0 silences further ones, the last track first, until two are left (proposal). If CPU1 had three tracks, only one is left, which is worse than today.
- A hold that reads back shows that CPU1 no longer writes. CPU0 could then create the lost tracks anew and choose which two go on. This would make the result of a loss the same in every block. It is a question for the owner (question 9 in Section 9).

#### Memory, Stacks, and Hashes

| Item | Effect |
| --- | --- |
| RAM | 1,024 bytes for the second bus of the reverb, and less than 100 bytes for the division and the marks. `just device-size` prints the static RAM of the builds. |
| Stack of CPU1 | The second exchange adds 4 bytes to its deepest path. `just check-device-stack-depth` prints this path, which may take 11,008 bytes (Section 5 of `docs/design/device-toolchain.md`). |
| Unsafe code | None |
| Files on `scripts/recovery-dependencies.txt` | None |
| Hash of the core, and dependency hash | Both stay the same |
| Code in RAM | The lists name `Buses::fill` in place of `Sum::run`, and that of the release build `TracksWork::run` in place of `Shared::render`. They have to be recorded again before `Dividing::ByPatches` is switched on, because each core then runs every instrument. |

#### Steps

Each step is a change of its own and leaves a firmware that works.

| Step | Change | Test on the host | Goes on if |
| --- | --- | --- | --- |
| 1, built | The barrier before CPU1 reads a job, and a way of the measurement in which each track changes its core in every block (Section 5.9 of `docs/design/benchmark.md`) | The digests of the new way are those of one core | The unit reports 0 wrong blocks. It did on 2026-12-31. |
| 2, built | The costs of a track and the function for the division in `vave-engine`, without a caller in the firmware | Section 14.3 of `docs/design/engine.md` | The estimates are within 10% of the unit for the four songs. They are for the usual patches. In `song-slowest`, one synthesizer has -13%, and the kits have +12% and +14%. |
| 3, built | A second bus for the reverb, and the reverb beside the sum and the delay as a second place, with the tracks divided by instrument | The same bits in all three places of the reverb | On the unit, the new place makes the mean block of `song-busy` about 20 shorter and that of `song-drums` about 9 longer |
| 4, built | Marks for lost tracks in place of the fixed pair | A loss in each exchange, for each of the 16 divisions, leaves no read of a lost part | The tests pass |
| 5, built, measured, and switched off | A division that is kept until a patch changes | Another division in each block gives the same bits. The song changes between blocks. | In each of the four songs, the mean block falls by at least 5%, and the slowest one gets at most 2% longer. In no other song of the measurement does the mean or the slowest block get more than 3% longer. All of this is against the present division, which is the one by instrument in the first five songs and `Division::FIXED` in the other three. The run of 2026-12-31 says off, because the mean of `song-slowest` fell by 4.86%. All other limits are met. |
| 6, not built | A division for each block | The same | A new song with expensive patches and changing notes has fewer late blocks than with step 5 |
| 7 | The common budget (Section 10.1 of `docs/design/engine.md`) | A block with too many voices ends within the limit by the table of costs | The unit has no late block in a song with expensive patches |

Step 3 changes nothing for the listener. It is the condition for step 5, which brings most of the gain. Step 6 waits for a song with late blocks, as described above under "What a Choice for Each Block Could Still Win".

#### What to Measure on the Unit

The test build measures all of these with `just unit-measure-cores`, but only for 8 rounds. For the fourth one, it plays about 3 s of the demo song without sound. A run of 60 minutes does not exist. It needs all of these:

- a permission of the owner beyond OD-235, whose measurement takes about a minute
- a message and a mode of its own with far more rounds, which probably change files on the dependency list
- a longer limit in `vave-unit`, which now waits 20 minutes at most
- keep-alive messages for the whole hour, because the test build enters download mode after 300 s without one
- a decision about the battery, which has to last for the hour

1. The digests with moving tracks, first for 20 rounds, which succeeded on 2026-12-31, and then for 60 minutes.
2. The time of each track alone on each core. This is done.
3. Reads of 4 KiB and of 64 KiB of RAM. This is done.
4. The time before the first exchange. This is done.
5. The mean and the slowest block of each song with the present and with the kept division, also in three more songs (Section 5.9 of `docs/design/benchmark.md`). This is done, and `just core-times` applies the condition of step 5. The plan for each block does not exist.

## 7. Without a Cable

A release build plays with no host. These parts could stop it:

| Situation | What happens |
| --- | --- |
| No host at the start, or none any more | The service interrupt goes on polling, and a poll without a host counts as progress. The keep-alive timer is off in a release build. The failed-boot counter is cleared 30 s after the start. |
| The cable is pulled or put in during a song | The song goes on. The interrupt only drops an answer that waits. |
| A low battery | The interface shows a warning (Section 5.14 of `docs/design/interface.md`). The firmware does not switch off. Whether the unit has a protection of its own is an open question. |
| The build misbehaves, but its main loop, its audio path, and its USB poll go on | The watchdog does not act, and without the keep-alive timer nothing else ends such a build by itself. The `7D` message over USB and REC at power-on still lead to download mode. The failed-boot counter helps only if the build also resets within 30 s, three times in a row. |
| Starts that end within 30 s | After three of them in a row, the next start enters download mode, if RAM has kept the boot record. A battery that fails under load can cause this. Switching the unit off for a few seconds does not, because the RAM then lost its records on this unit (question 9 in Section 11 of `docs/research/hardware.md`). Whether a shorter time without power keeps them is not known. |

The test build enters download mode after 300 s without a keep-alive message, so it cannot be unplugged and played.

## 8. Checks

Host tests cover `vave-app`, with every value of the measurement for a clock that they set, and with samples above full scale for its limit, with a signal in one channel and the largest samples for the mono output, and every brightness of a pulse, and `vave-panel`. One of them compares the start-up with a second copy of the published list.

`just check-device-sound` and `just check-device-silence` run a script on an image in the emulator. They check this:

- The display gets the six commands of the driver, the whole start-up with its waits, and then a picture. Nothing else comes between them.
- No command `FA`, `FC`, or `FE` ever goes out. The runner checks this in every scenario.
- The light of a clip is on, and the light of ARP is off, because ARP has no function yet.
- In the test build, the light of FX pulses twice in 4.1 s, that of SEL blinks, and those of ENV, LFO, and GLO have their steady brightness. In the release build, ENV and FX are fully lit, because they work on the overview, LFO and GLO are on for 1.6 s of every 2 s, and SEL is dark.
- While the test build measures (`just check-device-song-times`), and when it may not run code from RAM (`just check-device-recovery`), the whole panel is dark.
- The keys start the song and open screens.
- No sample is louder than a quarter of full scale, also with MASTER and the levels of all tracks at their ends. After the turn of each of the knobs 1 to 4, the overview has to show the level of its track at its end, and those of the later tracks not yet. The loudest one must then be above an eighth, so that a missing division shows. In the test build every sample is 0.
- The song goes on when the cable is put in or pulled, and when the battery is empty.
- Both channels play, they are the same in the release build, and the song has no gap as long as a block.
- No block is late in the time of the emulator, which knows no caches, and the display gets pictures.
- The status message holds times and counts of blocks and pictures if the image names `load-report` or `recovery-test`, and zeros otherwise. A release image that measures is refused this way, as far as the message shows it.
- While the switch of the headphone jack bounces, and for 240 ms after that, both channels play the same. They differ once the plug has settled, and are the same again from 50 ms after the plug has gone. Only an audible build is checked for this. A test build has to stay silent with a plug.
- In the release build, each of the four scenes plays on the overview without a late block and with at least 15 pictures in every second, and moves the water at least every 60 ms, in the time that the chip needs by the model of its caches (Section 8.2).

The tests of the runner plant a fault in each byte of the start-up, in its waits, and in its length, and send each forbidden command. `just check-device-self-test` changes the table in a whole image. The scenarios of `just check-device-recovery` cover the rest of Section 7. In some of them the display fails at the start or during a song. The song must go on, and only a failure during the song may cause a late block, one at most. In another one, a key goes up while the queue of the panel is full, and the firmware must notice the release.

The runner also measures the load of an image from outside, so that a check does not need a measurement in the image. It follows the reads and writes of the main loop at the registers of the audio output, the display, and the headphone jack. The scenarios with a failed display use these figures:

| Figure | What the runner sees |
| --- | --- |
| Time of a block | From the last look at the audio output after the copy of a block to the next read of the headphone switch or of the audio output |
| Late block | The output has played more than one half of its buffer since the last refill, or goes on to the next half during the copy |
| Picture | The image waits for the end of a transfer to the display and then asks the audio output without another transfer, because nothing is left to draw. A region that does not lie below the last one also ends the picture before it. |

The figure means pictures that changed the display. The firmware also counts a picture that changes nothing, but its end leaves the same accesses to the registers as a main loop that rests, so the runner cannot see it. A check therefore compares the figure with a limit only for a second in which something on the screen moves all the time. A page that is left before it is complete counts as one picture too many. The end of a picture is missed if the next one follows at once and begins further down.

The emulator does not show the picture as a real panel does, the colours of the lights, or the speed of the chip.

### 8.1. Checks on the Unit

These checks belong to the bootstrap session of the test of CPU1 (Section 5.9 of `docs/design/benchmark.md`). They follow the proofs that need no person, and none of them starts CPU1. In the first session of 2026-12-28, all four went as described (Section 4.10 of `docs/research/device-safety.md`), and U4 gave 3.8%. In the second one (Section 4.11 there), the firmware reported that it may run the code in RAM, and no result of the other checks was recorded. The agent runs the commands with `just unit`. U2 and U4 need no person and come before the steps of that test. In a session without the owner, the agent then sees only the answers and not the lights. U1 and U3 wait for the owner. In a session with the owner, U1 comes first.

| Check | What the owner does | What is right | What we do if it is wrong |
| --- | --- | --- | --- |
| U1: keys, before any song | On the overview, turn SELECT to the last track and tap EDIT. Hold each of the 27 keys for a second. | The light of the held key comes on, and no other light changes, apart from the test lights (Section 5.1). | Write down which key lit what. A whole column that is wrong means that an edge is too short. Stop, and correct it in a new build with a new session. |
| U1: buttons | Tap OCT+, OCT-, SEQ with EDIT, and HOME. Then hold FX, and tap HOME twice after it. Hold SEL, LFO, GLO, SAVE, ARP, REC, and ENV one after another. For each, the agent runs `status` before and while the button is held. HOME and PLAY come last. | These change the screen or their light. FX opens the insert slots of the selected track, GLO and LFO light the buttons that work with them, and ENV opens the page with the envelope. REC arms the last track, whose icon the overview then shows on a white square, and its light flashes with the beat. The other three change nothing. For all eight, the first number of `values` is 0 before and above 0 while the button is held. PLAY starts the song. | As for the keys. |
| U1: knobs | On the overview, turn SELECT and the knobs 1 to 4 by five clicks to the right and back. On the last track, tap SEQ with EDIT, turn PRESETS by three clicks to the right and back, and turn ALGORITHM. Turn MASTER while the agent runs `status`. | SELECT moves by one track for each click, and the knobs 1 to 4 return to their old level. PRESETS moves the view by 16 steps for each click, and ALGORITHM moves the notes by one row. MASTER gives a first number above 0. | Count the clicks that were lost or doubled. This does not stop the session. |
| U2: first run from RAM | Watch the unit. The agent runs `status`, then `test play-demo` twice, and collects for 4 minutes. | `ram_code_refused = no`. After the second command every light goes dark, also PLAY and the test lights, and the agent gets reports whose numbers go on. | If the status says `yes`, the windows are closed, and the panel and the display stay dark from the start: keep the four `values`, and go on with the proofs. If the unit restarts or does not answer, do not repeat it. The agent reads the records in download mode, and the engine goes back into the flash. |
| U2: restart without a power cycle | Leave the power switch alone. The agent runs `test stop-masked`, waits for the restart, and repeats the row above. | The same, and the keep-alive answer names the watchdog | As above. A failure only here points to old code in a cache (Section 3.5 of `docs/design/device-toolchain.md`). |
| U3: lights after a hang | Start the song with PLAY, and look at the lights while the agent runs `test stop-masked`, and after the restart `test panic`. | All lights go dark at once and stay dark for about 8 s, until the unit starts again. | One to three bright lights do no known harm in 8 s. Do not repeat the test, and correct it before the next build. |
| U4: share of the interrupts | Do not touch the unit during the 4 minutes of U2. | `just song-times FILE` prints the share. It should be from 4% to 5.5% (Section 5.2). | Above 8%, the time of the songs is not to be trusted. Look for the cause in the slot before anyone chooses more functions for the RAM. |

U3 needs a start after U2, because the measurement takes no input until the next reset. Before each command that stops the image, the agent waits until `keep-alive` shows a count of starts of 0, because three such stops in a row lead to download mode. The agent also stores the two windows, which `vave-unit records` prints after the first read of the records. After each read, it writes down `second_core_control` with the kind of reset before the last start, because each start replaces this value. Keep-alive messages have to go on between the checks, except during `status`, because each of them also takes a report of the values.

### 8.2. Time of the Scenes in the Release Build

The time of the emulator says nothing about the caches, so `just check-device-scenes` plays each scene of the demo song in the time of the model in Section 2.5.9 of `docs/research/hardware.md`. Each scene runs on a board of its own, for three looks of about a second and then with turning knobs. CI does this once a day. For each push to `main`, it plays only scene 2 with the most expensive setup, for one look and with turning knobs on the page of the drum kit, with `just check-device-scene limit`, and with `just check-device-store-scene limit` in the build that saves projects. The check fails if a block is late, if the scene does not sound, if any look has fewer than 15 pictures a second, or if the water skips. The limits are proposals.

In this model, each core takes the time of its own instructions and of its own missing lines, and both share the caches. The recipe prints the present values for each scene: the mean and the slowest block, the slowest blocks while knobs turn, the wait of CPU0 for CPU1, the work and the longest job of CPU1, the pictures a second, and the longest gap of the water.

With insert effects, it also prints the pictures a second on the page of the equalizer of the drum kit, whose spectrum moves, and fails below 15.

The number of pictures does not show whether the display skips, because it leaves out the water. The check therefore also notes each region that reaches the display, and measures the time between two moves of the water. A transfer to the display takes its real time at 12 MHz in this check.

- The owner saw a few skips on the unit with the build of commit `0bf7ce70d` (observed on 2026-12-29), for which the model gives gaps of up to 105 ms.
- In that build, the water had a clock of its own of 40 ms, and a picture followed the last one after about 42 ms. The two drifted, so a move was left out from time to time and the next one came after about 80 ms. Pictures also cut moves in two.
- Now each round of 40 ms draws one whole move of the water and then the picture (Section 3.4 of `docs/design/interface-code.md`). Behind the picture, a move came later in a round in which the lines of several clips changed.
- A gap at an edge of the measurement counts too, from its start to the first move and from the last move to its end. Water that stands still from some time on therefore fails the check.
- The check fails if a gap is longer than 60 ms. This is one and a half rounds. A move that is left out makes a gap of 80 ms, and a move that only waits for a block or for many clips stays below 60 ms. The limit is a proposal.
- The check also measures the time from a button to the complete page: the page of the drum kit, the page of each of its effects, and the way back to the overview, of which `limit` measures only the first. It fails if one takes longer than 270 ms. In a block that is nearly full, little time is left to draw, and only this measurement finds a page that opens too slowly. The slowest page of commit `e129dcb64` took 265 ms in the scenes of `limit` (calculated by the model). The limit is a proposal and may only fall.
- The pictures while a macro turns are counted for the first time after more than a second of turning, because the figure tells of the last second. A change of the page therefore never counts as part of the macro.
- The blocks are those that CPU0 counts, with its waits. They have 256 frames. A job of CPU1 stands for 128 frames, and its share is that of these 128.
- The breaks are the recorded ones, which the sampler reads from the flash. The list for the code in RAM comes from the scenes with effects and modulators, also with stretched chops, so the scenes without them take more than the least that is possible.
- For the blocks while knobs turn, one of the four value knobs turns by one step every 20 ms, for about a second on each screen, and for 160 ms with `limit`. The check also fails if a block is late then.
- The controls prepare the scene before it plays, and the check waits for the answer of the firmware after each input and not for a fixed time. This part, the start of the scene, and the ways between the screens run without the model, because nothing is measured there. The simulated caches then get 100 ms to fill.
- In the first run, the slots for insert effects are empty, and the four LFOs of each track move nothing.

The recipe then plays the scenes again with a filter, a distortion, and an equalizer on each track, all with their defaults. These are the most expensive kinds, and the controls of the front panel put them there. The check fails for the same reasons.

The next run has one modulator of each kind on each track. Each one moves another value by 25%, and the insert slots are empty. On the sampler, three of them move the pitch, the level, and the pan of all chops.

The run after that has both. In addition, the four modulators of each track, the sampler included, move four values of its equalizer. An equalizer whose bands move is the most expensive one, so this is close to the largest load that the controls can make. A band that rests beside a moving one costs what it costs at rest.

The last run also chooses the most expensive settings that the controls reach. The filters of the first slot and of both synthesizers have 24 dB per octave, and the distortion is a sine fold with a bias and a tone. The first middle band of each EQ is a bell with 12 dB per octave, and the modulators move the frequencies of its bands. Every effect has a mix of 50%. All 16 chops of the sampler play with `Free` at about three times their length and at the highest pitch, so they read 2 samples for each frame, which is the most that a stretched chop may read (Section 4.2.6 of `docs/design/engine.md`). Their cycles have 3 ms, the shortest length, so a crossfade starts in every block. Every chop is in no choke group, so two chops sound where the notes of the demo song overlap (Section 4.2.10 of `docs/design/engine.md`). The first modulator also moves these cycles by a quarter of the range of `Cycle`. Macro 1 of the pads moves four values of their sound and four of their equalizer. After the pages of the effects, the check arms this track on the overview and turns the macro.

- The model was up to 5% too low on CPU0, so a block can need more on the unit than the recipe prints. With two voices of the sampler, a block with turning knobs needed up to about 93% by the model, and would need about 98% with this error (calculated for commit `7bd9b1e75`). No build with these settings has been timed on the unit.
- While knobs turn, the second voice of the sampler adds up to 5.1% of a block. The same image was compared with all chops in one choke group and in none (calculated by the same model, on 2026-12-31).
- This run is not the worst case of the sampler, in which two stretched chops and the tail of a third one sound together. Section 4.2.10 of `docs/design/engine.md` gives the shares for this case. After a late block, the sampler loses its second voice before the pads lose one.
- The place where the linker puts each function changes the figures by a few percent of a block. One commit gives the same image everywhere (Section 3.4 of `docs/design/device-toolchain.md`), so the place of the build does not change them.
- A mix of an effect at 100% costs nothing that this run can show.
- The loop of the filters with 6 and 24 dB per octave runs from RAM, because without it the slowest block of scene 2 took 7% of a block more (calculated by the same model in an earlier build).
- A picture that is late stops for the water (Section 3.4 of `docs/design/interface-code.md`).
- The check presses OCT+ for the second page of a sound, so the modulators move the sampler, and the last run makes the filters of the synthesizers steep.
- Scene 2 has the highest mean in every run. CPU0 decides there, because it plays the drums and the breaks and mixes the tracks.
- The demo song uses two simple synthesizer sounds. The songs of the benchmark load CPU1 much more (Section 5.6 of `docs/design/benchmark.md`).

#### The Reverb on Each Core

The reverb runs on CPU1 (PROP-20). Two images that differ only in the core of the reverb and in the code in RAM were compared in all runs above, when the sampler had one voice (calculated by the same model, on 2026-12-31):

- With the reverb on CPU1, CPU0 waits in many blocks, because CPU1 finishes last. The block therefore does not get shorter by all of the time that the reverb took. In scene 1, the mean block changes by at most 0.5% of a block in every run, in both directions. The slowest block of every scene still gets shorter, by 1.6% to 7.9% of a block.
- The mean block of scene 2 gains most in every run. There CPU0 has the most to do, and the blocks come closest to their end.
- Further work of CPU0 fits into the wait, but further work of CPU1 makes each of these blocks longer.
- The model lets both cores load missing lines at the same time (see the end of this section). The reverb runs beside the drums and the sampler, so this error could hide a cost. The songs of the test build showed none on the unit, and their slowest blocks became shorter by 8.4% to 9.7% of a block (measured on 2026-12-30, Section 2.5.14 of `docs/research/hardware.md`). They have no insert effects, so the scenes with effects are not measured on the unit.

#### The Slowest Block

The slowest block is the one in which a bar begins, because the notes of all tracks then start together. How slow it is depends on where in the block the bar begins. A block lasts 15.319 pulses at the 165 BPM of the song, so a bar lasts 250.669 blocks and three bars last 752.006 (calculated). Each group of three bars therefore repeats the same places.

The following values are those of scene 2 with the most expensive setup while knobs turn, in an earlier build (calculated by the model):

| Place of the bar in its block | Time of the slowest block |
| --- | --- |
| At the start | 91.5% to 95.9% |
| After a third | 85.0% to 90.9% |
| After two thirds | 80.6% to 86.8% |
| At the end of the block before | 81.2% to 84.9%, with the rest of the time in the next block |

Whether a bar can begin exactly with a block depends on the part of a pulse that the clock has left when the song starts. It must be at most 0.082 of a pulse for the third bar. This part follows from the number of blocks since power-on, because the clock runs from the first block on. Without a choice, the slowest block on the overview was between 80.9% and 92.9% in six runs that differed only in the time of the start.

- The check takes the number of blocks from the count that the runner keeps from outside (Section 8), and presses the key of the scene in a block from which the part is small enough. The song started in the planned block in 10 of 10 runs that differed only in the time of the start (read from the RAM of the emulator).
- Each part of the measurement then comes at such a third bar. In six runs of `just check-device-scene limit` on an earlier build that differed only in the time of the start, the slowest block took 89.5% to 91.6% without a knob and 90.6% to 93.8% on the page of the drum kit.
- This makes the figures repeatable, but it does not find the largest value of all. The notes and the turns of the knobs differ from bar to bar. A longer run of an earlier version of the check, which did not aim at a bar, found 95.1% on the page of the drum kit, where the check now finds 93.8% in the same image.
- `limit` measures one screen of one scene. A change that makes only another scene, a page of an effect, the way back to the overview, the overview with turning knobs, or a turning macro slower is noticed only by the daily check.
- The tempo of the song and the length of a block are constants of the check. A change of either one needs a change there, or the check misses the slowest block without a message.

#### The Model Against the Unit

The model was compared with the only measurement of this kind, the silent test build of commit `520f8086`, which had all of its code in the flash (Section 2.4 of `docs/research/hardware.md`):

| State of the song | Mean block, model | Mean block, on the unit (measured) | Model divided by unit (calculated) |
| --- | --- | --- | --- |
| Stopped | 64% | 67% | 0.95 |
| Scene 1, key 15 | 174% | 93% | 1.87 |
| Scene 2, key 17 | 188% | Up to 105% | At least 1.79 |

- For that build the model is far too high while the song plays. Its cache drops all lines of a loop that is a little too large for it, and the cache of the chip seems to keep some of them (inferred).
- The model lets both cores load missing lines at the same time without a wait for each other. On the unit, both can lose more time when they miss lines at once (Section 2.5.13 of `docs/research/hardware.md`).
- For code in RAM the error is small and has the other sign. The model was 1% to 5% too low on CPU0 for the songs of the real engine (Section 5.6 of `docs/design/benchmark.md`).
- Every other screen, and playing on the keys while the song runs, was left out.

### 8.3. First Try With Sound

This list is for the owner, for the first session with the release build. The owner writes the build with `just flash vave-firmware` in a plain terminal window and answers its questions (Section 7.1 of `docs/design/flash-gate.md`), or approves in the chat that the coordinating agent writes it with `just flash-approved` (OD-223). No bootstrap session comes before it (owner decision, Section 5.2 of `docs/design/device-access.md`). If the build misbehaves, REC held at power-on leads to download mode. Before the first sound, nothing is in the jack, so the unit plays through its built-in speaker. No headphones or other speakers are connected in that session (Section 4 of `docs/design/device-access.md`). Turn MASTER down before the start, and then up slowly.

What to try:

- [ ] PLAY starts scene 1, and PLAY stops it. Does it click or go on sounding?
- [ ] The black keys 7 to 10, counted from the left, start the four scenes at the next bar. Black key 11 plays a fill while it is held.
- [ ] Each group of four white keys starts the clips of one track: the drums, the breaks, the bass, and the pads. A second press takes back a start that waits.
- [ ] The knobs 1 to 4 set the levels of the tracks. MASTER sets the volume.
- [ ] With nothing in the jack, sounds that are panned hard to the right are as loud from the speaker as those panned hard to the left. If the speaker loses them, the pin of the switch cannot be trusted, because the output is then stereo without a plug.
- [ ] Black key 2 opens the mixer. SELECT picks the row for the knobs. The four white keys of a track are mute, solo, and the throws into the delay and the reverb.
- [ ] SELECT chooses a track on the overview, and a tap on EDIT opens it. Play it on the keys, while the song is stopped and while it runs. Does the sound come at once? OCT- and OCT+ shift the keys of the bass and the pads.
- [ ] REC on the overview arms the selected track (OD-204). All keys then play only this track, also over a running song. REC again or HOME ends it.
- [ ] Open the bass with EDIT and press REC, then PLAY. Four clicks count in, and then what you play goes into the clip. REC ends the take, and GLO with OCT- takes all of it back. Are the clicks loud enough, and do the notes lie where you played them? GLO with REC opens the settings.
- [ ] ENV on the bass or the pads, then the knobs. Do you hear each change?
- [ ] On the first screen of the drums, choose a hit with a key or SELECT. Turn PRESETS for its type and ALGORITHM for its engine. Does each sound come at once, and does it fit its type? Judge the sounds of FM and Noise above all, because nobody has judged them yet. Hold GLO and tap OCT- to bring the old sound back.
- [ ] On a page of the bass, hold LFO and turn a knob. Does the sound move, and does the picture show it? A turn back to 0 ends it. LFO with EDIT opens the four modulators.
- [ ] FX with a track selected opens its three effects. SELECT chooses the slot, and ALGORITHM its kind. An icon shows the kind in each slot. Knobs 1 to 3 turn the mix of the slot above them without a click, and knob 4 switches the selected slot. EDIT opens the pages with the values, and OCT- and OCT+ turn them.
- [ ] On the page of a distortion, SELECT chooses one of 8 types. Does a change of the type, or of `Tone` from 0 dB, click?
- [ ] On the page of a filter, knob 4 sets the slope to 6, 12, or 24 dB. On page 4 of the bass or the pads, knob 1 chooses one of seven filters. Does the curve fit what you hear?
- [ ] LFO with EDIT, then ALGORITHM, chooses the kind of a modulator. The LFO has a polarity and no fade-in, and random has a range, a largest step, and a repeat length.
- [ ] Hold SEQ and tap EDIT to open the steps of a clip. Tap steps in and out while the song plays. Hold a step and turn SELECT and the knobs 1 to 4 for its length, level, pan, pitch, and chance.
- [ ] The sampler plays the recorded breaks, stretched to 165 BPM. Do their kicks still ring? On the second page of a chop, does a turn of the cycle change the sound of this chop, and does the chop go on without a new start?
- [ ] EDIT on the track of the breaks opens the chop editor. Hold GLO and tap OCT- to undo, or OCT+ to redo.
- [ ] Is the picture smooth enough while each scene plays? Does the icon of the bass and the pads turn red? CPU1 has then failed, and both stay silent until the next start (Section 6.1). Do the chords of the pads become thinner? Does a sample for an effect end a break of another choke group? A late block takes a voice from the sampler or the pads until the next start, so both are signs of too much load.
- [ ] GLO with EDIT, then the knobs 1 to 4, change the tempo, the key, the mode, and the seed of the song. Choose a mode first, because each key sounds alike in the chromatic one. Do the bass and the pads follow while the song plays? GLO with OCT- takes a turn back.
- [ ] HOME leaves each screen, and GLO with HOME leads to the overview. GLO with EDIT opens the global values with the battery. A solid light marks a button to press, and one that pulses a button to hold. While you hold it, only the buttons that work with it are lit. Is that clear without this list? GLO with HOME is the only way back where the black keys do nothing, as on the screens of the drums and the breaks.

What does nothing yet:

- ARP, and in `vave-firmware` also SAVE. In `vave-firmware-store`, SAVE saves the project.
- The screen for performance effects and the three screens without a use are empty.
- PRESETS loads no presets, and ALGORITHM finds only one engine for a synthesizer. For a drum hit, both work.

What is lost when the unit is switched off, and also after a reset by the watchdog, depends on the build:

- `vave-firmware` loses everything. Each start begins with the demo song again, so write down what you want to keep.
- `vave-firmware-store` loses only what was not saved. It starts with the list of projects, or with an empty project if none is saved (Section 5.2 of `docs/design/interface.md`). The demo song plays only if the driver of the flash has found a fault at the start, and then nothing can be saved.

If the sound stops and the lights go out, the firmware has crashed. It starts again by itself after about 8 s. If a short piece of sound repeats and the unit does not react, wait for up to about 10 s. Switch it off after that.

## 9. Open Questions

1. Does the unit protect its battery when the count falls, and at which count does it stop? The sources that were searched do not say.
2. How long must the unit be off until RAM loses the boot record?
3. How long do a block and a step take on the unit? The load report of the test build answers it.
4. Answered: the interface shows the battery and warns when it is low (OD-194).
5. What does the first byte `A6` of the command `D0` do, and does this panel need it?
6. Does the pulse look soft on the unit, and which of the steady lights of the test build flicker (Section 5.1)?
7. How long are the edges at the shift registers on the unit, and does each column show and read only its own keys and lights (Section 5.2)? Section 8.1 checks the second part.
8. What does bit 3 of `0x13100` do? Every source sets it.
9. For the owner: may CPU0 create lost tracks anew after a hold of CPU1 that reads back, and which two tracks should go on (Section 6.2)?

## 10. Security Considerations

The threat is a faulty build, and physical access is out of scope. `panel_setup.rs` contains unsafe code for the three registers of Section 4.2, `panel_lines.rs` for the ports and the converter of the panel, and `ram_code.rs` for the copy of the code in RAM and for reading the four registers of its windows. They, `scanner.rs`, `lights.rs` of `vave-app`, and the limit of the audible build in `crates/vave-app/src/limit.rs` with its export in `lib.rs` are on the dependency list. `vave-app` and `vave-panel` hold no unsafe code. The packets of the panel come from the interrupt, and `from_packet` refuses every number that names no control.

`vave-panel` has the licence MPL-2.0 of its source (Section 2 of `docs/research/prior-art.md`). It is a crate of its own so that this licence covers no other file.

The remaining risk of the display is a wrong command that no emulator models. The start-up is therefore compared with its source, and none of its commands programs permanent memory.

## 11. Operational Considerations

Neither crate has a Cargo feature. Both build for `pi32v2-none` and for the host. `App::new` panics if its storage is used twice, which only a fault in the firmware can cause. The watchdog then resets the unit.

If the display stays dark while the status message arrives, the byte `dd` of the message tells whether the display has answered. SPI1 only sends, so a display that shows nothing can still count as working.

## 12. References

Files without a date were read on 2026-12-24 and 2026-12-25.

- [BSP-INIT], [BSP-SPI] felucca-bsp at c29b169, `boards/fm1/fm1_lcd_init.h`, and `boards/fm1/fm1_lcd.h` with `boards/fm1/fm1_lcd_hw.h`, <https://github.com/hugelton/felucca-bsp>.
- [74HC595] Nexperia, "74HC595 and 74HCT595", data sheet, Rev. 9, 28 February 2017, read 2026-12-27 in a copy, <https://pdf.datasheet.support/76dd8f34/nexperia/74HCT595PW,118.html>.
- [BSP-AUDIO] fm1-rust at d498a7d, `fm1/src/audio.rs` and `wl82-hal/src/alnk.rs`, <https://github.com/fm1-rust/fm1-rust>.
- [BSP-INPUT] felucca-bsp at 5e54988, `boards/fm1/fm1_input.h`, read 2026-12-27, <https://github.com/hugelton/felucca-bsp>.
- [BSP-PANEL] fm1-rust at d498a7d, `fm1/src/panel/controls.rs`, <https://github.com/fm1-rust/fm1-rust>.
- [CS4344] Cirrus Logic, "CS4344/5/8", data sheet, DS613F2, July 2013, Section 4.5.2, read 2026-12-29 in a copy, <https://manualsdir.com/manuals/466283/cirrus-logic-cs4348-cs4345-cs4344.html?page=15>.
- [HAL-GPIO], [HAL-SPI] fm1-rust at d498a7d, `fm1/src/gpio.rs`, and `wl82-hal/src/spi.rs`.
- [SN74HC595] Texas Instruments, "SN74HC595", data sheet, SCLS041J, October 2021, read 2026-12-27, <https://www.ti.com/document-viewer/SN74HC595/datasheet>.
- [ST7789V] Sitronix, "ST7789V", data sheet, version 1.6, Section 9.2.21, September 2017, <https://www.crystalfontz.com/controllers/uploaded/ST7789V_SPEC_V1.6.pdf>.
- [ST7789P3] Sitronix, "ST7789P3", data sheet, version 0.1, Section 9.2.21, March 2022, <https://files.waveshare.com/wiki/common/ST7789P3.pdf>.
- [TUYA] TuyaOpen at 606fd12, `src/components/peripherals/display/tdd_display/src/spi/tdd_disp_spi_st7789.c`, <https://github.com/tuya/TuyaOpen>.
