# Prior Art

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-27 |
| Applies to | Existing FM-1 firmware, and audio code that this project could reuse |

## Abstract

Several community firmwares already turn the FM-1 into a groovebox, and permissively licensed Rust audio code exists that targets the same device. This document lists both with their licences, and separates code that the project may reuse from code that it only studies. WaveGraph is the main source to borrow from.

## 1. Scope

This document covers code and its licences. `docs/research/feasibility.md` covers the load figures of these projects, and `docs/research/rust-toolchain.md` covers fm1-rust as a board support package.

Section 1 of `docs/research/hardware.md` explains the evidence words and the confidence levels. Unless a row says otherwise, the evidence is web reading and the confidence is Medium. All pages were read on 2026-12-22. A date or version in a row is that of the project.

## 2. Licence Policy

The firmware is licensed GPL-3.0-or-later, by the owner's decision (OD-3 in Section 3 of `docs/design/architecture.md`).

| Licence of the source | Use |
| --- | --- |
| MIT, Apache-2.0, MPL-2.0 | Code may be reused, with its notices |
| GPL-3.0-only | Studied only. Copied code would limit the combined firmware to version 3 (inferred). |
| Any other licence, or no clear licence | Not reused until the owner has decided |

The FSF lists MIT, Apache-2.0, and the 3-clause BSD licence as compatible with GPL version 3 [FSF]. MPL-2.0 applies per file. Its Section 3.3 allows a larger work under the GPL, version 2 or later, unless the source carries the notice "Incompatible With Secondary Licenses" [MPL]. A reused MPL-2.0 file keeps its licence and its notice (Section 3.1 of the licence).

The crate `vave-panel` is reused in this way. Its file `matrix.rs` follows `fm1/src/panel/controls.rs` and `state.rs` of fm1-rust at d498a7d and `boards/fm1/fm1_input.h` of felucca-bsp at 5e54988 (read on 2026-12-27). All three files are under MPL-2.0 and carry no such notice. Its table of the start-up comes from `boards/fm1/fm1_lcd_init.h` of felucca-bsp at c29b169, which has no such notice, and whose `LICENSING.md` allows a combination with the GPL (read on 2026-12-24).

## 3. Firmware for the FM-1

### 3.1. Permissive Licences

