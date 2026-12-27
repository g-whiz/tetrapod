# Interface Code and Its Image for the Emulator

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-27 |
| Applies to | The crates `vave-canvas`, `vave-ui`, `vave-demo`, and `vave-web`, the image `vave-prototype`, and the two pages |

## Abstract

The crate `vave-ui` turns presses and turns of the controls into changes of a song, and the song into pictures and lights. The image `vave-prototype` runs this crate with simple sounds, so that the owner can try the interface in the web version of the emulator. The firmware runs the same crate on the unit (`docs/design/instrument.md`). A page of this project runs the same source without the emulator, also on a phone. This document specifies the parts of the crate, how it draws, what keeps the image away from the unit, and the two pages.

## 1. Introduction

`docs/design/interface.md` plans the screens and what each control does. This document covers only the code. Everything here is a proposal, except these points, which the owner decided on 2026-12-24:

- The interface can be tried in the emulator.
- The palette.
- Larger shapes are rounded, and the notes in the step editors are rectangles.
- The icons of the drums.
- The page of the simulation is published.

On 2026-12-26 the owner also decided that the page of the emulator is published: "You can make both public on gh pages. Exposing the firmware image is totally fine".

The font Rubik was shown to the owner, who did not object. That is not a decision.

## 2. Terminology

- session: The song, the sequencer, and the mixer, which the interface changes.
- strip: Eight rows of the display, which hold 8 tiles.
- step: The part of a picture that is drawn at once, at most 4 tiles.
- coverage: How much of a pixel a shape covers.
- page: The files that a browser loads. Section 5 tells the two pages apart.

## 3. The Crate `vave-ui`

| Part | Content |
| --- | --- |
| `Interface` | The present screen, the held controls, and the notes that wait for a second tap. It takes an `Event` with its time and changes the session. |
| `Session` | The song, its history, and the sequencer of `vave-seq`, a mixer, the peaks of the tracks, the breaks, and the 16 chops |
| `Shown` | What the display shows, as numbers: the counts of changes, and the parts that move by themselves |
| `Picture` | Goes through the strips that can differ and passes on only the regions that changed |
| `canvas` | The crate `vave-canvas` with the two fonts. It holds the only functions that write pixels: rectangle, rounded rectangle, frame, part of a frame, rectangle with a place in sixteenths of a pixel, lines of a waveform, icon, and text |
| `Lights` | Which controls are lit |

A key that holds a note changes this note only while the editor that it was pressed in stays open. When an editor opens or moves to another page, the keys that are down only sound until they go up. A short press removes a note only if nothing else happened meanwhile. A turn of a knob, a press of any button, or another screen at the release each keep the note, whichever control goes up first. A black key keeps a held step of drums or a break, too, because it has no function in that editor. In a melody each key is a note of its own, so a short press of two keys removes both notes.

On the overview, the key of a clip with notes is lit, and that of an empty clip is dark. The key of a clip that plays flashes, and pressing it ends the clip at the next bar. While playback runs, a second press before the bar takes a waiting launch or a waiting end back. These points are proposals:

- A playing clip flashes with the beat of its clip.
- A clip that waits for its launch or its end flashes twice as fast, and the display shows it with the same flash.
- An end always waits for a full bar. `vave-seq` has one launch quantization for launches and ends. The interface leaves it at one bar, so this holds until a finer quantization can be set. Then `vave-seq` needs a command for an end that ignores it.

These controls lead from screen to screen:

| Control | Function |
| --- | --- |
| HOME, tapped | Goes one level up: from the editor of a chop to the grid, and from every other screen to the overview. It does nothing on the overview, because the list of projects does not exist. |
| HOME, held for 350 ms | Leads to the overview |
| EDIT, when it goes up | Goes one level down, into the clip or chop whose key was held, or else into the selected track or chop. It does nothing where no screen lies below. |
| EDIT with OCT- or OCT+ | Takes back a step, or does it again. EDIT then opens nothing. |
| OCT- and OCT+ | Turn the pages of a step editor, and change the octave of a synthesizer on its track |

In a melody, OCT- and OCT+ turn the pages, so PRESETS changes the octave of the keys while no note is held (proposal).

The undo covers notes, the lengths of clips, and chops. It covers neither the mixer nor launches (proposal). A step lasts while any key is down. With every key up, it lasts while one knob turns without a pause of 1 s. A note that a single tap removes after the wait for a second one is a step of its own. An undo in a step editor opens the clip that it changed, and one in the editor of a chop opens that chop. `Session::edit` goes past the undo and empties it, which the demo song needs.

