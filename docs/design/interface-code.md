# Interface Code and Its Image for the Emulator

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-24 |
| Applies to | The crate `vave-ui`, the image `vave-prototype`, and the page that runs it in a browser |

## Abstract

The crate `vave-ui` turns presses and turns of the controls into changes of a song, and the song into pictures and lights. The image `vave-prototype` runs this crate with simple sounds, so that the owner can try the interface in the web version of the emulator. This document specifies the parts of the crate, how it draws, and what keeps the image away from the unit.

## 1. Introduction

The screens and what each control does are planned on the branch `feature/interface-design`. This document covers only the code. Everything here is a proposal, except that the owner decided on 2026-12-24 that the interface can be tried in the emulator, and chose the palette.

## 2. Terminology

- session: The song, the sequencer, and the mixer, which the interface changes.
- strip: Eight rows of the display, the part that is drawn at once.
- coverage: How much of a pixel a shape covers.
- page: The web version of fm1-emu, built from the commit that the emulator runner pins.

## 3. The Crate `vave-ui`

| Part | Content |
| --- | --- |
| `Interface` | The present screen, the held controls, and the notes that wait for a second tap. It takes an `Event` with its time and changes the session. |
| `Session` | The song and the sequencer of `vave-seq`, a mixer, and the peaks of the tracks |
| `Picture` | Goes through the 30 strips and passes on only the regions that changed |
| `canvas` | The only functions that write pixels: rectangle, rounded rectangle, frame, part of a frame, triangle, icon, and text |
| `Lights` | Which controls are lit |

The interface has no clock. Each call gets the time in milliseconds, so a test can state exactly when a key was pressed. A second tap counts within 250 ms, which one constant sets.

The memory holds one strip and a checksum for each tile of 30 by 8 pixels, and no whole picture. A shape is drawn once for each strip that it touches, so every function computes a pixel from its place on the display and never from the strip. A test compares pictures drawn with different strips.

All colours are in the module `theme`, with names for their purpose. No other module names a colour value or writes a pixel. Icons and characters are tables with 2 bits of coverage for each pixel. The characters come from GNU Unifont, which is under the GPL-2.0-or-later with a font exception, and also under the SIL Open Font License 1.1 [UNIFONT].

The palette takes its dark tones, its track colours, and the ends of its pan scale from Tokyo Night (Apache-2.0) [TOKYO], and its yellow, white, and grey tones from the palette of Radix (MIT) [RADIX].

`vave-seq` got one command for the interface, which takes a waiting launch back.

## 4. The Image `vave-prototype`

One core renders the sound and draws. The main loop hands over a finished block of 256 frames, renders the next one, and uses the time that is left for one strip after another. An interrupt scans the panel every 200 us, half as often as the board support crate recommends, because the emulator has to emulate each scan. When a block comes late, the image writes a line to the log and takes one voice from the pads.

The bass and the pads use the synthesizer of `vave-engine`. Drums and breaks are placeholders of a sine and noise, so the image contains no samples.

The image is for the emulator only. It has no recovery core, starts no watchdog, and does not switch the clock. These things keep it away from the unit:

- Its first screen says that it must never be flashed.
- `device-package`, `flash-check`, and `flash` accept only `vave-firmware` and `vave-firmware-test`.
- Its package names the product `EMULATOR`. M-Flasher installs only a package that names the connected model (Section 4.1 of `docs/design/flash-gate.md`).
- The CRCs of the package's list and of its `flash.bin` are wrong, and its application is scrambled with another key than that of the chip. The emulator checks neither CRC and reads the key from the package.

Nobody has tried to install the package, so the last two points are not shown to stop an installer.

## 5. The Page

`just emulator-page` builds the page and serves it on 127.0.0.1. The commit identifies all files of the emulator, and Cargo checks its crates against their published checksums. The server sends the header `connect-src 'self'`, so the browser neither loads other firmware nor sends the image anywhere. The list of the page holds only this image.

A control is held by a click with Shift and released by another click or by Esc. On the computer's keyboard, a key is held as long as it is pressed. The keys F3 to B3 and the four knobs have no key on the keyboard, so they need the mouse.

## 6. Open Questions

1. How much of one core the interface needs on the unit is not known. The emulator counts one cycle for each instruction, and the chip needs more.
2. The rounded shapes with smoothed edges and another font are planned and not built.
3. The projects, the question about unsaved changes, and the editors of the sampler and the drum kit are planned and not built.

## 7. Security Considerations

The threat is a flash write of this image by mistake, because a unit without the recovery functions may not come back. Section 4 lists what prevents it. An agent that acts against the rules of `docs/design/device-access.md` is out of scope. `vave-ui` holds no unsafe code and has no build script. Its events come from the panel and not from outside the device.

Samples stay out of the repository, and this image has none. An image with samples may not be uploaded either.

## 8. Operational Considerations

- `vave-ui` has no Cargo features. It uses `core`, `vave-mod`, and `vave-seq`, and runs on the host and on the target.
- `vave-firmware` has the feature `emulator-prototype`, which is off by default and builds the binary `vave-prototype`.
- A full song refuses a new note. The interface keeps the song as it is, and a flag tells the caller.
- If the browser cannot emulate the image in real time, the sound breaks up. Another clock can be chosen in the page. At 120 MHz the image itself is too slow, and at 160 MHz it is not (measured in the emulator).

## 9. References

- [RADIX] The palette of Radix, the repository `radix-ui/colors` on GitHub, read on 2026-12-24.
- [TOKYO] Tokyo Night, read on 2026-12-24, <https://github.com/folke/tokyonight.nvim>.
- [UNIFONT] GNU Unifont, licence section, read on 2026-12-24, <https://unifoundry.com/unifont/>.
