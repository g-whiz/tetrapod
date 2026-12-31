# Interface Code and Its Image for the Emulator

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-30 |
| Applies to | The crates `vave-canvas`, `vave-ui`, `vave-demo`, and `vave-web`, the image `vave-prototype`, and the two pages |

## Abstract

The crate `vave-ui` turns presses and turns of the controls into changes of a song, and the song into pictures and lights. The image `vave-prototype` runs this crate with the sounds of `vave-demo`, so that the owner can try the interface in the web version of the emulator. The firmware runs the same crate on the unit (`docs/design/instrument.md`). A page of this project runs the same source without the emulator, also on a phone. This document specifies the parts of the crate, how it draws, what keeps the image away from the unit, and the two pages.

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

- session: The open project with its sequencer, which the interface changes.
- sound: The values that shape an instrument. The drum kit has one sound, and so does each synthesizer.
- strip: Eight rows of the display, the part in which changes are looked for at once.
- tile: 30 by 8 pixels, an eighth of a strip.
- step of a picture: The work of one call of `Picture::draw_next` or `Picture::decorate_next`. Section 3.2 calls it a step.
- coverage: How much of a pixel a shape covers.
- page: The files that a browser loads. Section 5 tells the two pages apart.

## 3. The Crate `vave-ui`

| Part | Content |
| --- | --- |
| `Interface` | The present screen, the held controls, and the notes that wait for a second tap. It takes an `Event` with its time and changes the session. |
| `Session` | The song, its history, and the sequencer of `vave-seq`, a mixer, the peaks of the tracks, the breaks, the 16 chops, the sounds of the drum kit and of the two synthesizers, the effects: three insert slots for each track, with the settings of the delay and the reverb, and the four modulators of each track with what they move |
| `Shown` | What the display shows, as numbers: the counts of changes, and the parts that move by themselves |
| `Picture` | Goes through the strips that can differ and passes on only the regions that changed |
| `Schedule` | Decides whether the next step of the display belongs to a picture, to the decoration, or to nothing. `vave-app` and `vave-web` both use it. |
| `canvas` | The crate `vave-canvas` with the three fonts. It holds the only functions that write pixels: rectangle, rectangle with vertical stripes, rounded rectangle, frame, part of a frame, rectangle with a place in sixteenths of a pixel, curve, lines of a waveform, icon, and text |
| `ProjectMemory` | Keeps four projects in RAM for the tests of the crate (Section 3.3) |
| `Lights` | Which controls are lit now |

A key that holds a note changes this note only while the editor that it was pressed in stays open. When another editor opens, the keys that are down only sound until they go up. A short press removes a note only if nothing else happened meanwhile. A turn of a knob, a press of any button, or another screen at the release each keep the note, whichever control goes up first. A black key keeps a held step of drums or a break, too. If it chooses another row, the knobs no longer change that step. In a melody each key is a note of its own, so a short press of two keys removes both notes. A tap removes no note that another key still holds.

On the overview, the key of a clip with notes is lit, and that of an empty clip is dark. Pressing the key of an empty clip selects it and its track. If an empty clip plays or waits, because its last note was removed, its key ends it or takes the launch back, as for a clip with notes. The key of a clip that plays flashes, and pressing it ends the clip at the next bar. While playback runs, a second press before the bar takes a waiting launch or a waiting end back. While another clip of the track waits, the key of the clip that plays takes that launch back. These points are proposals:

- A playing clip flashes with the beat of its clip.
- A clip that waits for its launch or its end flashes twice as fast, and the display shows it with the same flash.
- An end always waits for a full bar. `vave-seq` has one launch quantization for launches and ends. The interface leaves it at one bar, so this holds until a finer quantization can be set. Then `vave-seq` needs a command for an end that ignores it.

While a track is armed, the keys on the overview play it, as on its first screen, and launch nothing (OD-204). `Interface::played_track` returns the armed track there and `None` on every other screen. `handle` and `advance` compare its value before and after each event, and end every note whose key is down if it has changed, whatever control caused the change. Section 5.16 of `docs/design/interface.md` gives the rules.

These controls lead from screen to screen:

| Control | Function |
| --- | --- |
| HOME | Goes one level up: from the pages of a note to the step editor, from the editor of a chop, the pages of a sound, the choice of an engine, and the modulators to the first screen of the track, from the pages of a modulator to the four modulators, from the connections of a modulator to its pages, from those of a macro or of key tracking to the four modulators, from the page of an insert effect to the slots of the track, from the slots to the first screen of the track, from the delay and the reverb to the mixer, from the actions of a project and the question about unsaved changes to the list of projects, from the question before a deletion to the actions, and from every other screen to the overview. On the overview, it ends the arming of a track, or else opens the list if the caller has offered one (Section 3.3). From the global values and the settings of a recording, it leads back to the screen before. It does nothing on the list. |
| EDIT | Goes one level down, into the clip, chop, or note whose key was held, or else into the selected track, card, hit, chop, insert effect, or modulator. On the pages of a modulator, it opens the connections (OD-111). It does nothing on the other screens. On the list of projects, it opens the actions of the selected project. |
| SEQ, held | Does nothing alone. With EDIT, it opens the step editor of the selected clip, also from the overview, because the screen for the scenes (OD-157) does not exist yet. It works on the overview, on the screens of an instrument, and with the insert effects and the pages of a modulator. In a step editor, it is off, and HOME and then EDIT lead to the first screen of the track. |
| ENV | Opens the page of the selected sound with the decay of its loudness: page 3 of a synthesizer, the first page of a hit, which for noise shows the decay of the noise, and the fourth page of a chop, with its mode (OD-157). It works on the overview, on the screens of an instrument, and in the step editors, and is dark on its own page. |
| FX | Opens the insert slots of the selected track, and in the mixer the delay and the reverb (OD-157, Section 3.6). It works on the same screens as ENV, and in the mixer. |
| OCT- and OCT+ | Turn the pages of a note, of a sound, of an insert effect, and of the delay and the reverb. Change the octave of a synthesizer on its first screen and in the step editor of a melody. On the overview, change the octave of an armed synthesizer. In the step editor of the sampler, show the first and the second 8 chops (OD-202). In that of the drums, both are dark. On the grid of the sampler, OCT+ opens the first page of the selected chop, and OCT- leads back from there (OD-163). |
| REC | On the overview, arms the highlighted track in place of any other one, or ends this if it is armed. On the screens of an instrument, in the step editors, and with the insert effects, begins or ends a take. With GLO, it opens the settings of a recording there (Section 3.5). |
| PRESETS | In a step editor, turns the pages of 16 steps (OD-201, OD-202). While a note is held there, turns between the two pages of its values. In the editor of a chop, takes another break. On the first screen of the drums, changes the type of the selected hit (Section 3.8). |
| LFO, held | Does nothing alone. With EDIT, it opens the four modulators of the track (assumption of the project), or the connections of the selected macro or of key tracking. With knobs 1 to 4, it assigns the selected modulator, macro, or key tracking to what the knob changes without it: on the first screen or a page of a synthesizer or of a hit, on the first two pages of a chop, where knob 1 has no value that moves, on the slots of a track, on the page of an insert effect, on the mixer, and on the overview without an armed track, where the knobs change the levels. With ALGORITHM, it selects a modulator, a macro, or key tracking (Sections 3.7 and 3.9). |
| ALGORITHM | Opens the choice of an engine from the first screen of a synthesizer, and moves the frame there. On the slots and on the page of an insert effect, changes the kind of the effect, and on both screens of the modulators that of the selected one. On the first screen of the drums and on the pages of a hit, changes the engine of the hit (Section 3.8). In a melody, it scrolls. |
| GLO, held | Does nothing alone. With OCT- it undoes a step, and with OCT+ it redoes one (OD-218). With HOME it leads to the overview (proposal), and with EDIT it opens the global values (Section 3.5). It works on every screen, but the questions about unsaved changes and before a deletion know no undo. |
| SEL | Takes the engine in the frame if it exists, and leads back to the first screen. Opens the selected modulator. Section 3.3 gives its functions for the projects. It does nothing on the other screens. |

Section 5.11 of `docs/design/interface.md` describes the first screens of the drum kit and of a synthesizer, the pages of their sounds, and the choice of an engine. In this code, a synthesizer has 7 pages, by OD-176 and OD-178. The cards on the first screen follow the order of the pages: the waves, the loudness, the filter, and the voices. Knobs 1 to 4 change `Mix`, `Release`, `Cutoff`, and `Detune` there. The place of the output and of the pages after it is a proposal:

| Page | Content | Knobs 1 to 4 | Card |
| --- | --- | --- | --- |
| 1 | The two waves | `Osc 1 shape`, `Osc 1 width`, `Osc 2 shape`, `Osc 2 width` | Waves |
| 2 | Both waves together | `Pitch`, `Interval`, `Mix`, free for a sub oscillator, which the engine does not have | Waves |
| 3 | The envelope of the loudness, with a loudspeaker as its sign | `Attack`, `Decay`, `Sustain`, `Release` | Loudness |
| 4 | The filter | `Filter`, `Cutoff`, `Resonance`, free until the filter has a parameter for key tracking | Filter |
| 5 | The output | `Level`, `Pan`, free, free | Loudness |
| 6 | Unison | `Voices`, `Unison`, `Detune`, `Spread` | Voices |
| 7 | The glide, with the pitch and the loudness of two notes | `Glide time`, `Glide curve`, `Glide when`, legato | Voices |