`Interface::handle` applies an undo at once, and does not wait for a quiet block. Section 6.3 of `docs/design/sequencer.md` gives the cycles and proposes a queue, which does not exist.

The interface has no clock. Each call gets the time in milliseconds, so a test can state exactly when a key was pressed. A second tap counts within 250 ms, which one constant sets.

The memory holds one strip and a checksum for each tile of 30 by 8 pixels, and no whole picture. A shape is drawn once for each strip that it touches, so every function computes a pixel from its place on the display and never from the strip. A test compares pictures drawn with different strips. It also compares the checksums of 12 pictures with stored ones, so a change of what a screen shows needs new checksums, and somebody looks at the new picture first.

All colours are in the module `theme`, with names for their purpose. No other module names a colour value or writes a pixel. Icons and characters are tables with 4 bits of coverage for each pixel. The characters are pictures of Rubik 2.300 in two sizes, under the SIL Open Font License 1.1 [RUBIK].

`just interface-shapes` draws these tables from the font in `assets/rubik/`, which the page uses, too. `just check` compares them with the committed ones. The script pins Pillow 11.3.0, because Pillow 12.0.0 and 13.0.0 contain FreeType 2.14, which gives many characters another width (measured).

The palette takes its dark tones, its track colours, and the ends of its pan scale from Tokyo Night (Apache-2.0) [TOKYO], and its yellow, white, and grey tones from the palette of Radix (MIT) [RADIX].

### 3.1. The Sampler

The grid shows the 16 chops, each with its number and its waveform. A white key plays its chop and selects it. EDIT opens the editor of the selected chop, or of the one whose key is held.

The editor shows the waveform with its start and its end, and above it the whole break with a frame around the visible part. The values are milliseconds from the start of the break, with up to two decimals in a close view. These controls work there:

| Control | Function |
| --- | --- |
| SELECT | Chooses the start or the end, which is then yellow |
| Knob 1 | Moves this edge by 8 columns of the display |
| Knob 2 | Moves this edge by one column |
| Knob 3 | Zooms around the chosen edge |
| Knob 4 | Scrolls the waveform, and changes neither the zoom nor the chop |
| PRESETS | Takes another break, at the same relative place |
| White keys | Play their chop and show it in the editor |

The steps of knobs 1 and 2 depend on the zoom, so a detent always moves the edge by the same distance on the display. In the closest view, a column is one sample. This and the milliseconds are proposals. A chop keeps at least 256 samples, the smallest length of `vave-engine`.

While an edge moves, the interface plays the chop again, at most every 100 ms and once after the last change.

`Interface::prepare` reads the waveforms, 505 samples in each call. The caller calls it in the time that is left until it returns `false`. The editor shows the last finished waveform until the next one is ready. The markers belong to the same view as the waveform, so both move together. A block of samples costs at most 23,284 cycles with the calibrated costs, which is 2.5% of a block of 128 frames.

### 3.2. The Time to Draw

A step either looks for the changes in one strip or draws at most 4 tiles of them. The drawing goes through three stages:

1. `Shown` is compared with that of the last step. If it is the same, the step ends. Otherwise it names the strips that can differ.
2. For each of these strips, one step goes through the shapes without drawing, which gives a checksum for each tile.
3. The next steps draw the tiles with a new checksum and pass them on.

A strip with many shapes takes several steps in stage 2, and a region in stage 3. A step begins no further shape after an estimated 80,000 cycles, and the next one goes on from there. The estimates are rough constants for each kind of shape and for each note (`Canvas::limited`), so a step may need more than twice as much. The clips are walked in parts of 16 notes, and a later step leaves out the parts that are done. If the content changes meanwhile, the strip or the region begins anew. A region is passed on only when it is complete.

If the content changes between the stages 2 and 3, the checksum no longer fits the drawn tile. The tile then loses it and is drawn again in the next round.

Every event and every change of the song or the mixer names all strips, even an event that changes nothing on the display. On the overview of the demo, such an event costs 48 to 57 steps for the 30 strips, 2.9 to 3.6 million cycles in all, and sends nothing. Only what moves by itself names fewer. The tests compare this with a search through all strips, on every screen, and a test with random events compares the display with a full drawing. A caller that puts another `Session` in the place of the old one has to call `Picture::forget`, because the counts of changes of two sessions can be equal.

