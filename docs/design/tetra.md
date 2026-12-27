# Tetra, Looks, and Presets

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-27 |
| Applies to | The mascot Tetra, its looks, which stand in place of names for presets, and the presets of the instruments |

## Abstract

Tetra is the mascot of the firmware. The user dresses it by turning through eight wardrobe slots, and the result, called a look, stands in place of a typed name for presets. The seed of a project and each break of the sampler also have a look. This document lists the wardrobe, proposes how a look is stored and drawn, and proposes what a preset holds and where it lies in flash. The largest preset fits in 1 KiB with the present modules.

## 1. Introduction

The owner decided on the mascot, on looks in place of names, and on presets on 2026-12-26 (OD-145 to OD-152 in Section 3 of `docs/design/architecture.md`). On 2026-12-27, they decided that a project has no look (OD-170). Section 3 repeats what these decisions fix. Everything else here is a proposal, unless it cites a decision.

A look is chosen with knobs and takes 32 bits, so the unit needs no screen for typing and no room for typed text.

`docs/design/interface.md` describes the screens and controls for looks and presets, and `docs/design/project-format.md` the stored project. OD numbers refer to Section 3 of `docs/design/architecture.md`.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines track, insert, send, and modulator. Section 2 of `docs/design/modulation.md` defines module and connection, and Section 2 of `docs/design/project-format.md` defines sector, page, and confirmation.

- Tetra: The mascot, a tetrapod that stands on three legs and has its fourth limb up as the head.
- wardrobe slot: One of the 8 parts of Tetra that the user can change, such as the hairstyle. The word slot alone means a modulator slot.
- item: One choice in a wardrobe slot, such as the mohawk.
- wardrobe: All items of all wardrobe slots.
- look: One item for each of the 8 wardrobe slots.
- extra: The item of the last wardrobe slot, such as a record or an umbrella.
- preset: The sound of one track, saved separately from any project.
- user preset: A preset that the user saved. A factory preset is part of the firmware.
- preset slot: One of the 12 numbered places in which the user keeps a preset.

## 3. Owner Decisions

- The mascot is a cute tetrapod with the name Tetra, and it has a prominent role in the interface (OD-145).
- A look stands in place of a name for presets (OD-146). A project has no look, and the list of projects shows small pictures of the clips instead (OD-170).
- A look shows a 32-bit number. Different numbers may show the same look if repeats are rare, and a wardrobe slot does not need 16 items (OD-147).
- The seed of a project has a Tetra of its own (OD-148).
- Samples have looks too (OD-149).
- Presets are saved separately from projects and shared between them. There are 4 preset slots each for drum kits, samplers, and synthesizers, and a preset includes the modulators and the effects of the track (OD-150).
- The wardrobe has ties and no shirts, jackets, or trousers. Tetra holds the drumsticks in its two outer legs, and a djembe stands for the Apache break (OD-151).
- The firmware has factory presets, and each shows a grey, dressed Tetra. The owner may change this after the first release (OD-152).

## 4. Wardrobe

The 8 wardrobe slots are on 2 pages, with one knob for each. The items are those of the drawings that the owner called "good enough for now" (OD-151). The number of an item is the one that a look stores (proposal, Section 5.1).

### 4.1. First Page

| Number | 1: Body colour | 2: Hairstyle | 3: Hair colour | 4: Face |
| --- | --- | --- | --- | --- |
| 0 | Sand, `#E3CFAE` | Tuft | Moss, `#8FA244` | Happy |
| 1 | Grey, `#B0B4BA` | Shaggy mop | White, `#F4F1E8` | Smile |
| 2 | Coral, `#F2A093` | Mohawk | Ginger, `#D9643A` | Sleepy |
| 3 | Terracotta, `#A9583A` | Long | Dark, `#3B3F54` | Singing |
| 4 | Sea green, `#6FBF9A` | Buns | Pink, `#F48FB8` | Surprised |
| 5 | Denim blue, `#5E7FD0` | Curls | Blue, `#5AA9E6` | Grumpy |
| 6 | Lavender, `#C4B8EA` | Sprout | Brown, `#8C5B3A` | |
| 7 | Plum, `#8B62B0` | Pompadour | Blond, `#EBD27A` | |
| 8 | | | Violet, `#8E6AD8` | |
| 9 | | | Red, `#C23B4B` | |