- EDIT opens the first page of the selected card: page 1, 3, 4, or 6. HOME leads back to the card of the page in view.
- Legato is the opposite of the parameter `Retrigger` (OD-178). It is on when `Retrigger` is off, and the loudness then carries on from one connected note to the next. A turn to the right switches it on. The engine and stored values keep the meaning of `Retrigger`.
- The sounds of `vave-demo` have no filter envelope. A user can make one of a modulator (Section 3.7), and presets are to bring theirs with them.

The function `Interface::light` decides for each of the 14 buttons whether it does anything and what its light shows. `press_button` asks it first, so the light and the function cannot disagree. A test compares both on every screen and after random events. The owner decided what the buttons open (OD-157) and what the lights mean (OD-158, Section 3.20 of `docs/design/interface.md`). A button is either pressed or held on a screen, never both (OD-217). `just check-interface-controls` compares the lights and the ways with the map of Section 5.17 there. Section 5.4 there proposes the details that OD-158 leaves open, and this table gives those of the code:

| Light | Time | Buttons |
| --- | --- | --- |
| Solid | - | Each button that works here, and PLAY/STOP while the song is stopped |
| Slow pulse | On for 1.6 s of every 2 s | GLO, SEQ, and LFO, wherever they work and while they are held. On the list of projects, the white key of the selected one pulses in the same way (Section 3.3), and so do the black keys of the selected row and set in the step editors of drums and chops. |
| Flash with the beat | On for the first half of each beat | PLAY/STOP while the song plays, and REC during a take and on the overview while a track is armed. While the song is stopped, the beat of REC comes from the tempo and the time. |
| Fast flash | Twice in each beat | REC while a take waits for the song or its clip, and during the count-in |

The times are proposals. Only REC flashes fast, before a take. SAVE and HOME are solid on the question about unsaved changes (OD-172). These rules complete the table:

- While GLO, SEQ, or LFO is held, exactly the buttons that work with it are solid, and it pulses itself. OCT- is lit with GLO if there is a step to undo, and OCT+ if there is one to redo. The lights of the keys are off.
- While the key of a clip is held, only EDIT is lit, and the other buttons do nothing.
- Only one button can be held at a time. A second one of GLO, SEQ, and LFO is dark while the first is down. A button that opens a screen with a held one ends the hold.
- A press of a dark button still counts as another control for a held note, which then stays. While GLO or SEQ is held, the knobs do nothing.
- The button of an open screen is dark: FX with the effects, ENV on the page that it opens, and LFO with the modulators.
- ARP is dark, because its screens and functions do not exist. REC is dark where it neither arms a track nor begins a take, unless one runs or waits. It ends that one on every screen.
- All 14 are dark while a request for a project waits.
- PLAY/STOP is green when its light is on, and shows its warm LED when it is off (Section 5 of `docs/design/instrument.md`). The emulator shows only the warm LED, so there the button is lit when its light should be off. `just check-device-prototype` checks which of the other buttons are lit on the overview.

The undo covers notes, the lengths of clips, chops, the values of the sounds, the effects with their kinds, their switches, and the settings of the delay and the reverb, the modulators, the values of the macros, and what both move. It covers neither the other values of the mixer nor launches (proposal). A step of the undo lasts while any key is down. With every key up, it lasts while one knob turns without a pause of 1 s. A note that a single tap removes after the wait for a second one is a step of its own.

An undo or a redo shows what it changed if the present editor can show it. A step editor opens the clip, and the editor of a chop opens the chop. The screens of a sound show a value only if it belongs to their track. The pages turn to the page with the value, and the first screen of the drum kit selects its hit. The screens of the effects do the same for the slot and the page, and the page of an effect closes if the slot is empty again. `Session::edit` goes past the undo and empties it, which the demo song needs.

`Interface::handle` applies an undo at once, and does not wait for a quiet block. Section 6.3 of `docs/design/sequencer.md` gives the cycles and proposes a queue, which does not exist.

The interface has no clock. Each call gets the time in milliseconds, so a test can state exactly when a key was pressed. A second tap counts within 250 ms, which one constant sets.

The memory holds one strip and a checksum for each tile of 30 by 8 pixels, and no whole picture. A shape is drawn once for each strip that it touches, so every function computes a pixel from its place on the display and never from the strip. A test compares pictures drawn with different strips. It also compares the checksums of pictures with stored ones, so a change of what a screen shows needs new checksums, and somebody looks at the new picture first.

All colours are in the module `theme`, with names for their purpose. No other module names a colour value or writes a pixel. Icons and characters have 4 bits of coverage for each pixel, and Section 3.2.1 says how they are packed. The characters are pictures of Rubik 2.300 in three sizes, under the SIL Open Font License 1.1 [RUBIK].

`just interface-shapes` draws the icons and characters, the latter from the font in `assets/rubik/`, which the page uses, too. It packs them into `crates/vave-canvas/src/shapes.rs`, and `just check` compares this file with what the recipe would write. The script pins Pillow 11.3.0, because Pillow 12.0.0 and 13.0.0 contain FreeType 2.14, which gives many characters another width (measured).

The palette takes its dark tones, its track colours, and the ends of its pan scale from Tokyo Night (Apache-2.0) [TOKYO], and its yellow, orange, white, grey, green, and red tones from the palette of Radix (MIT) [RADIX].

### 3.1. The Sampler

The grid shows the 16 chops, each with its number, the sign of its mode (OD-165), and its waveform. A white key plays its chop and selects it. EDIT opens the editor of the selected chop, or of the one whose key is held.

The editor shows the waveform with its start and its end, and above it the whole break with a frame around the visible part. The values are milliseconds from the start of the break, with up to two decimals in a close view. These controls work there:

| Control | Function |
| --- | --- |
| SELECT | Chooses the start or the end, which is then yellow |
| Knob 1 | Moves this edge by 8 steps of knob 2 |
| Knob 2 | Moves this edge by the samples of one column of the display, rounded up to a whole number |
| Knob 3 | Zooms around the chosen edge |
| Knob 4 | Scrolls the waveform, and changes neither the zoom nor the chop |
| PRESETS | Takes another break, at the same relative place |
| White keys | Play their chop and show it in the editor |

The steps of knobs 1 and 2 depend on the zoom. A detent of knob 2 moves the edge by at least one column, and by a little more if a column holds no whole number of samples. In the closest view, a column is one sample. This and the milliseconds are proposals. A chop keeps at least 256 samples, the smallest length of `vave-engine`.

While an edge moves or PRESETS takes another break, the interface plays the chop again, at most every 100 ms and once after the last change. OD-237 names only the values on the pages, and this stays as it is, because the new start is what the user wants to hear then (proposal).

Four pages hold the settings of the selected chop. All show its number and its waveform above the values:

| Page | Reached with | Knobs 1 to 4 |
| --- | --- | --- |
| 1 | OCT+ from the grid (OD-163) | Speed, pitch, level, pan |
| 2 | OCT+ from page 1 | Speed, pitch, cycle, length |
| 3 | OCT+ from page 2 | Nothing, nothing, choke group, nothing |
| 4 | ENV, or OCT+ from page 3 | Mode, fade-out, attack, release (OD-169) |

- The values that the mode does not use are dim and still turn (OD-169). So are the cycle and the length if the speed does not use them. With `Free`, the cycle is also dim while the length is 100%, the pitch is 0, and no modulator moves either for the track, because each cycle then goes on where the last one ended. The symbol does not regard two other cases. A note with a pitch of its own makes the cycle audible although it is dim. With `Stretch` at the tempo of the recording, the cycle changes nothing although it is bright.
- Page 2 holds what belongs to the time-stretch. The speed and the pitch keep their knobs there (proposal).
- The speed has the entries `Fixed`, `Tempo`, `Stretch`, and `Free`. The last two stretch the chop in cycles, so the pitch and the length are independent (Section 4.2.6 of `docs/design/engine.md`). With them, the pitch does not change the length of an attack or a release in the picture.
- No turn on these pages starts the chop, also while the song is stopped, and no undo or redo of one of these values does (OD-237). A chop that sounds already follows each turn, whether a held key, the shot mode, or the song plays it.
- Section 4.2.6 of `docs/design/engine.md` says when a chop that sounds takes over another cycle or length. Every other value moves at the next control tick. The attack is heard only while the chop still rises, the release once the note has ended, and the fade-out in the last part of the chop that it covers.
- If the speed changes from `Stretch` to `Tempo` while the chop sounds, the chop reads on from the place that its cycle has reached. It is then up to a part of a cycle away from the beat until its next start.
- Each value has an undo of its own. An undo of the start or the end of a chop leaves its settings alone.
- A new chop that the program cuts from a break has the speed `Tempo`, so that a break keeps the time of the song. Those of the demo song have `Stretch` if the breaks have 11 bars together (Section 4). With the computed breaks, they keep `Tempo`.
- A modulator that is assigned to the pitch, the level, or the pan of a chop moves the parameter of the track with that name, and with it all chops (proposal). The same applies to the cycle and the length. The other values of a chop take no modulator.

Every waveform of a chop is as high as the chop is loud there, by its level, its fade-out, or its attack and release (OD-154). With an envelope, the picture takes a note that ends so early that the release is over at the end of the chop (proposal). In the editor and on the four pages, the waveform of the recording stays behind it and is very dim. The grid has no room for that. `Interface::prepare` computes the gains of the columns once for each change of the settings or the tempo, because their exponential function would take too long in every strip of a picture. The gains of the 16 cells follow only while the grid shows, so they never slow another screen down.