When another screen opens, the drawing starts again at the top. The old screen stays below until the drawing arrives there, so the change is a wipe from the top to the bottom, and no region appears half drawn.

`just device-drawing-cost` estimates the cycles that each screen needs. The image `vave-drawing-cost` opens the overview, the mixer, and the step editors for each of the four scenes of the demo while it plays. It opens the same screens for full clips, which are clips with 128 notes on one page, and for long notes, which are 128 notes that last four pages and lie over each other. Each screen is drawn four times, 46 ms apart, and the step editors show the page that plays. It also looks at the lights of each step editor (Section 6 of `docs/design/instrument.md`). The runner counts the instructions with the calibrated costs of `just device-cost`, so the figures leave out the misses of the caches and the transfer to the display.

CPU0 has about 928,800 cycles in a block of 128 frames (calculated for 320 MHz). A step may need 20% of them, which is a proposal, because the audio needs most of a block. The recipe fails if any step needs more, and `just check-device` runs it.

The table holds estimates with the firmware profile, each for the dearest scene of the demo. A later picture is the dearest of the three after the first one. The last two columns are the slowest step with full clips and with long notes:

| Screen | Whole picture, million cycles | Later picture, million cycles | Most tiles of a later picture | Slowest step, part of a block | Full clips | Long notes |
| --- | --- | --- | --- | --- | --- | --- |
| Overview | 11.37 | 1.34 | 10 | 16.7% | 17.1% | 16.2% |
| Mixer | 4.82 | 0.17 | 4 | 11.4% | 11.4% | no estimate |
| Steps of the drums | 6.58 | 4.45 | 57 | 12.1% | 15.3% | 14.9% |
| Steps of the break | 8.02 | 4.35 | 57 | 13.2% | 18.8% | 16.8% |
| Steps of the bass | 5.37 | 2.24 | 52 | 10.3% | 15.4% | 15.4% |
| Steps of the pads | 4.98 | 2.25 | 49 | 10.7% | 15.4% | 15.4% |
| Tracks | 4.22 to 5.68 | 0.002 | 0 | 9.7 to 15.3% | no estimate | no estimate |
| Editor of a chop | 5.76 | 4.93, while it scrolls | 151 | 12.8% | no estimate | no estimate |

By the same estimate, before a strip could take several steps, the slowest step needed 25.4% of a block in the demo, 40.3% with full clips, and 97.1% with long notes. The price is work that is done twice: the whole overview of the demo needs about a quarter more cycles than before. With long notes, a picture costs up to 24 million cycles, so it appears late, and the audio does not wait for it.

A change of the screen has 90 to 149 steps in the demo. With one step in each block of 128 frames, it would take 260 to 430 ms (calculated). The firmware has blocks of 256 frames and draws as many steps as the time of a block allows (Section 6 of `docs/design/instrument.md`), and no estimate exists for that. The transfer of a whole picture takes at least 86 ms (Section 4.2 of `docs/design/instrument.md`), and with DMA it runs at the same time. Section 2.4 of `docs/research/hardware.md` has the pictures per second that the unit reached.

In a step editor, the lit column of the playhead moves by one step, which changes up to 57 tiles. That is about 20 ms of transfer and up to 4.4 million cycles for each step of the clip, which lasts 125 ms at 120 BPM.

The firmware builds `vave-canvas` at `opt-level = 3` and `vave-ui` at `"s"`. These estimates from the image `vave-drawing-cost` show what this costs in the first scene. They come from an earlier version, in which one step could both look for changes and draw them:

| Level 3 for | Size, bytes | Whole overview, million cycles | Slowest step, part of a block |
| --- | --- | --- | --- |
| Neither | 264,584 | 13.91 | 49.7% |
| `vave-canvas` | 267,588 | 10.97 | 39.6% |
| Both | 285,816 | 8.83 | 31.3% |

Most of the gain in `vave-canvas` comes from the soft edges in `Canvas::rounded`, where level 3 puts the small functions for one pixel into the loop.

## 4. The Image `vave-prototype`

The image runs the `App` of `vave-app`, as the firmware does (Section 3 of `docs/design/instrument.md`), and adds the notice on its first screen and lines in the log. One core renders the sound and draws. The main loop hands over a finished block of 256 frames, renders the next one, and uses the time that is left to draw one step of a picture after another. An interrupt scans the panel every 200 us with the same source file as the firmware (Section 5 of `docs/design/instrument.md`). The lights and the handling of a full queue are therefore the same too. When a block comes late, the image writes a line to the log and takes one voice from the pads.