### 4.2. Second Page

| Number | 5: On the head | 6: Eyewear | 7: Neckwear | 8: Extra |
| --- | --- | --- | --- | --- |
| 0 | None | None | None | None |
| 1 | Slim headphones | Round glasses | Red bow tie | Drumsticks |
| 2 | Round headphones | Sunglasses | Dotted bow tie | Record |
| 3 | Bucket hat | Heart glasses | Gold bow tie | Umbrella |
| 4 | Beanie | Diving mask | Bolo tie | Crab |
| 5 | Cap | Visor | Striped tie | Gull |
| 6 | Crown | Tinted glasses | Plain tie | Djembe |
| 7 | Captain's hat | | Wide 1970s tie | Microphone |
| 8 | Halo | | Scarf | Boombox |
| 9 | Light bulb | | Pink boa | |
| 10 | Newsboy cap | | Life ring | |
| 11 | | | Stole | |
| 12 | | | Short cape with bow tie | |

### 4.3. Number of Looks

The wardrobe gives 8 x 8 x 10 x 6 x 11 x 7 x 13 x 9 = 34,594,560 looks (calculated). Among 60 random looks, the chance that any two are the same is about 0.005% (calculated).

## 5. Looks

Sections 5.1 to 5.3 are proposals.

### 5.1. Storage

A look is stored as one number for each wardrobe slot, in 4 bits each, 32 bits in all. Wardrobe slot 1 takes bits 0 to 3, wardrobe slot 2 bits 4 to 7, and so on up to wardrobe slot 8 in bits 28 to 31. The look of the Amen (Section 6) is therefore `0x5B083701`.

Any 32-bit value is a valid look. These rules keep saved looks as they are:

1. A wardrobe slot can grow to 16 items. A new item takes the next free number.
2. An item is never removed, moved to another number, or replaced by a different thing. It can only be drawn anew.
3. A number that the firmware does not know never makes a preset refuse to load. The screen shows that wardrobe slot as item 0. A save writes the number unchanged unless the user turns that wardrobe slot.

Without rule 3, an older firmware would refuse a whole preset because of a new hat.

The alternative was one number that counts all looks, which would need 26 bits. A new item would then change the look behind every number, so it was rejected.

### 5.2. Look of a New Preset

A new preset gets a random look, and the user can then dress its Tetra. The random look differs from the looks of all presets on the unit.

The firmware compares what the screen shows, so an unknown number counts as item 0 (Section 5.1). Otherwise, two looks with different numbers could look the same.

The comparison ignores the extra. A list of presets shows only heads (Section 7), so two presets that differ only in the extra would look the same there.

### 5.3. Look of a Seed

The seed has 32 bits. Read directly as a look, most of its values would have a number without an item, which the screen shows as item 0. The firmware therefore mixes the bits of the seed and derives an item for each wardrobe slot from the result. Neighbouring seeds then usually show different looks.

- The look of a seed is never stored, because the seed gives it.
- The user changes the seed with dice and not by dressing its Tetra. A look cannot be turned back into a seed, because several seeds share one look.
- A later firmware with more items may show another look for the same seed. The seed itself and what it plays stay the same.

## 6. Looks of the Breaks

The firmware holds these looks with its recordings, and the user does not change them. The djembe of Apache is decided (OD-151), and the rest of the table is a proposal. The numbers are those of Section 4, for wardrobe slots 1 to 8:

| Recording | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | Things that Tetra wears or holds |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Amen, bars 2 to 4 | 1 | 0 | 7 | 3 | 8 | 0 | 11 | 5 | Halo, stole, and gull |
| Think, bar 1, with the voices | 7 | 0 | 6 | 3 | 9 | 0 | 5 | 7 | Light bulb, striped tie, and microphone |
| Think, bar 7 | 7 | 0 | 6 | 1 | 9 | 0 | 5 | 0 | Light bulb and striped tie |
| Soul Pride, bars 3 and 4 | 0 | 7 | 3 | 0 | 0 | 0 | 12 | 7 | Short cape with bow tie, and microphone |
| Apache, bar 2 | 4 | 5 | 6 | 0 | 0 | 0 | 4 | 6 | Bolo tie and djembe |
| Hot Pants, bars 1 and 2 | 6 | 3 | 2 | 1 | 0 | 3 | 9 | 0 | Heart glasses and pink boa |
| Funky Drummer, bar 1 | 2 | 1 | 3 | 0 | 10 | 6 | 7 | 1 | Newsboy cap, tinted glasses, wide 1970s tie, and drumsticks |

The two bars of Think differ only in the face and the extra.

## 7. Signs and Sizes

This section is a proposal, except that the Tetra of a factory preset is grey and dressed (OD-152). A sign around Tetra says what a look stands for:

| Kind | Sign |
| --- | --- |
| User preset | A head inside a round knob, with a ring in the colour of the instrument |
| Factory preset | A dressed head in grey tones inside a round knob, with a grey ring |
| Break | The whole figure above a waveform |
| Seed | A head on a white die |

The clothes of a factory preset are in grey tones too. This is the project's reading of OD-152, which the owner has not confirmed.

The size decides how much of Tetra appears:

- The whole figure needs at least 48 pixels.
- At 32 pixels, and inside a ring, only the head appears. It does not show the extra.
- Faces are hard to tell apart below 96 pixels.

The four main colours stand only for the tracks (OD-72), so the colour of an instrument for the ring is open (question 1 in Section 10).

## 8. Presets

OD-150 fixes the number of the preset slots and that a preset includes the modulators and the effects of its track. The rest of this section is a proposal.

### 8.1. Content

| Part of the track | In the preset |
| --- | --- |
| Instrument with all its values | Yes |
| The 4 modulators and the 32 connections | Yes |
| The 3 inserts | Yes |
| Chops of a sampler | Yes. A chop names its break, and the preset holds no recording. |
| Look of the preset | Yes |
| Macros | Yes, because connections can read them |
| Volume, pan, and send levels | No, they stay with the project |
| Note effects, with the tuning, the key, and the mode of the track | Open (question 2 in Section 10) |

A preset belongs to one instrument, and the user sees only the presets of the instrument that the track has.

### 8.2. Size

This calculation uses the records of Section 5.4 of `docs/design/project-format.md`. It fills every place: 4 modulators with the largest record, 32 connections, 3 inserts with 12 values each, and 16 chops of 16 bytes, which is the size proposed there. The instruments have the values of the present tables (Section 7.2 of `docs/design/engine.md`).

| Part | Arithmetic | Drum kit | Sampler | Synthesizer |
| --- | --- | --- | --- | --- |
| Instrument | 3 + 2 x 127, 3 + 2 x 6, 3 + 2 x 24 | 257 | 15 | 51 |
| Inserts | 3 x (3 + 12 x 2) | 81 | 81 | 81 |
| Modulators | 4 x (4 + 8 x 2 + 1 + 16 x 2) | 212 | 212 | 212 |
| Connections | 32 x 7 | 224 | 224 | 224 |
| Chops | 16 x 16 | 0 | 256 | 0 |
| Section headers | 3 x 4, or 4 x 4 with chops | 12 | 16 | 12 |
| Sum in bytes | | 786 | 804 | 580 |
| With the look (4) and the 4 macros (3 + 4 x 2) | | 801 | 819 | 595 |
| Also with note effects of the largest size (3 + 36 x 2) | | 876 | 894 | 670 |

The largest preset of each instrument therefore fits in 1 KiB. The present inserts have at most 11 values, those of the EQ, and the present step modulator, which has the largest record, has 5 beside its steps. Real presets are therefore smaller.

Two limits apply:

- A sector of 4 KiB holds 4 presets of 1 KiB only if nothing else is in it. If each sector gets a header and a confirmation on pages of their own, as in the project store, they take 512 bytes. Each preset then has 896 bytes. The sampler with note effects of the largest size leaves only 2 of them free, or 8 without `Speed`, `Attack`, and `Release`, which Section 5.4 of `docs/design/project-format.md` proposes to remove.
- A new parameter of an instrument adds 2 bytes. The key tracking of the filter (OD-177) and the 4 proposed parameters of the sub oscillator (OD-179) therefore take the largest synthesizer preset from 670 to 680 bytes (calculated). The planned engines of the sampler (OD-144) add some. A sampler with all 128 values that the project format allows would take 1,048 bytes without look and macros, and would not fit in 1 KiB.

The build should check the largest preset of the catalogue, as `Catalogue::new` does for projects.

### 8.3. Place in Flash

The proposed place is the free 16 KiB below the projects, `0xC4000..0xC8000`. They are 4 sectors: 3 with 4 presets each, and an empty one. The proposed samples counted on the same 16 KiB, so this decision waits until the size of the image is known. Section 7.2 of `docs/design/architecture.md` names the options (question 15 in Section 10 there).

A save writes the 4 presets of one sector into the empty sector, with the new or changed one among them. The old sector counts as empty only after the new one is complete, so a save that fails or loses power loses nothing. This is the method of the project store (Section 7 of `docs/design/project-format.md`), whose rules for confirmations and weak bits apply here too.

The exact format is open. It has to say which presets a sector holds, which of two copies is newer, and which version wrote it.

The flash allow-list covers only the projects (Section 9.2 of `docs/design/device-access.md`). Presets need a second range in it, which the owner has to approve.

### 8.4. Loading and Saving

- Loading a preset copies its sound into the project. Changing or deleting the preset later changes no project.
- Saving a preset writes flash, so it works only while playback is stopped, as for projects (OD-18).
- A preset that names a missing recording loads, and the chop is silent, as in a project (Section 3.2 of `docs/design/project-format.md`).

## 9. Drawings

This section is a proposal, and its figures are estimates.

Tetra and all items are stored as outlines, which the firmware fills in the chosen colours. The outlines take about 6.9 KB of flash (estimated). The code that fills them comes on top, and no measurement gives its size.

The outlines count towards the code and tables in Section 7.2 of `docs/design/architecture.md`. The time to draw Tetra on the unit is not known (question 9 in Section 10).

## 10. Open Questions

Questions 1 to 4 are for the owner.

1. Which colour stands for each instrument in the ring of a user preset (Section 7)? The four main colours stand for the tracks and for nothing else (OD-72).
2. Does a preset include the note effects of the track (Section 8.1)? They would bring an arpeggiator with the sound, but they also hold the tuning, the key, and the mode of the track.
3. Do the looks of the breaks (Section 6) and the signs (Section 7) suit the owner?
4. Should the comparison for a random look also ignore the face (Section 5.2)? Faces are hard to tell apart below 96 pixels, so two presets that differ only in the face look alike in a list.
5. What happens to the lanes in the clips of a track when it gets a preset? A new module removes the lanes of the old one (Section 4 of `docs/design/sequencer.md`), so loading a preset would delete automation.
6. Can a preset load while the song plays?
7. How does the undo take back a loaded preset? The present undo covers no change of a module (Section 5.11.2 of `docs/design/interface.md`).
8. Which function mixes the bits of a seed, and how does its result select the items (Section 5.3)?
9. How long does the unit take to draw Tetra at each size? A measurement on the unit answers this.

## 11. Security Considerations

Stored looks and presets are untrusted, because anyone can write them into a package or a restored backup. A crafted look or preset may not cause a panic, unbounded work, or a track that breaks a rule of `Patch`.

- Any 32-bit value is a valid look, so no load refuses one. The drawing code must bound each index: it draws item 0 for a number that the wardrobe slot does not have (Section 5.1).
- A preset needs the checks that Section 6 of `docs/design/project-format.md` lists for the same records, whether or not its checksum is right.
- Presets need a wider range in the flash allow-list (Section 8.3). A fault in the code that writes presets could then damage them, but not the unit data or the boot area, because the list still refuses those.

Physical access to the unit and the update path are out of scope. A crafted preset can still hold extreme sound settings, and the safety limiter covers this residual risk.