`Interface::prepare` reads the waveforms, 505 samples in each call. The caller calls it in the time that is left until it returns `false`. The editor shows the last finished waveform until the next one is ready. The markers belong to the same view as the waveform, so both move together. A block of samples costs at most 23,315 cycles with the calibrated costs, which is 2.5% of a block of 128 frames.

### 3.2. The Time to Draw

A step looks for the changes in one strip after the other, and draws at most one region of up to 4 tiles. The drawing goes through three stages:

1. `Shown` is compared with that of the last step. If it is the same, the step ends. Otherwise it names the strips that can differ.
2. For each of these strips, a step goes through the shapes without drawing, which gives a checksum for each tile.
3. The tiles with a new checksum are drawn and passed on. A region reaches from the first of them to the last one within 4 tiles.

A step goes on with the next strip while 40,000 of its estimated cycles are left. It ends when it finds a second region.

A strip with many shapes takes several steps in stage 2, and a region in stage 3. A step begins no further shape after an estimated 80,000 cycles, and the next one goes on from there. The estimates are rough constants for each kind of shape and for each note (`Canvas::limited`), so a step may need about twice as much.

A selected note in a melody also counts its frame. The clips are walked in the groups of up to 8 notes in which they lie in memory, and a later step leaves out the parts that are done.

The steps share the last seven curves (`Canvas::begin_curve`), so a curve is computed once for all its strips and layers. Seven is the number of curves side by side in the lower row of the choice of an engine. While values are fast, each curve has two edges, and the lower row of the first screen of a synthesizer then has up to six. No screen has more than seven side by side, or each of its strips would compute them again. A test counts the computations for a whole picture of both screens.

A step that has computed a curve with an estimate of 50,000 cycles or more ends there, and the next one draws it. Computing a curve that falls and drawing its thick lines in one step took up to 26% of a block (estimated on 2026-12-30). A step takes the rows of a known curve from their place without a copy, and the pictures of fast values add 10,000 cycles to the estimate of each edge. Each picture brings only the function for its heights. The passes, the layers, the known curves, and the lines between the places are in one copy (`Drawing` in `vave-ui`), because a copy for each picture made the release build 45 KB larger.

Each change of what the interface shows drops the known curves. If the content changes meanwhile, the strip or the region begins anew. A region is passed on only when it is complete.

If the content changes between the stages 2 and 3, the checksum no longer fits the drawn tile. The tile then loses it and is drawn again in the next round.

Every event and every change of the song or the mixer names all strips, even an event that changes nothing on the display. On the overview of the demo, such an event costs 31 or 32 steps for the 30 strips, 1.3 million cycles in all, and sends nothing. Only what moves by itself and a turn of a macro on the overview name fewer. Such a turn changes only the strip of the macros, so `Interface::shown` leaves its event and its change of the session out of the counts, and `Shown` counts it by itself. The tests compare this with a search through all strips, on every screen, and a test with random events compares the display with a full drawing. A caller that puts another `Session` in the place of the old one has to call `Picture::forget`, because the counts of changes of two sessions can be equal.

When another screen opens, the drawing starts again at the top. The old screen stays below until the drawing arrives there, so the change is a wipe from the top to the bottom, and no region appears half drawn.

`just device-drawing-cost` estimates the cycles that each screen needs. The image `vave-drawing-cost` plays the demo and draws these screens:

- The overview, the mixer, and the step editors for the second scene, also with the large view of a held step and the two pages of a note. It draws them again for full clips, which are clips with 128 notes on one page. For long notes, which are 128 notes that last four pages and lie over each other, it leaves out the mixer. For full rolls, which are full clips whose notes have 8 repeats that fall in level, an early or late start, and a chance of 50%, it draws only the step editors.
- The first screen of each track, and the choice of an engine with the frame on each of the four cards.
- The 7 pages of the bass, and the pages of one hit of each kind: kick, snare, clap, open hi-hat, cymbal, cowbell, FM, and noise. Each page is drawn as a whole, and again after a turn of each knob.
- The slots of a track with each kind of insert effect, and the pages of each kind and of the delay and the reverb.
- The assignment of a modulator, also when all four modulators move each of the four values of a page, the page of these values, the four modulators of a track with one of each kind, the list of four connections, and the pages of each kind, while the points move.
- The slots of a track and the mixer with 16 connections, while an LFO moves their values.
- The pages of all six insert effects, the first screen and the pages of a synthesizer, the pages of a chop, and the pages of five hits, while an LFO moves their values. Each of them is drawn again with an LFO that is too fast for the display.
- The overview with the loudest hits in the water, while nothing else moves, and one move of the water without drawing it.
- The overview with a low battery, and the global values with one bar and with three, all with a USB host.
- The settings of a recording, and the first screen of a synthesizer under the sign of a count-in.
- The editor of a chop, also while it scrolls, the list of projects, the actions of a project, and both questions.
- The lights of each step editor, which are no drawing but run between two blocks of audio too (Section 6 of `docs/design/instrument.md`).

Each screen without another rule in this list is drawn four times, 46 ms apart, and the step editors show the page that plays. In a full clip, a step on which no note begins takes no new one, so the image then holds the first step of the first page. The runner counts the instructions with the calibrated costs of `just device-cost`, so the figures leave out the misses of the caches and the transfer to the display.

CPU0 has about 928,800 cycles in a block of 128 frames (calculated for 320 MHz). A step may need 20% of them, which is a proposal, because the audio needs most of a block. The recipe fails if any step needs more, and `just check-device` runs it.

The table holds estimates with the firmware profile, each for the dearest scene of the demo. A later picture is the dearest of the three after the first one. The last three columns are the slowest step with full clips, long notes, and full rolls. Since this table was made, the pages for effects, modulators, and chops have come, and the values of the older screens have moved a little. In the build that joins them, the slowest step of all screens needs 18.3% of a block, on a page of a snare whose values move too fast for the display (estimated on 2026-12-30). In a single run with the sign of a count-in over each page whose values move, which no recipe repeats, it was 19.2%. Higher shares in these tables come from earlier builds:

| Screen | Whole picture, million cycles | Later picture, million cycles | Most tiles of a later picture | Slowest step, part of a block | Full clips | Long notes | Full rolls |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Overview | 5.94 | 1.14 | 17 | 10.9% | 9.2% | 11.1% | not measured |
| Overview, with the loudest hits in the water | 5.96 | 0.39 | 18 | 11.7% | not measured | not measured | not measured |
| Overview, with a low battery | 6.06 | 1.04 | 22 | 10.0% | not measured | not measured | not measured |
| Mixer | 3.54 | 0.15 | 7 | 9.3% | 9.4% | not measured | not measured |
| Steps of the drums | 5.77 | 4.06 | 60 | 11.1% | 12.5% | 12.8% | 16.3% |
| Steps of the break | 5.58 | 3.05 | 64 | 11.1% | 13.4% | 12.6% | 16.2% |
| Steps of the bass | 4.87 | 2.29 | 52 | 11.4% | 13.7% | 12.0% | 16.8% |
| Steps of the pads | 4.85 | 2.48 | 52 | 12.3% | 13.8% | 12.1% | 16.9% |
| Large view of a drum hit | 5.45 | 2.18 | 30 | 11.9% | 14.1% | 12.8% | 17.2% |
| Large view of a slice of the break | 6.26 | 2.52 | 30 | 11.6% | 14.3% | 12.7% | 16.3% |
| Large view of a note of the bass | 4.54 | 1.66 | 30 | 11.6% | 13.5% | 14.3% | 17.0% |
| Large view of a note of the pads | 4.42 | 2.04 | 28 | 12.5% | 13.5% | 14.3% | 17.0% |
| First page of a note | 3.57 | 0.005 | 0 | 9.9% | 9.7% | 10.2% | 9.1% |
| Second page of a note | 3.05 | 0.005 | 0 | 8.4% | 8.8% | 9.3% | 10.0% |
| Grid of the sampler | 5.64 | 0.006 | 2 | 10.1% | not measured | not measured | not measured |
| Editor of a chop | 6.23 | 5.13, while it scrolls | 156 | 12.2% | not measured | not measured | not measured |
| Projects, with four full demos | 7.84 | 0.005 | 0 | 14.6% | not measured | not measured | not measured |
| Global values | 3.65 | 0.01 | 0 | 9.6% | not measured | not measured | not measured |
| Question about unsaved changes | 2.51 | 0.005 | 0 | 10.2% | not measured | not measured | not measured |
| Settings of a recording | 2.78 | 0.01 | 0 | 11.0% | not measured | not measured | not measured |
| First screen of a synthesizer under the sign of a count-in | 6.31 | 3.11 | 34 | 18.6% | not measured | not measured | not measured |

For the screens of the sounds, this table also gives the most steps of a later picture, which follows a turn of one knob. The last of these steps looks for decoration that moved (Section 3.4) and finds none:

| Screen | Whole picture, million cycles | Later picture, million cycles | Steps of a later picture | Slowest step, part of a block |
| --- | --- | --- | --- | --- |
| First screen of a synthesizer | 3.40 to 3.78 | 0.005 | 2 | 11.2% |
| Pages of a synthesizer | 3.28 to 4.68 | 1.00 to 3.02 | 19 to 39 | 8.7 to 15.5% |
| Pages of a synthesizer while an LFO moves four values | 3.39 to 5.78 | 1.12 to 3.40 | 19 to 43 | 11.2 to 16.5% |
| The same pages while the LFO is too fast for the display | 3.47 to 5.76 | 0.72 to 3.50 | 9 to 49 | 11.0 to 17.4% |
| Choice of an engine | 4.27 | 3.04 | 45 | 12.9% |
| First screen of the drum kit | 4.25 | 0.005 | 2 | 11.0% |
| Pages of a hit | 4.05 to 6.72 | 1.09 to 3.03 | 16 to 38 | 11.4 to 17.9% |
| Pages of a hit while an LFO moves four values | 4.18 to 6.84 | 0.46 to 4.33 | 5 to 46 | 12.7 to 18.2% |
| The same pages while the LFO is too fast for the display | 4.87 to 9.19 | 0.03 | 2 | 13.1 to 18.2% |
| Pages of a chop | 5.45 to 7.47 | 2.26 to 3.80 | 22 to 41 | 16.2 to 16.6% |
| Pages of a chop while an LFO moves its values, slow or fast | 5.12 to 10.59 | 0.02 to 3.77 | 2 to 38 | 10.6 to 17.0% |
| Slots of a track, with one to three effects | 3.26 to 4.74 | 1.18, after a turn of a mix | 16 | 9.8 to 14.2% |
| Slots of a track while an LFO moves every mix | 4.67 | 0.92 | 12 | 15.1% |
| Pages of the insert effects, the delay, and the reverb | 2.81 to 4.56 | 1.57 to 4.44 | 23 to 63 | 11.9 to 18.1% |
| Page of an insert effect while an LFO moves four values | 3.90 to 4.67 | 0.89 to 2.29 | 13 to 27 | 14.0 to 17.1% |
| The same page while the LFO is too fast for the display | 5.70 to 6.47 | 0.03 | 2 | 15.0 to 16.5% |
| Mixer while all 16 values move | 4.74 | 1.46 | 19 | 14.6% |
| Amounts of a modulator, while LFO is held | 5.63 | 0.69, while the point and four marks move | 10 | 15.7% |
| Page of a sound whose four values move | 5.64 | 3.37 | 41 | 18.0% |
| Amounts of a modulator, while LFO is held, with all four modulators on each of the four values | 5.69 to 5.80 | 0.64 | 8 to 9 | 15.6 to 15.7% |
| Page of an effect or a sound with all four modulators on each of the four values | 5.34 to 5.65 | 0.03 | 2 | 15.3 to 17.4% |
| Connections of a modulator | 3.37 | 0.01 | 2 | 9.3% |
| Overview with an armed track, with full rolls, while its macros stand still | 9.99 | 2.40 | 57 | 10.1% |
| The same overview while a macro shows its value and the song plays | 10.16 | 3.75 | 93 | 10.1% |
| The same overview after a turn of the macro, while nothing else moves | 10.17 | 0.18 | 4 | 10.1% |
| Modulators of a track | 4.51 | 1.99, while all four points move | 25 | 12.9% |
| Pages of a modulator | 3.75 to 4.45 | 3.75 to 4.45 | 62 | 13.1 to 16.9% |

With one step in each block, a turn of a knob on a page shows within 0.11 s, on a page of a chop within 0.13 s, and a turn in the choice of an engine within 0.13 s (calculated). The slowest turn of the synthesizers is the one that switches the unison, because it changes the whole page. These times leave out characters that are new on the display and have to be unpacked. A test, which includes them, limits the steps of a turn on the pages to 40, or 0.12 s. The mode of a chop changes all four values and the waveform with one turn, so there the limit is 54 steps, or 0.16 s (proposal). In the test, the slowest turns take 39 and 52 steps. The limits were 38 and 48 steps before the characters were packed, and they are higher now because a turn can bring characters that have to be unpacked first, which the smaller image is worth.

A turn of a macro alone draws only the strip of the macros, in 4 steps. With one step in each block of 256 frames, it is drawn within 24 ms (calculated). The 93 steps come from the lines around the playing clips with full rolls, which move at the same time (inferred), and would take 0.54 s in this way (calculated).

With full rolls, a picture costs up to 21 million cycles, so it appears late, and the audio does not wait for it.

These parts of `vave-canvas` keep the shapes cheap:

- A table of 2,870 bytes in flash holds the weights of the soft pixels for each radius of a corner up to 20 pixels, so no pixel needs a square root.
- The checksum of the line around a playing clip takes the places where the line enters and leaves a tile, and not a count of its pixels.
- A row of one colour is filled in groups of 8 pixels.

A pass through a step editor puts the notes of the clip into the at most two rows that touch the strip, in one walk. Each note is a part of its own, so a step that goes on with a picture leaves out the notes that are done. The repeats of a roll are one shape with stripes, which needs less time than a rectangle for each.

A change of the screen has about 60 to 100 steps in the demo. With one step in each block of 128 frames, it would take 170 to 290 ms (calculated). The firmware has blocks of 256 frames and draws as many steps as the time of a block allows (Section 6 of `docs/design/instrument.md`), and no estimate exists for that. The transfer of a whole picture takes at least 86 ms (Section 4.2 of `docs/design/instrument.md`), and with DMA it runs at the same time. Section 2.4 of `docs/research/hardware.md` has the pictures per second that the unit reached.

In a step editor, the lit column of the playhead moves by one step, which changes up to 64 tiles in the demo. That is 21 ms of transfer (calculated) and up to 4.1 million cycles for each step of the clip, which lasts 125 ms at 120 BPM.

The firmware builds `vave-canvas` at `opt-level = 3` and `vave-ui` at `"s"`. The next table compares the levels in the first scene, with a build of `vave-drawing-cost` that draws only overviews. It was made before the overview had the breakwater:

| Level 3 for | Size, bytes | Whole overview, million cycles | Slowest step, part of a block |
| --- | --- | --- | --- |
| Neither | 335,772 | 7.84 | 12.4% |
| `vave-canvas` | 340,984 | 5.41 | 7.9% |
| Both | 395,112 | 4.44 | 7.3% |

Level 3 for `vave-ui` saves another million cycles and costs 54 KB of flash, so the firmware does without it.

#### 3.2.1. The Packed Icons and Characters

The 360 icons and characters have 90,386 pixels. With 4 bits for each, the pixels took 46,178 bytes and their index about 6.7 KB. The packed ones take 11,675 bytes. The index adds about 2,050 bytes, and the tables of the model add 664 (counted).

- Each shape is a code of its own, made with a range coder. A static model gives the chance of each decision: whether a pixel is empty, whether it is full, whether it equals one of four neighbours, and at last its value.
- The model adds up weights of the pixels around it, of the one at the same distance from the other end of the line, and of the one across from it. The weights are in `scripts/shape-model.json`. `just interface-shapes-train` fits them again, which saves space only after many icons have changed.
- Each shape is packed in the best of its 8 turns and mirror images.
- A decoder with these inputs cannot draw parts of a shape, because each pixel depends on the ones before it. `Unpacked` therefore keeps the unpacked shapes in 16 KiB of RAM, and a shape is unpacked once for all strips. The fullest screen needs 6,872 bytes. When the memory is full, all shapes leave it.
- Unpacking takes about 190 to 420 cycles for each pixel, with the start of the shape included, and small icons cost the most for each pixel (estimated). When a step runs out of cycles, the next one goes on with the next line of the same shape.
- An icon that is unpacked is drawn in 48% to 72% of the cycles that the old tables needed (estimated, for icons from 20 by 20 to 90 by 90 pixels), and it reads no flash.

A strong model that learns while it packs, and that uses the same kinds of neighbours, took about 11,440 bytes for 361 shapes (estimated). The packed ones took 11,785 bytes then, which is 3% more. This is no lower bound for a description of another kind, such as outlines.

This table compares screens with many icons, before and after the change. The first drawing includes the unpacking of every shape that was not there yet. The figures come from a build of `vave-drawing-cost` that draws only these screens (estimated on 2026-12-31):

| Screen | First drawing before, million cycles | After | Slowest step before, part of a block | After |
| --- | --- | --- | --- | --- |
| First screen of the drum kit | 5.19 | 9.89 | 12.6% | 15.0% |
| First screen of a synthesizer | 4.52 | 5.27 | 12.5% | 12.5% |
| Page 1 of a snare whose values are too fast for the display | 5.24 | 11.41 | 13.5% | 15.7% |
| Page of an EQ | 4.10 | 4.60 | 18.2% | 18.2% |
| Question about unsaved changes | 2.79 | 4.91 | 10.7% | 10.1% |
| Settings of a recording | 2.78 | 3.38 | 11.0% | 12.0% |

The other tables of Section 3.2 were made before the shapes were packed. A first drawing now costs up to 6.2 million cycles more in the measured screens, and the slowest step of these screens is as long as before.

### 3.3. The Projects

The list shows the four places as cards. A card shows the 16 clips of its project in small, a row for each track, and the number of the place. An empty place shows a plus sign. The number of the open project is white, and the others are grey. The list has no names, because no screen can enter one yet.

SELECT moves the selection, which starts at the open project, and SEL opens the selected place. The first four white keys stand for the four places. A key selects its place, and the key of the selected place opens it. The light of that key pulses, and the other three are solid, also for empty places. These controls and lights are decided (OD-171).

An empty place opens an empty project. If the selected project is already open, SEL and its key only lead back to the overview. Because the open project is selected at first, one press of its key is enough. Until a project opens, the music goes on.

If the open project has unsaved changes, the interface asks for a save before the other project opens. `Interface::set_asks_to_save` turns the question of Section 4.1 of `docs/design/interface.md` on. By default, there is no question, as OD-59 says. No screen changes the setting, so the prototype and the page of the simulation turn it on.

These points are proposals:

- SELECT moves only between the two buttons, and the green one is selected first. The third choice, to cancel, has no icon, because HOME is enough for the owner. HOME leads to the list.
- On the question, SEL, SAVE, HOME, and PLAY/STOP work, and so does GLO with HOME or EDIT. The other buttons and the keys do nothing.
- SAVE saves the open project on every other screen, but only if it has unsaved changes and the song is stopped (OD-18). Otherwise SAVE is dark and does nothing.
- The green and the red are `green9` and `red9` of the palette of Radix [RADIX]. The owner agreed to both, although the red is close to the colour of track 1.
- A change of a note, a chop, a value of a sound, an effect, a modulator, a macro, what they or key tracking move, or a value of the mixer, including mute and solo, makes a project unsaved. So does an undo, even one that leads back to what was saved. A launch and a throw do not.

The interface does not store anything itself. `Interface::project_request` returns what the keeper of the projects is to do, which is to save the session in a place, to open, copy, or delete the project of a place. The keeper takes as many steps as it needs and then calls `Interface::finish_project_request` with a `RequestOutcome`, which is `Done` or `Failed`, and with what the place holds now. The keeper reads this from the flash, also after a failure, so the list never shows what the interface only expects. After a failed deletion of the open project, SAVE is lit, because the session may be all that is left of it. After a failed save, the project stays unsaved and no other one opens. After each failed request, a red crossed-out disk covers the middle of any screen for 1 s, or until a later request succeeds (proposal). While a write takes longer than 0.2 s, a green disk covers the same place until its end (proposal). Until the call, the interface takes no presses and no turns. The song is stopped before each request (OD-118), and all notes of a take go into the song first, also those of keys that are down.

EDIT opens the actions of the selected project (OD-173). These points are proposals:

- The left card copies the project into the first empty place, which is selected afterwards. The copy is what was saved last, without unsaved changes. The card is grey if no place is empty. A new project that is open takes its place even before it is saved.
- The right card asks whether to delete the project. SEL deletes it, and HOME leads back. If the project is open, an empty one opens in its place.
- Both stop the song first, because they write to the flash.
- EDIT is dark on an empty place, which has nothing to copy or delete.
- A project that nothing can open shows a red forbidden sign. SEL on it only shows the sign of a failed request, and the only action for it is to delete it. The list does not say whether the project is damaged or comes from a newer firmware.
- A small red exclamation mark on a card says that the newer version of this project is damaged, and that the older one opens. The damaged version keeps its place in the flash, so with 4 projects no other one can be saved. A deletion of the marked project makes room, and so does a save of it. If the older version is a deletion, the card shows the red forbidden sign, because nothing can open.
- With a battery below the limit of the device, nothing writes (Section 5.14 of `docs/design/interface.md`): SAVE is dark, and so is SEL on the actions and on the green card of the question. If the open project has unsaved changes, opening another one then always leads to the question, with the red card selected, so that the user can discard them.

An interface has the list only after a call of `Interface::offer_projects`. With a place for the session, the interface stays on its screen. Without one, it shows the list at once, and only SELECT, the white keys, SEL, and EDIT work there until a project is open (OD-60). The first project is then selected, because nothing stores which one was open last. An image that cannot save leaves the call out, so that HOME does nothing on the overview while no track is armed, and SAVE does nothing anywhere. That is the setting of `vave-firmware` and of the test builds. `vave-firmware-store` makes the call.

`Keeper` of `vave-demo` keeps the projects in the store of `vave-project`, in any flash that implements `ProjectFlash`. `write_project` turns the session into a `Project`, and `open_project` turns one back into a session. Both use the same tables as the sound, so a value that a screen gets later is stored without further code. A project keeps the song, the chops, the sounds, the insert effects, the delay and the reverb, the modulators, the macros, and the key tracking with their targets, the mixer with its mutes, the tempo, the key and the mode, the launch quantization, and the settings of a recording. A save writes the key and the mode of the project, also after a scene has set others. It leaves out:

- The solos and the throws, which belong to a performance.
- The settings of a kind of modulator that a slot does not use. They come back with their defaults.
- The volume of the whole mix, which MASTER sets.

A level from 1 to 4 in the mixer lies below the lowest gain of the engine and comes back as 0, which sounds the same.

A later build can store something that this session cannot hold. The next save would lose it without a message, so `open_project` refuses such a project, which stays as it is in the flash. This is a project with:

- Another instrument on a track, or an insert effect or a shared module that no screen has.
- A connection that no screen can make: from the level or the random value of a note, from key tracking on a track without a synthesizer, or scaled by a second source.
- An empty slot.
- A value of the whole sampler or of a note effect other than its default. A chop keeps its own values.
- Note effects on the track of the drum kit or of the sampler.
- A level, a pan, or a send between two steps of the mixer.
- Another volume of the whole mix than the default.

A test changes each value of the patches and of the mixer in turn. It checks that the project is refused or that a save writes the same bytes.

A save fails if the only room holds a newer, damaged version of another project (`SaveError::DamagedCopy`). The interface has no question for this case yet and shows the sign of a failed request. After each failed request, the keeper reads all places again, so the list then marks the project that is in the way (Section 3.3). Deleting it there makes room. If the damaged version belongs to the project that is saved, the save replaces it without a question, because the user has asked to save over it.

A write goes on in steps, and the keeper calls a function of its caller after each one. It needs `KeeperMemory`, which holds one `Project` and a `Patch`, about 16 KB, and the flash. An empty project as the start value of this memory would take the same room in the flash image, and a new one made at run time needs 32 KB of stack. The memory of `vave-firmware-store` therefore starts as zeros, which take no room there, and `KeeperMemory::clear` empties it where it lies. The compiler checks that zeros are a valid value, which is one reason why `Chop` stores its end as a plain number. The notes and pages that no clip uses keep their zeros. No code reads such an item, because the song writes the whole item when it takes one. The function that opens the projects at the start takes the memory from its cell, empties it, and only then gives it to the keeper. The main loop on CPU0 owns the keeper and holds the only reference, so neither an interrupt nor CPU1 can read the memory. `RamFlash` is a flash of 80 KiB in RAM for the prototype and the page, whose projects are lost at the end of the program. `ProjectMemory` of `vave-ui` is a simpler keeper for the tests of that crate, which have no sound.

### 3.4. The Breakwater

The module `breakwater` holds the breakwater on the overview (OD-54, Section 5.15 of `docs/design/interface.md`). It computes the water, and the tetrapods are fixed pictures in the module `tetrapods`. `Canvas::sprite` draws such a picture, with 4 bits for the colour of each pixel, and `Canvas::ground` draws the water below its surface.

`Interface::move_water` moves the water at most every 40 ms, and only on the overview. The caller calls it once after each complete picture, with the time of the round from `Schedule::round`. A move takes the newest loudness, passes the older ones on by 16 columns, and computes the surface and the drops once for the three strips that show them. The surface is the sum of two sines, whose height and speed follow the loudness. A hit throws up spray if it is loud and its loudness is at least a quarter above that of the last move. `vave_mod::hash` scatters the drops. At most four hits have spray in the air.

The loudness needs no lock. The sound calls `Session::set_peak` for each track after every 256 frames, which are two blocks, and the interface reads the session between two blocks. Both run in the same loop on one core, so neither interrupts the other. Next to the peak for the meter, `set_peak` keeps a second value of one byte for each track, which falls by half in about 0.1 s at this rate. A caller with another rate changes the fall. A single read therefore still finds a hit that fell between two moves. If another core renders tracks, it can pass these four bytes on in one aligned word that only it writes (proposal). That needs no atomic read-modify-write operation. No source says when the other core sees the word (HW-7 in `docs/rust-coding-standards.md`), and a late value would only move the water late.

The water has the lowest priority of all drawing:

- `Picture::draw_next` leaves out strips in which only the water moved. A picture therefore takes as many steps as without the water, which a test checks.
- `Schedule` starts a round every 40 ms. A round draws the water to its end with `Picture::decorate_next`, a step at a time, and then the picture. After that, it moves the water once for the next round. The water comes first because its time hardly changes from round to round. Behind a picture, it came later in each round in which many clips changed, and stood still for up to 65 ms with effects and modulators on each track (calculated by the model of Section 8.2 of `docs/design/instrument.md`). If the picture is not complete when the next round is due, it stops for one move of the water and then goes on at the same strip. It gets at least 20 ms in each round, so it always ends. No move is left out and none is cut in two. A change of the screen waits for at most one move of the water.
- Before 2026-12-29, the water had a clock of its own, and a picture that was due interrupted it. Two clocks of about 40 ms drift against each other, so some moves were never drawn, and the owner saw the display skip. Section 8.2 of `docs/design/instrument.md` has the figures.
- `Picture::decorate_next` still lets a picture interrupt it, for a caller without `Schedule`. The water then goes on at the tile where it stopped, and what has changed before that tile waits until the other strips had their turn. A single step in each break therefore reaches all the water, which a test checks.
- The selected track has a frame that reaches into the first strip of the breakwater. A change of the frame counts as a part of the picture and not as water.
- The sound comes before both, because a step of the water has the same limit as any other step. The table in Section 3.2 has a row for the loudest hits. The computation of a move comes on top, with 25,000 to 42,000 cycles or 2.6 to 4.5% of a block (estimated by `just device-drawing-cost`).

The owner chose waves that show bass, mids, and treble in different ways (OD-222, Section 5.15 of `docs/design/interface.md`). They are not built, and this section describes the present water, which follows only the loudness. The new waves need three things that the code does not have:

- Filters that split the sum of all tracks into the three parts. `Session::set_peak` gets only one loudness for each track.
- A value of each part for the interface, in place of the loudness of the tracks.
- A computation of the surface with random ripples. A move is estimated at 50,000 to 80,000 cycles by counting operations, which is 5% to 9% of a block.

Only the tiles that differ are sent. Three of the 30 strips hold the water, so a move sends at most 24 tiles, which take 7.7 ms at 12 MHz (calculated). In the demo, a move sends 11 to 13 tiles on average, and one of quiet water about 7 (measured on the host).

### 3.5. The Global Values and the Battery

The module `battery` turns the counts of the battery into the bars of Section 5.14 of `docs/design/interface.md`, and draws the battery indicator. The interface reads no hardware. The caller passes the last count, or none, and whether a USB host is connected to `Interface::set_battery`, as often as it likes.

`Interface::advance` takes a reading of this count every 100 ms, which is about how often `fm1` measures it (Section 8 of `docs/research/hardware.md`). The median of the last three readings leaves out a single wrong one. A reading moves the smoothed count by an eighth of the way to this median, so the count follows a jump with a time constant of about 0.8 s (calculated). The interval, the median, and the eighth are proposals. A bar changes after three readings in a row for which the smoothed count is 4 past the threshold. The warning of a low battery is therefore the same as one bar or none, and needs no limits of its own: the second bar goes below 557 and returns at 565.

`Interface::set_write_limit` takes the count below which the device writes no project. The last count decides at once when it is lower or missing, because the firmware refuses with it too. Three readings in a row from the limit on turn SAVE, the copy, and the deletion on again, so that a count at the limit does not make their lights flash. A device that makes no such call, such as the prototype and the page, which keep the projects in RAM, needs no battery for them.

The first bars wait for three readings, and use their median without smoothing and without the hysteresis. While a count is missing, the bars stay as they are.

The global values are the screen `Screen::Settings`, which GLO with EDIT opens from every other one. HOME leads back to the screen before. Section 5.18 of `docs/design/interface.md` describes its picture and its knobs.

- `Session` changes the four values with commands to the sequencer, and the seed with an edit of the song. It keeps the old value in the history, where the tempo has one key and the key and the mode share one.
- A knob at its end records no step.
- `Session::settings` returns the tempo, the key, and the mode as commands for a sequencer, so a project that is opened brings its own back. The seed belongs to the song.
- A seed above 9999, which only a loaded project can bring, stays until the user turns the knob down.

The settings of a recording are the screen `Screen::Recording`, which GLO with REC opens (Section 5.19 of `docs/design/interface.md`). `Session` changes them with `Command::RecordSettings` and keeps the old ones in the history. `Session::settings` returns them, and `Settings` of `vave-project` has a place for them in the flash.

`Interface::advance` stores one recorded note per call, so a take reaches the clip while it plays. The undo is `undo_recorded`.

`Interface::sign` returns what shows over the screen for a short time: a failed request for a project, the beats of the count-in, or a note without a place. `Shown` holds it, so a new sign draws only its own rows again. The keys record at full level, because the interface reads no strength of a press. Section 6.4 of `docs/design/sequencer.md` says what REC does.

These are the sources of the count:

| Program | Count | USB host |
| --- | --- | --- |
| `vave-firmware`, `vave-firmware-test` | The scan of the panel measures the battery | The service interrupt says whether a host has a connection |
| `vave-prototype` | The scan of the panel measures the voltage that the emulator gives, which is a count of 640 on the page. `just check-device-prototype` sets a lower one and checks that the page changes. | Never, because the image has no USB |
| `vave-web` | Always 640, the count that the emulator gives, too | Never |
| `vave-drawing-cost` | 540 for one bar and 640 for three | Always on the measured battery screens |
| `just interface-screens` | None, 620, 575, 545, and 515, so that each state has pictures | On two of the pictures of each place |

### 3.6. The Effects

The modules named `effects` hold the insert effects, their screens, and what the controls do there. The parameters, their ranges, and their defaults come from the tables of `vave-engine` (Section 7.3 of `docs/design/engine.md`), and the page of a kind only names their numbers. A test fails if a parameter has no control.

FX opens the three slots of the selected track, side by side above their knobs. `slot_card` draws the icon of the kind and the way of the sound (Section 5.10.1 of `docs/design/interface.md`), and `kind_icons` is the only place that gives a kind its icon. The controls there are these:

| Control | Function |
| --- | --- |
| SELECT | Selects a slot |
| ALGORITHM | Changes the kind: none, filter, distortion, EQ, compressor, gate, ring modulator |
| Knobs 1 to 3 | Turn the `Mix` of slots 1 to 3. They do nothing for an effect that is off, whose value is dim, and for an empty slot, which has no value. |
| Knob 4 | Switches the effect in the selected slot on with a turn to the right, and off with one to the left (proposal). Only `switch_effect` and the last card of `chain` know this. |
| LFO, held | Knobs 1 to 3 assign the modulator to the `Mix` of the slots that are on (Section 3.7). The cards then show the icons of the kinds. |
| EDIT | Opens the page of the effect in the selected slot |
| Keys | Play the instrument |

| Page | Knobs 1 to 4 |
| --- | --- |
| Filter, page 1 | `Type`, `Cutoff`, `Resonance`, `Slope` |
| Filter, page 2 | Free, free, free, `Mix` |
| Distortion, page 1 | `Drive`, `Bias`, `Tone`, `Mix` |
| Distortion, page 2 | `Level`, free, free, free |
| EQ, page 1 | `Low gain`, `Mid 1 gain`, `Mid 2 gain`, `High gain` |
| EQ, page 2 | `Low freq`, `Mid 1 freq`, `Mid 2 freq`, `High freq` |
| EQ, page 3 | Free, `Mid 1 Q`, `Mid 2 Q`, `Mix` |
| Compressor, page 1 | `Threshold`, `Ratio`, `Knee`, `Makeup` |
| Compressor, page 2 | `Attack`, `Release`, free, `Mix` |
| Gate, page 1 | `Threshold`, `Attack`, `Hold`, `Release` |
| Gate, page 2 | `Floor`, free, free, `Mix` |
| Ring modulator | `Frequency`, `Mix`, free, free |
| Delay | `Delay note`, `Delay time`, `Feedback`, `Delay level` |
| Reverb | `Decay`, `Reverb level`, free, free |

These points are proposals:

- The `Mix` on the page of an effect is the same value as on the screen of the slots.
- SELECT chooses the `Type` of a distortion on both of its pages. The panel shows the name and the place of the type among the 8 of them. SELECT does nothing on the pages of the other kinds.
- `Resonance` is dim with a slope of 6 dB per octave, `Slope` is dim for the band, and `Bias` is dim for the type `Rate`, because these have no effect then. The page of a synthesizer dims `Resonance` in the same way.
- ALGORITHM also changes the kind on the page of an effect, but only the slots offer none, because the page of an empty slot would have nothing to show.
- A new kind starts with the defaults of the engine and forgets the values of the old one. The undo brings them back.
- `Delay time` is dim unless `Delay note` is `Free`, because it has no effect then.
- A detent of a value in decibels is half a decibel.
- The screen of the slots has no card for the sends. They open from the mixer.
- The keys do nothing on the screen of the delay and the reverb.

The page of an effect has no switch, because the owner decided that the effects are switched on the screen of the slots.

The curve of the filter follows its values, with its slope, as do the pictures of the delay and the reverb roughly. The picture of a distortion shows two periods of a sine of 690 Hz with 0.7 of full scale behind the drive, the bias, the type, and the mix. `BentWave` of `vave-dsp` computes it with the curves of the sound. It leaves out the tone and the antialiasing, and shows the offset that the bias gives, which the sound does not have. The picture of an EQ shows the level that it gives to each frequency from 20 Hz to 20 kHz, with 24 dB above and below the middle. `Response` of `vave-dsp` computes it from the numbers with which the equalizer filters. The picture of a compressor shows the level behind it for each level of a constant sound from -60 to 0 dB, from the threshold, the ratio, the knee, and the makeup. `compressor::Response` of `vave-dsp` computes it with the formula of the sound. The picture of a gate shows how it opens and closes for a short sound, with the floor below, and a line at the threshold. The widths of its times are the roots of their settings, so they compare the times and do not measure them. The picture of a ring modulator shows one period of a sine with its carrier. The rate of the carrier in it rises more slowly than that of the sound, which would be too dense to see. The pictures do not show the `Mix` of an effect yet, apart from those of a distortion and a ring modulator, because this would need the phase of the filters.

### 3.7. The Modulators

Each track has four modulators, and `Modulation` in the session holds their kinds, their values, and up to 32 connections. A change of the kind keeps the values of the other kinds and what the modulator moves. The tables of `vave-mod` give the names, ranges, and defaults, so no value is copied by hand.

`Screen::Modulators` shows the four modulators of the selected track, and `Screen::Modulator` the pages of one. The place of each value is a proposal:

| Kind | Page 1, knobs 1 to 4 | Page 2, knobs 1 to 4 |
| --- | --- | --- |
| LFO | `Shape`, `Rate`, `Phase`, `Skew` | `Restart`, `Polarity`, `Division`, free |
| Envelope | `Attack`, `Decay`, `Sustain`, `Release` | `Hold`, `Bend`, free, free |
| Steps | The value of the selected step, `Length`, `Rate`, `Slew` | `Restart`, free, `Division`, free |
| Random | `Rate`, `Smoothness`, `Range`, `Step` | `Restart`, `Polarity`, `Division`, `Repeat` |