The crate `vave-demo` makes the sounds. The bass and the pads use the synthesizer of `vave-engine`. The drums are placeholders of a sine and noise. Two breaks of 2 bars are computed from such hits at the start, with an echo for the room, and coded with 3 bits for each sample. The sampler of `vave-engine` plays them. The repository and the image therefore hold no recording. The breaks take 49 KB of RAM.

The image is for the emulator only. It has no recovery core, starts no watchdog, and does not switch the clock. These things keep it away from the unit:

- Its first screen says that it must never be flashed, and stays until a key or a knob is used.
- `device-package`, `flash-check`, and `flash` accept only `vave-firmware` and `vave-firmware-test`.
- The check of a package rejects an application that holds the address of the log register, whatever name the file and the package have (Section 4.3 of `docs/design/flash-gate.md`). This image writes its log there.
- The pages offer no package of it. The page of the emulator holds the plain image, and the check of a package rejects that file because it does not name the FM-1. M-Flasher 0.13.0 does not accept it as a package, because its header has a wrong CRC, or as a full backup, because it is too short. It does not accept it as a bootloader either.

`just check-device-prototype` plays a script on the image: it starts clips and the whole song, and expects sound in both channels, no gap as long as a block in the song, and a new screen after the keys that open one. A clip of drums and the song must reach 3,000 of 32,768, a new screen must differ in more than a tenth of its pixels, and at most 8 of 32,768 counts as silence. These limits are choices of this project. The script takes more than 30 s of emulated time. It does not judge how the image sounds or looks.

These points do not stop a person who makes a package of the plain image with another tool. `check-device-self-test` packs the image in a form that only an emulator reads, to show that the check rejects such a package too.

## 5. The Pages

### 5.1. The Page of the Emulator

`just emulator-page` builds a page with this image and serves it on 127.0.0.1. The page's own files are in `tools/emulator-page/`. The page uses the emulator, the drawing of the front panel, and the audio thread of fm1-emu, from the commit that the emulator runner pins. The commit identifies all its files. `worklet.patch` lets the audio thread start the plain image, so the page needs no package. `panel.patch` removes the name of another firmware from the drawing of the front panel.

The decoder of fm1-emu has 2916 classes of instructions, and a list of observed instructions in each. When an instruction fits several classes, the one whose list holds it wins. Some lists come from disassemblies of the firmware of the manufacturer, so `scripts/emulator-page` empties them all. `decoder.patch` replaces them with one rule: the classes that push or pop one register take only the register fields 3 and 4. The fields name the registers from r3 down or from r4 up, and only these two name a single one (`fm1-isa/src/pi32v2_table.rs` in fm1-emu). Only the emulator of this page is changed. The emulator that checks the device images stays as it is.

These comparisons with the unchanged emulator were made on 2026-12-26:

- At each of the 164,504 even offsets of the image, both decode the same class. Without the rule, 160 offsets differ. All 65,536 instructions of one 16-bit word decode the same too.
- A script of 970 inputs with all keys, buttons, and knobs ran for 120 s of the emulated time at 160 MHz and at 200 MHz while scenes played. Every 8 blocks of 128 frames, it took digests of the registers of both cores, the memory, the log, the counts of instructions and cycles, the picture, and the lights. It also took one of the whole sound. All were equal.
- Of the 123,174 instructions in the lists, 341 decode to another class of the same length. The image holds none of them. Each ran with four sets of registers in both emulators, and the registers, the flags, and the memory were equal.

The page of fm1-emu itself is not used. It asks another server for firmware, loads its 3D view from another server, and lists the firmware of others. It also keeps the first image that it ran in the browser, so a visitor would not get a newer one.

| File | Purpose |
| --- | --- |
| `fm1_web.wasm` | The emulator and the drawing of the front panel |
| `worklet.js` | Runs the emulator in the audio thread, which paces it |
| `main.js` | The controls, the display, and the measured load of the emulator |
| `vave-emulator-only.bin` | The plain image `vave-prototype` |
| `index.html`, `style.css` | The page |
| `licences.txt`, `gpl-3.0.txt` | The licences of the parts and of the page |