| Project | Licence | Language | What it offers |
| --- | --- | --- | --- |
| [WaveGraph](https://github.com/wavegraph-audio/wavegraph), 0.2.0, 2026-12-13 | MIT or Apache-2.0. Its 303 crate is MIT only. | Rust | DSP crates without a heap, and an FM-1 backend that runs the audio graph on CPU1. Built on fm1-rust. |
| [fm1-rust](https://github.com/fm1-rust/fm1-rust), 2026-12-22 | MIT, MPL-2.0, and Apache-2.0 parts | Rust | Board support package |
| [fm1-tona](https://github.com/domenukk/fm1-tona), 2026-12-21 | MIT in `Cargo.toml`, no licence file at the root | Rust | 8 tracks, 12 engines, drivers for the FFT and EQ units. One core, and figures from an emulator only. |
| [h1](https://github.com/jakehandy/h1), 0.4.0, 2026-11-27 | MIT, on MPL-2.0 bases | C | Loop recorder with 16 instruments, 8 voices, and 10-channel USB audio. It has layers and no tracks. |
| [felucca-bsp](https://github.com/hugelton/felucca-bsp), 2026-12-22 | MPL-2.0 | C | Board support, and the most complete hardware reference |
| [fm1-base](https://github.com/charlesvestal/fm1-base), 2026-12-22 | MPL-2.0 | C | Application template, crash log, remote control over USB MIDI |
| [M-Bootloader](https://github.com/jvitkauskas/m-bootloader), 2026-12-21 | MIT | Rust | Bootloader with a recovery menu |
| [M-Flasher](https://github.com/jvitkauskas/m-flasher), 0.13.0, 2026-12-20 | MIT | Rust | Backup, restore, and flashing |
| [fm1-emu](https://github.com/joakimeriksson/fm1-emu), 2026-12-21 | MIT | Rust | Emulator |

The entries for fm1-tona, h1, and fm1-rust were checked in their repositories (High). WaveGraph's repository was not part of that check, so its licence and features rest on web reading.

### 3.2. Studied Only

These projects are GPL-3.0-only. The last column says what is worth understanding, not what to copy.

| Project | Shape | What to study |
| --- | --- | --- |
| [Skiff](https://github.com/illuminus5/skiff) 2.8 | 6 tracks, 16 voices, 14 engines, 16 scenes | Load balance over two cores, scenes with a pattern per track |
| [X0X](https://github.com/charlesvestal/fm1-x0x) 1.3.1 | 808, 909, two 303s, and a break part | Compressed breaks played from flash, crossfaded slices |
| [Ravel](https://github.com/De-Pattern/Ravel_FM1) 1.50.0 | 8 tracks, 15 engines, 8-slot modulation matrix | Modulation, project storage, compressor with sidechain |
| [MC-1](https://github.com/dspaudio/mc-1) 1.2.0 | 3 melodic parts and drums | Split of work between the cores |
| [SLOOP](https://github.com/isod89/sloop-fm1) 2.8.5 | 3 synth tracks and drums | Dual-core measurements, A/B sector saves |
| [Loom](https://github.com/Co-oscillator/Loom-FM-1) 1.8.9.1 | 4 tracks and drums | Compressed sample slots, ducking |
| [Elixir](https://github.com/dmajka/elixir) | 7 drum tracks | 8-channel USB audio, sidechain compressor |
| [Hortator](https://github.com/DeadActive/hortator) 1.0.1 | 8 drum tracks | 10-channel USB audio |
| [MD-1](https://github.com/d0pe1/md-one) | Drone synth, `dsp/` under MIT | Cost of moving effects to CPU1 |
| [Felucca](https://github.com/hugelton/Felucca) 1.8.5 | 4 synth tracks, 8 voices | Recovery paths, installer |

[Evenkeel](https://github.com/BestChickCorea/evenkeel-fm1) is AGPL-3.0-or-later and is also only studied. [CHOPPAH and Tonic](https://thefirmwarehub.com/) are listed as MPL-2.0. The first chops breaks, so it is worth reading, but neither was opened.

### 3.3. The Vendor's SDK

M-VAVE's [FM1 Open](https://github.com/m-vave/fm1_open) publishes its application under GPL version 3 with a linking exception. Its engine is a binary library, limited to use on FM-1 devices. This project uses neither (inferred from Section 2 and from the language choice). The V15 factory image in the repository is stated to be under Apache-2.0 (code, High).

## 4. Rust Audio Code

All of these are reported to work with `no_std`, except where the table says otherwise. No cycle count on the FM-1 was found for any of them.

| Crate | Licence | Needs a heap | Possible use |
| --- | --- | --- | --- |
| [WaveGraph](https://github.com/wavegraph-audio/wavegraph) engine and instruments | MIT or Apache-2.0 | No | FM, wavetable, 303, 808, and 909 |
| [wavegraph-fx](https://docs.rs/wavegraph-fx/latest/wavegraph_fx/) | MIT or Apache-2.0 | No | Three-band EQ, delay, ducker, master bus, and a mono reverb in 17,048 bytes |
| [wavegraph-sampler](https://raw.githubusercontent.com/wavegraph-audio/wavegraph/main/instruments/wavegraph-sampler/README.md) | MIT or Apache-2.0 | No | IMA ADPCM in 64-byte blocks, played from flash |
| [tonband](https://github.com/domenukk/tona) 0.2.2 | MIT or Apache-2.0 | No | 160 modules |
| [rackkit-dsp](https://docs.rs/rackkit-dsp/latest/rackkit_dsp/) 0.1.0 | MIT | No | Compressor, drive, EQ. Its reverb needs 544 KB and does not fit. |
| [mi-plaits-dsp](https://github.com/sourcebox/mi-plaits-dsp-rs) 0.1.0 | MIT | Yes | Port of Mutable Instruments Plaits, tuned for 48 kHz |
| [eurorack-rs](https://github.com/bml303/eurorack-rs) | MIT or GPL-3.0-or-later | Not stated | Ports of Plaits, Clouds, Rings, Elements, and Peaks |
| [infinitedsp-core](https://docs.rs/crate/infinitedsp-core/latest) 1.2.0 | MIT | Yes | Effects |
| [fundsp](https://docs.rs/crate/fundsp/latest) 0.23.0 | MIT or Apache-2.0 | Yes | Prototypes on the host |
| [idsp](https://docs.rs/crate/idsp/latest) 0.23.1 | MIT or Apache-2.0 | Not stated. `no_std` is not confirmed. | Fixed-point filters |
| [biquad](https://docs.rs/crate/biquad/latest) 0.6.0 | MIT or Apache-2.0 | No | Simple filters |
| [microfft](https://docs.rs/crate/microfft/latest) 0.6.0 | MIT | No | FFT in software |
| [audio-codec-algorithms](https://docs.rs/crate/audio-codec-algorithms/latest) 0.8.1 | 0BSD or Apache-2.0 | No | ADPCM |
| [nanoaudio-adpcm](https://docs.rs/crate/nanoaudio-adpcm/latest) 0.1.2 | MIT | No | ADPCM |
| [sequential-storage](https://crates.io/crates/sequential-storage) 8.0.2 | MIT or Apache-2.0 | Not checked | Flash storage that survives a power cut, by its own claim |
| [ekv](https://crates.io/crates/ekv) 1.0.0 | MIT or Apache-2.0 | Not checked | Key and value storage, with the same claim |

synfx-dsp is GPL-3.0-or-later, so its licence fits, but it needs a nightly compiler. The AGPL crate `qoa` is avoided.

## 5. C and C++ Audio Code

| Source | Licence | Notes |
| --- | --- | --- |
| [Mutable Instruments](https://github.com/pichenettes/eurorack) | MIT for the STM32F modules, GPL-3.0 for the AVR modules | Models for oscillators, drums, and reverbs. The module names are trademarks, so a derived engine needs its own name. |
| [DaisySP](https://github.com/electro-smith/DaisySP) | MIT | Kick, snare, hi-hat, limiter |
| [DaisySP-LGPL](https://github.com/electro-smith/DaisySP-LGPL) | LGPL-2.1 | Outside the owner's list, so not reused. Its reverb needs about 386 KiB (calculated) and would not fit. |

## 6. Findings for the Design

- Break playback from compressed flash with two crossfading voices exists in X0X. It is GPL-3.0-only, so the technique is known to work and the code has to come from elsewhere. wavegraph-sampler is the first candidate.
- No firmware was found with three free insert slots on each track.
- No firmware was found that stretches a break in time without changing its pitch.
- No firmware was found that interpolates between the automation values of steps.
- No firmware was found that lets every parameter be a modulation target. Ravel, Skiff, and MD-1 have modulation slots.

An absence means that the search did not find it. The search budget ran out partway, and the public directory of firmware has several hundred entries.

## 7. Conflicts Between Sources

| Topic | Conflict | Handling |
| --- | --- | --- |
| Break streaming | One report found no project that streams compressed breaks. Another read it in X0X's source. | X0X does it |
| Licence of fm1-tona | One report found none. `Cargo.toml` says MIT. | Ask the author before any code is copied, because there is no licence file |
| Rust ports of Rings, Clouds, and Peaks | One search found none on crates.io | They are on GitHub, in eurorack-rs |
| Rust firmware | One directory pass saw no Rust groovebox | WaveGraph and fm1-tona are written in Rust |
| Status of Loom | "Paused" in its README, with commits until 2026-12-21. The author's only unit has failed. | Its later features count as untested on a device |
| Licence of the vendor's application | GPL-3.0-only in one report, GPL version 3 with a linking exception in the repository | The repository wins. The code is not used either way. |

## 8. Open Questions

1. What do WaveGraph's crates cost on the FM-1? Its README shows a peak of 2,400 us for a block of 2,901 us, which may be only an example of a log line. Its effects work in Q23, so does that format suit the engine?
2. Which WaveGraph crates are used as dependencies, and which are only a model?
3. What is the licence of each sample and preset that a project ships? Drum sounds and breaks need their own check.
4. What do CHOPPAH and Tonic offer?
5. Is the licence claim of each crate in Section 4 confirmed by its licence file? This is checked before a crate is added.

## 9. References

The tables link each project directly. Two other pages are cited:

- [MPL] Mozilla Public License, version 2.0, read 2026-12-24, <https://www.mozilla.org/en-US/MPL/2.0/>.
- [FSF] Free Software Foundation, list of licences, read 2026-12-22, <https://www.gnu.org/licenses/license-list.html>.