- Each modulator runs once for the track (OD-230). Section 5 of `docs/design/modulation.md` says how an envelope follows the notes.
- The white keys select a step on page 1 of the steps, and play the instrument on every other page.
- LFO held alone only lights EDIT. After the first turn of ALGORITHM or of a knob that has a parameter there, the screen shows the curve of the selected modulator and the amounts in place of the values. A knob without one changes nothing.
- One detent changes an amount by 1%. An amount of 0 removes the connection. A connection that finds no free place is refused.
- All four modulators share the 32 connections, whatever their kinds. After a refused connection, the numbers and the dots of the modulators that use up the connections are red until the next turn or press (proposal).
- A dot on the card of a modulator stands for each value that it moves. With more than 8 values, the card shows their number.
- A yellow bar over each value that a modulator moves shows the range that the modulators can reach together. It follows the polarity and `Range` of each modulator.
- A line on that bar marks the value that the user set, and a yellow dot the present one. The number stays at the set value.
- The engine reports the present values as it has applied them to the sound (the owner asked for moving values and pictures on 2026-12-29). `Interface::advance` tells the session which moved values the screen needs, up to 12 for each track. `Session::shown_parameters` lists them, `vave-demo` passes them to `TrackInput::with_shown` and gives the answers back with `Session::set_shown_values`. `Session::sample_values` takes one sample of all values. The caller does this when a round of `Schedule` begins, so all parts of a picture agree, also when a picture takes longer than a round.
- The engine knows a value of a hit in the curve of the instrument table, and the screen shows it in that of its drum model. `Session::reported_curve` returns the first one, which turns a reported value back into a place. A test compares every page of each drum model, with values that the engine moves, with the same values set by hand.
- Each picture names the values that it reads (`drawn` in `vave-ui`). The session asks for these and for those of the knobs, and only a change of a named one draws the picture again. A test changes every value on every page and compares.
- A value that differs between voices, as with key tracking, is reported for the voice that started last. When this voice ends, the screen shows the value of the track. A modulator goes on moving its values in silence, because the engine applies it then too (proposal).
- The pictures of an insert effect, a synthesizer, a hit, and a chop are drawn from the moved values (the owner asked for this on all pages on 2026-12-29). A change draws only the rows of the picture, and a dot that moves only its own rows. On the first screen of a synthesizer, the pictures lie in the cards, so a change draws the whole screen.
- A value that turns back and forth more than 6 times in a second would look like a slow movement at 25 pictures in a second. The bar then becomes thick and bright without a dot, and the picture shows the whole area that the curve crosses, from five curves along the way. Nothing moves there. The dots at the corners of a curve disappear. The tile of the output and the voices become five discs along their way. The wave of a hit is dim and has the middle of the values, because the area that it crosses would hide the loudness. The dot returns below 4 cycles in a second, so that a value between both rates does not change its look all the time (proposal).
- The values of a hit belong to the whole track. A modulator that restarts with each note therefore moves them back with each note of any hit, in the sound as on the screen.
- A modulator moves the level, the pitch, the pan, the cycle, and the length of all chops, and the page shows those of one. `Session::place_on_card` combines the reported value with the setting of the chop as the sampler does: it multiplies the levels, adds the pitches and the pans, and multiplies a cycle or a length by the octaves of the reported value. The bar of a cycle or a length therefore shows twice the amount, because the parameter that shifts all chops has twice the range of the value. The waveform on the page follows the level. The 16 waveforms of the grid show the set levels, because a change there would draw the whole screen (proposal).
- On the mixer, and on the overview without an armed track, each knob belongs to another track. The modulator with the selected number of that track then moves the value, and the turn also selects the track, whose modulator the screen shows (proposal). A turn that cannot assign anything changes nothing, also not the selected track.
- The mixer shows the reach of the modulators as a yellow line beside each slider, with the same dot. The overview shows neither.
- Another kind of effect in a slot, or none, takes back the connections to that slot. One undo brings the effect and its connections back. An effect that is off keeps them.
- Only parameters that `vave-mod` lets a modulator move can be assigned, so choices cannot. `Interface::destinations` returns the parameters of a screen, and `Session::parameter` their values, so a further screen needs an entry in both.
- `ModulatorCurve` of `vave-mod` draws each curve with the functions that the sound uses. After each block, the track reports the position of its modulators, and `Session::set_modulator_positions` takes them for the moving point. A point that moves redraws only its rows.
- `Session::modulator_curve` gives a random modulator the seed of the project and the number of the track, as the patch gets them, so the curve shows the values that play.
- `Screen::Connections` lists the connections of one modulator, four at a time, in the order of their places among the 32. A row shows the module, the parameter, and the amount. The module is the instrument, the hit with its number, the slot of the effect among the three, or the channel among the four tracks. A small number tells the oscillators and the bands of an equalizer apart, because they share their icons. Above the rows stand the number of the selected connection and the count.
- In this list, SELECT chooses a connection, and knob 1 changes its amount. At 0, the connection is removed. Its row stays, dim and with 0%, until another one is selected, so that a turn that goes on changes no other connection. A turn back creates the connection again in its old place (proposal).
- An undo or a redo in the list selects the connection that it changes, also that of another modulator of the track. The keys play the instrument there.
- LFO with EDIT opens the modulators of the selected track. This is an assumption of the project, which the owner has not confirmed. The owner decided that no view shows all 16 modulators of a project, and that a button is on one screen either pressed or held.

Section 3.9 describes the macros and key tracking, which the user assigns in the same way.

These parts are missing: the switch between one direction and both for the envelope and the steps, an assignment to a single chop, on the delay and the reverb, and on the pages of the modulators, and the values in a stored project.

### 3.8. The Type and the Engine of a Hit

On the first screen of the drums, a key or SELECT selects a hit, PRESETS changes its type, and ALGORITHM its engine. On the pages of a hit, ALGORITHM changes the engine, and PRESETS does nothing. The types and engines are those of `HitType` and `HitEngine` in `vave_engine::kit`:

| Type, in the order of PRESETS | Engines, in the order of ALGORITHM |
| --- | --- |
| Kick | 808, 909, FM |
| Snare | 808, 909, FM, Noise |
| Clap | 808, 909, Noise |
| Closed hi-hat, open hi-hat, cymbal | 808, FM, Noise |
| Tom, rim shot | 808, 909, FM |
| Claves, cowbell | 808, FM |

These details are proposals:

- Both knobs stop at the ends of their lists. ALGORITHM passes over an engine that has no sound for the type, such as the 909 for a hi-hat, so no choice is silent. A test plays all 29 of them.
- A new type keeps the engine if this has a sound for it. Otherwise, it gets the first engine that has one.
- A new sound starts with its own values. `Level`, `Pan`, and `Choke` stay.
- The hit plays once with each change, at most every 100 ms, as a chop does in its editor. A press or another choice of the hit takes back a sound that still waits. If the song plays a clip that holds the hit, the clip plays the new sound at its next note instead.
- A hit that sounds keeps its old sound until its next note, so a change makes no click. A test compares its samples with those of a hit without a change.
- The card of a hit always shows the type as its icon and the engine as its text. The rows of the step editor have the same icons. No overlay is needed therefore.
- An undo takes back a whole turn of a knob with all values, and selects the hit. `UndoKey::Hit` keeps the 12 values of a sound in two entries of the history, and a turn of one of these values uses the same entries. Each stored value has exactly one key, so the order of the entries in a step makes no difference. A test compares the session before and after steps with random changes.

These parts are missing: the recordings of the 909 and of other machines, the congas, the ride, and the maracas, and a judgement by ear of the values for FM and noise (Section 7.2 of `docs/design/engine.md`).

### 3.9. Macros and Key Tracking

Each track has four macros, and a connection can read a macro or the pitch of a note in place of a modulator (OD-233). Section 5.10.4 of `docs/design/interface.md` gives what the user sees, and its details are proposals. The engine and `vave-mod` have both sources, so only `vave-ui` and `vave-demo` hold code for this:

| Part | Function |
| --- | --- |
| `Assignment` | Names its `Source` of `vave-mod`. The undo stores it as one byte, which exists only in RAM. |
| `sources` in the module `modulators` | Lists the sources that a kind of track offers: modulators 1 to 4, macros 1 to 4, and, for a synthesizer, key tracking. Note level and note random each need one more entry and a badge. |
| `Modulators::macros` | The values of the 4 macros |
| `ModulationView` | Holds the selected modulator and, beside it, a selected macro or key tracking. The screens of the modulators read only the first one. |
| `Interface::turn_macro` | Changes a macro of the armed track by 1% for each detent, and shows it for 1 s after the last turn. A free macro does not turn. |
| `draw/macros.rs` | Draws the four macros in the strip of the breakwater, whose water stands still meanwhile |
| `modulators::follow` in `vave-demo` | Passes the source of each connection on, and sends the values of the macros as parameters 0 to 3 of the channel |

- `Interface::destinations` returns nothing on the overview while a track is armed, because its knobs then turn macros, which no source can move.
- A connection from key tracking to a value of the synthesizer runs once for each voice. `vave-mod` allows 16 of these per track, and the synthesizer has only 9 values that key tracking can move for each voice. The interface therefore needs no message for this limit, and a test fails if the engine gets more than 16 such values.
- A turn of a macro is one step of the undo, together with the turns that follow at once.
- A macro that moves a value of the chops starts no chop. A chop that sounds already follows the turn from its place in the recording.
- During a take, a knob of the armed track turns its macro and records nothing. The undo takes the turn back before the notes that were played earlier (Section 6.4 of `docs/design/sequencer.md`). The sign of a count-in lies above the strip of the macros, so both show together.
- The tests in `vave-demo` compare samples. A macro at 0 gives the same samples as no connection, for a value of the synthesizer, a hit, the chops, an effect, and a channel. A chord with key tracking on the cutoff equals the sum of its notes played alone, so each note keeps its own value.
- A stored project holds the macros and their connections. A test puts the patch of a track into a `Project`, stores it, loads it again, and compares. No screen writes a project into the flash yet.