- The page says that the image is only for the emulator and must never be flashed.
- A policy in `index.html` lets the browser load scripts and data only from the page's own address. The page stores nothing and opens no file of the visitor.
- `scripts/emulator-page` checks the files as `scripts/interface-page` does (Section 5.2). It also fails if `licences.txt` does not name a crate of the emulator or of the image, or if the decoder still holds a list.
- Both WebAssembly modules are built with the same pinned release of Rust.

A control is held by a click with Shift and released by another click or by Esc. On the computer's keyboard, a key is held as long as it is pressed. The keys F3 to B3, F#5, and G5, the four knobs, and MASTER have no key on the keyboard, so they need the mouse or touch.

The page starts at 160 MHz and also offers 200 MHz. This table compares both with 120 MHz while a scene plays. The columns for the image come from the emulated processor and are the same on every computer. The last column is the measured processor time as a share of one core of a desktop computer (Core i7-12650H, Node, 16 threads), on which other programs ran too. Its two values at 160 and 200 MHz come from two runs of 8 s each, at a load average of about 20. Two earlier runs at a load average of 34 to 39 needed 145 % and 157 % at 160 MHz, and 201 % and 176 % at 200 MHz. The value at 120 MHz comes from one run.

| Clock | Cycles that the image uses | Pictures per second | Late blocks of sound | Emulator |
| --- | --- | --- | --- | --- |
| 120 MHz | 99 % | 15 | 0 | 69 % |
| 160 MHz | 91 % | 29 | 0 | 75 % and 105 % |
| 200 MHz | 80 % | 32 | 0 | 121 % and 123 % |

At 120 MHz, the image has almost no time left and draws about half as many pictures as at 160 MHz. At 200 MHz, it draws a few more than at 160 MHz, but the emulator needs more of the computer.

### 5.2. The Page of the Simulation

`just interface-page` builds a page of this project and serves it on 127.0.0.1. The page runs no emulator and holds no firmware. The crate `vave-web` compiles `vave-ui`, `vave-seq`, and the sounds of `vave-demo` to WebAssembly, so the page plays and draws with the same source as the image. It leaves out the drivers, the timing of the chip, and its limits.

The emulator was the first plan for this page. It can start the plain image without a package, but it is too slow for a phone. The table shows the measured processor time as a share of one core of a desktop computer (Core i7-12650H, Node, load average 46 to 61 on 16 threads).

| Case | Emulator at 200 MHz | Simulation |
| --- | --- | --- |
| Stopped | 120 % | 2.5 % |
| The clips of a scene play | 122 % | 3.9 % |

| File | Purpose |
| --- | --- |
| `vave_web.wasm` | The interface and the sounds |
| `worklet.js` | Runs the module in the audio thread, which paces it, and sends pictures and lights to the page |
| `main.js` | The controls, the display, and the comparison of the rendered sound with the clock |
| `load.js` | Says so when `main.js` does not load or cannot run |
| `index.html`, `style.css` | The page |
| `rubik.ttf` | The font of the page |
| `licences.txt`, `gpl-3.0.txt` | The licences of the parts and of the page |

- After each block of 128 frames, the module does 16 steps of a picture, so no block waits for a whole picture.
- A control is down as long as a finger, a key of the computer, or the latch holds it. Hold latches the next control that is tapped, and a click with Shift does the same. A tap releases it.
- The button Start is disabled and says that the page loads until `main.js` can handle it, and again while the module loads after a press. If `main.js` does not load, the page says so.
- When the sound runs at less than 97 % of its speed for two seconds, the page says so with the measured share.
- When the system stops the sound while the page shows, the page releases all controls and says so. The next touch or key resumes the sound.
- The page prevents zooming with two fingers on the controls. After a zoom in the text, two fingers anywhere zoom out again.
- On a telephone on its side, the display takes the full height, and the controls stand beside it.
- A policy in `index.html` lets the browser load scripts, fonts, and data only from the page's own address. The page stores nothing.
- `scripts/interface-page` fails if the page holds another file than those of the table, or if a file names a directory, the host, or the user of the computer that built it. It also fails if the WebAssembly names the directory of a crate and `licences.txt` does not name this crate with its version. This finds crates of the standard library too, but only those that leave such a name.
- The page links the commit from which it was built. `just interface-page-publishable` builds it only from a clean commit on `origin/main`. `just interface-page-self-test` checks this with stand-ins for Cargo and `rustup`.
- The build uses one pinned release of Rust, so its output and the licences of the parts stay the same.

### 5.3. Publishing

The workflow `.github/workflows/pages.yml` publishes both pages on GitHub Pages, where everyone can see them. The simulation is at the root of the site, and the emulator is in `emulator/`. Each page links to the other, and these links work only on the site. The workflow starts only by hand and only on `main`. It needs the full hash of the commit that was reviewed for publishing, and its first job fails if the run is for another commit. This job then builds the pages with `just pages-publishable` and uploads the files. Its second job may publish, so it checks out nothing and runs no code of the repository. `just check-workflow-pins` accepts the permissions `pages: write` and `id-token: write` in this job and nowhere else. In return, it requires that the workflow starts only by hand, that this job names the environment `github-pages`, and that every step of it uses `actions/deploy-pages`.

The repository on GitHub needs these two settings, which only a person with access to its settings changes:

- Pages is on, and its source is GitHub Actions.
- The environment `github-pages` exists, and its deployment branches are limited to the branch `main`.

`just interface-page-publish COMMIT` takes the reviewed commit and passes it to the workflow. It starts nothing if `main` is another commit. It reads both settings, and also starts nothing if one of them is different or cannot be read. When the run appears, the recipe compares its commit with the `main` that it checked, and cancels the run if they differ. If no run appears within a minute, or if its commit cannot be read, the recipe fails and says that a person has to look at the runs on GitHub. `just publish-page-self-test` checks this with a stand-in for `gh`, and `just page-files-self-test` tests the check of the files.

These conditions hold for every page that is published:

- It holds no recordings, and nothing that is made from them, such as pictures of waveforms.
- It holds no code of the manufacturer and no package that a person could install on a device.
- `licences.txt` names every part that is the work of others, with its licence.
- It names no person, computer, or directory.
- It sends no request to another server.
- It has passed a review of these points since its last change.

## 6. Open Questions

1. How much of one core the interface needs on the unit is not known. The emulator counts one cycle for each instruction, and the chip needs more. In a first test on the unit, the simple sounds took 2.1 to 2.4 times this plain count. They left nearly no time for drawing while a song played (Section 2.4 of `docs/research/hardware.md`).
2. The projects, the question about unsaved changes, the values of the synthesizer, and the editor of the drum kit are planned and not built. The sampler has no levels, envelopes, or modes on the screen yet.
3. The speed of the simulation on a real phone is not measured.

## 7. Changes for the Real Firmware

These points came up in the review of the first version. They are recorded here and not built.

- The interface changes the session directly, also in the present firmware, where one main loop on CPU0 runs the interface and renders the sound. Only when the engine renders on CPU1, as Section 6.1 of `docs/design/architecture.md` proposes, do changes for the engine have to go there as commands, and its state has to come back as a snapshot.
- The values of the mixer are in this crate. They belong to the engine or to the project.
- Each track has a fixed instrument. A project will choose it.
- The editors expect steps of a sixteenth and notes with a number. `vave-seq` also has other step lengths and degrees of a scale.

## 8. Security Considerations

The threat is a flash write of this image by mistake, because a unit without the recovery functions may not come back. Section 4 lists what prevents it. An agent that acts against the rules of `docs/design/device-access.md` is out of scope. `vave-ui` holds no unsafe code and has no build script. Its events come from the panel and not from outside the device.

Samples stay out of the repository, and this image has none. An image with samples may not be uploaded either.

## 9. Operational Considerations

- `vave-canvas` and `vave-ui` have no Cargo features. `vave-canvas` uses only `core`. `vave-ui` uses it, `vave-engine`, `vave-mod`, and `vave-seq`. Both run on the host and on the target.
- `vave-firmware` has the feature `emulator-prototype`, which is off by default and builds the binaries `vave-prototype` and `vave-drawing-cost`.
- `vave-demo` and `vave-web` have no Cargo features. `vave-web` uses the standard library and runs in a browser and on the host.
- A full song refuses a new note. The interface keeps the song as it is, and a flag tells the caller.
- If the browser cannot emulate the image in real time, the sound breaks up, and the page says so. At 160 MHz the emulator needs less of the computer than at 200 MHz, and the page offers both. At 120 MHz the image itself has almost no time left (Section 5.1).

## 10. References

- [RADIX] The palette of Radix, the repository `radix-ui/colors` on GitHub, read on 2026-12-24.
- [RUBIK] Rubik, version 2.300, read on 2026-12-24, <https://github.com/googlefonts/rubik>.
- [TOKYO] Tokyo Night, read on 2026-12-24, <https://github.com/folke/tokyonight.nvim>.