These parts are missing: key tracking for the notes of a drum kit or a sampler (question 6 in Section 11 of `docs/design/modulation.md`), and the automation of a macro (question 70 in Section 6 of `docs/design/interface.md`).

## 4. The Image `vave-prototype`

The image runs the `App` of `vave-app`, as the firmware does (Section 3 of `docs/design/instrument.md`), and adds the notice on its first screen and lines in the log. It always plays in stereo, because it is heard through the speakers or headphones of a computer. The firmware does so only with a plug in its jack (Section 6 of `docs/design/instrument.md`). One core renders the sound and draws. The main loop hands over a finished block of 256 frames, renders the next one, and uses the time that is left to draw one step of a picture after another. An interrupt scans the panel every 200 us with the same source file as the firmware (Section 5 of `docs/design/instrument.md`). The lights and the handling of a full queue are therefore the same too. When a block comes late, the image writes a line to the log and takes a voice away (Section 4.2.10 of `docs/design/engine.md`).

The image is for the emulator only. It has no recovery core, starts no watchdog, and does not switch the clock. These things keep it away from the unit:

- Its first screen says that it must never be flashed, and stays until a key or a knob is used.
- `device-package`, `flash-check`, and `flash` accept only `vave-firmware`, `vave-firmware-test`, `vave-firmware-store-read`, `vave-firmware-store-sector`, and `vave-firmware-store`.
- The check of a package rejects an application that holds the address of the log register, whatever name the file and the package have (Section 4.3 of `docs/design/flash-gate.md`). This image writes its log there.
- The pages offer no package of it. The page of the emulator holds the plain image, and the check of a package rejects that file because it does not name the FM-1. M-Flasher 0.13.0 does not accept it as a package, because its header has a wrong CRC, or as a full backup, because it is too short. It does not accept it as a bootloader either.

`just check-device-prototype` plays a script on the image: it starts clips and the whole song, and expects sound in both channels, a difference between them, no gap as long as a block in the song, and a new screen after the keys that open one. A clip of drums and the song must reach 3,000 of 32,768, a new screen must differ in more than a tenth of its pixels, and at most 8 of 32,768 counts as silence. These limits are choices of this project. The script takes more than 30 s of emulated time. It does not judge how the image sounds or looks.

These points do not stop a person who makes a package of the plain image with another tool. `check-device-self-test` packs the image in a form that only an emulator reads, to show that the check rejects such a package too.

### 4.1. The Sounds

The crate `vave-demo` connects the session of `vave-ui` with `vave-engine`. `Sound` holds the four tracks, their patches, and the mixer. Its patches hold a drum kit, a sampler, and two synthesizers, which have the note effects of a melodic track. The insert slots take the effects of the session, and each track starts with four LFOs that move nothing.

Before each block, `Sound` compares what the screens changed with the patch of the track. It compares only the changed part, which is the instrument, the channel, the inserts, or the modulators. A new module in an insert slot also marks the modulators, because the connections to the old one go with it.

Every value that a screen can change changes the sound, and a test turns each knob of each page of a hit and a synthesizer. Another test does this with one value of each kind of insert effect, and with one of the delay and one of the reverb. A level or a send of the mixer has the gain of its value squared. The table lists what the engine has and no screen reaches:

| Part | State in this version |
| --- | --- |
| Macros, key tracking, and note effects | The patches follow the macros and the connections of the session (Section 3.9). They have no other note effects than those of a melodic track. |
| Recordings as hits of the kit | None on the screens |
| Plan under overload | Not used. After a late block, the sampler loses its second voice if two chops sound, and otherwise the pads lose a voice. |

The value `Breaks` chooses between the recordings of `assets/breaks/`, which the caller lends, and two breaks of 2 bars that are computed at the start. The release build and the page of Section 5.2 play the recordings. The computed ones are made from simple drums, with an echo for the room, and coded with 3 bits for each sample. They take 53 KB of RAM in a `ComputedBreaks`, which only a program that uses them holds.

The owner heard "some weird ringing / harmonics" in the computed breaks, and named the kicks. The echo for the room is the main cause (calculated on the host for the first kick alone):

| Part | Finding |
| --- | --- |
| Echo | Its four delays feed back and ring at fixed pitches. The strongest one below 500 Hz is at 445 Hz, with a gain of 9.4 dB and a decay of 60 dB in 0.64 s. From 200 to 300 ms after the kick, the echo is 3.5 dB louder than the kick itself, and from 300 to 400 ms 14 dB. |
| 3 bits | The noise lies 19 dB below the kick in its first 50 ms, and 32 dB or more below it from 50 to 300 ms. |
| Interpolation | With the straight line of that build, the error lies 37 dB or more below the kick up to 300 ms, and 33 dB from 300 to 400 ms. The present filter has a smaller error (Section 4.2.1 of `docs/design/engine.md`). |
| Drive | It raises the band from 200 to 600 Hz by about 18 dB against the lowest band, which are harmonics of the kick. The echo raises the same band by another 5 to 11 dB. |

With 11 bars of breaks, `fill_with_demo` puts one bar on each of the first 11 chops, the quarters of the first bar on the next 4, and its first half on the last one (proposal). All 16 have the speed `Stretch` with cycles of 35 ms, so they keep the pitch of their recordings at the 165 BPM of the song, and a turn of the cycle is heard (proposal).

An empty project puts the same bars on the chops, with the speed `Tempo`. The cuts are even divisions, and the owner makes the final ones by hand (OD-91).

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
| `breaks.bin` | The breaks of the firmware from `assets/breaks/`, which the module does not contain. A module that gets another file does not start. |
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

- Of recordings, it holds only `assets/breaks/breaks.bin`, unchanged and as a file of its own (OD-137 in Section 3 of `docs/design/architecture.md`). It holds nothing else that is made from a recording, such as a picture of a waveform. The page and `licences.txt` give the credit and the disclaimer of the licence note in `assets/breaks/`.
- It holds no code of the manufacturer and no package that a person could install on a device.
- `licences.txt` names every part that is the work of others, with its licence.
- It names no person, computer, or directory.
- It sends no request to another server.
- It has passed a review of these points since its last change.

## 6. Open Questions

1. How much of one core the interface needs on the unit is not known. The emulator counts one cycle for each instruction, and the chip needs more. In a first test on the unit, the simple sounds that `vave-demo` had until 2026-12-28 took 2.1 to 2.4 times this plain count. They left nearly no time for drawing while a song played (Section 2.4 of `docs/research/hardware.md`).
2. The names of projects, deleting them, recordings for the hits of the drum kit, and three of the four engines of a synthesizer are planned and not built.
3. The speed of the simulation on a real phone is not measured.

## 7. Changes for the Real Firmware

These points came up in the review of the first version. They are recorded here and not built.

- The interface changes the session directly, also in the present firmware. This works because CPU1 reads the session only during a block, while the main loop of CPU0 waits or renders (Section 6.1 of `docs/design/instrument.md`). If CPU1 ever renders ahead, as Section 6.1 of `docs/design/architecture.md` proposes, changes have to go there as commands, and the state has to come back as a snapshot.
- The values of the mixer are in this crate. They belong to the engine or to the project.
- Each track has a fixed instrument. A project will choose it.
- The editors expect steps of a sixteenth and notes with a number. `vave-seq` also has other step lengths and degrees of a scale.

## 8. Security Considerations

The threat is a flash write of this image by mistake, because a unit without the recovery functions may not come back. Section 4 lists what prevents it. An agent that acts against the rules of `docs/design/device-access.md` is out of scope. `vave-ui` holds no unsafe code and has no build script. Its events come from the panel and not from outside the device.

This image has no recordings, and neither has `vave-drawing-cost`. The repository holds only those in `assets/breaks/`, and the public firmware contains them (OD-115). A release or an uploaded image still needs the owner's go-ahead.

## 9. Operational Considerations

- `vave-canvas` and `vave-ui` have no Cargo features. `vave-canvas` uses only `core`. `vave-ui` uses it, `vave-dsp`, `vave-engine`, `vave-mod`, and `vave-seq`. Both run on the host and on the target.
- `vave-firmware` has the feature `emulator-prototype`, which is off by default and builds the binaries `vave-prototype` and `vave-drawing-cost`.
- `vave-demo` and `vave-web` have no Cargo features. `vave-web` uses the standard library and runs in a browser and on the host.
- A full song refuses a new note. The interface keeps the song as it is, and a flag tells the caller.
- If the browser cannot emulate the image in real time, the sound breaks up, and the page says so. At 160 MHz the emulator needs less of the computer than at 200 MHz, and the page offers both. At 120 MHz the image itself has almost no time left (Section 5.1).

## 10. References

- [RADIX] The palette of Radix, the repository `radix-ui/colors` on GitHub, read on 2026-12-24.
- [RUBIK] Rubik, version 2.300, read on 2026-12-24, <https://github.com/googlefonts/rubik>.
- [TOKYO] Tokyo Night, read on 2026-12-24, <https://github.com/folke/tokyonight.nvim>.
