# Architecture

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-31 |
| Applies to | The firmware as a whole: its features, crates, data flow, and resource budgets |

## Abstract

The firmware is a groovebox of four tracks with break sampling, hybrid drums, and synthesis, in which every parameter of a track can be modulated and automated. Note effects, such as an arpeggiator, change the notes that reach an instrument, mainly the synthesizer. Portable Rust crates hold the audio, sequencing, modulation, and project code and run on a computer as well as on the device. A thin hardware layer connects them to the FM-1. This document records the owner's decisions and proposes a structure and budgets that the benchmark confirms or changes.

## 1. Introduction

Section 3 holds what the owner has decided. Sections 4 to 9 hold proposals, except where they cite an owner decision. A proposal stands until the owner or a measurement changes it.

The facts behind this design are in `docs/research/hardware.md` and `docs/research/feasibility.md`. `docs/design/roadmap.md` gives the order of the work, and `docs/design/device-access.md` the rules for touching a unit.

## 2. Terminology

- block: 128 stereo frames, the unit of work of the audio path. It lasts 2.9 ms.
- control tick: The interval at which modulation and automation are evaluated.
- track: One instrument with its clips, note effects, modulator slots, insert effects, and mixer channel.
- clip: A sequence of steps for one track, which repeats until another clip starts or the track stops.
- scene: For each track, a clip to start, a stop, or no change. A scene can also set the key and the mode.
- insert: An effect in one of the three slots of a track.
- send: An effect that all tracks share, fed by a level per track.
- note effect: A function that changes, adds, or removes notes before they reach the instrument, such as an arpeggiator. It processes no audio.
- scale degree: The position of a note in a scale, counted from the first note of the scale.
- tuning: A table of 12 pitch offsets that repeats at the octave, one for each semitone above the key.
- maqam: A melodic mode of Arabic music. The plural is maqamat.
- note repeats: A note effect that plays a note several times, as a ratchet, a burst, or a Euclidean pattern.
- bouncing repeats: A note effect that repeats a note with the timing of a bouncing ball.
- strum: A note effect that starts the notes of a chord one after another.
- latch: A note effect that holds notes after their keys are released.
- glide: A continuous change of pitch from one note to the next, made by the synthesizer.
- modulator: A source of change over time, such as a low-frequency oscillator (LFO) or an envelope.
- automation: Parameter values that a clip stores per step.
- render: To compute the samples of a block.
- portable crate: A crate that builds for the host and for the device, and touches no hardware.
- hardware crate: A crate that accesses registers, or that depends on one that does.

## 3. Owner Decisions

The owner made these decisions on 2026-12-22, unless this paragraph gives another date. OD-36 to OD-65 and the present forms of OD-4, OD-13, OD-17, OD-32, and OD-43 date from 2026-12-23. OD-66 to OD-83, OD-90 to OD-99, OD-104 to OD-119, OD-121 to OD-123, and the present forms of OD-6, OD-18, OD-48, OD-59, and OD-60 date from 2026-12-24. OD-130 to OD-144 and the present forms of OD-11 and OD-120 date from 2026-12-25. OD-145 to OD-158 and the present form of OD-69 date from 2026-12-26. OD-159 to OD-199 and the present forms of OD-54, OD-61, OD-146, OD-148, and OD-157 date from 2026-12-27. OD-200 to OD-203 and OD-213 date from 2026-12-28. OD-204 to OD-212, OD-214 to OD-229 date from 2026-12-29. OD-230, OD-231, OD-233, OD-234, OD-235, OD-236, and OD-237 date from 2026-12-30. OD-238 to OD-242 and the additions to OD-59, OD-60, and OD-173 date from 2026-12-31.

| Decision | Subject | Content |
| --- | --- | --- |
| OD-1 | Language | Rust for most or all of the implementation, built with pinned versions of the community pi32v2 toolchain |
| OD-2 | Structure | Portable crates for audio, sequencing, modulation, and the project format that run on the host, above a thin hardware layer built on fm1-rust. WaveGraph is the main source to borrow from. |
| OD-3 | Licence | GPL-3.0-or-later. MIT, Apache-2.0, and MPL-2.0 code may be reused. GPL-3.0-only firmware is studied and not copied. |
| OD-4 | Tracks | 4 at most |
| OD-5 | Priority | When not everything fits, depth of sound design comes before the number of tracks and voices |
| OD-6 | Effects per track | 3 inserts, plus two shared sends, which start as delay and reverb (OD-113) |
| OD-7 | Insert types | Compressor, gate, distortion, multiband EQ, ring modulation, and filters |
| OD-8 | Filters | Clean multimode first, then acid or dirty, then comb, formant, and phaser. A ladder filter was not chosen. |
| OD-9 | Mixing | A mixer, and a master chain with EQ, compressor, and limiter. A sidechain for the compressor and the gate is nice to have. |
| OD-10 | Sampler | Streams compressed breaks from flash, with 2 voices that crossfade. OD-234 adds a second full voice beside this crossfade. |
| OD-11 | Tempo of breaks | Chops that keep their pitch, or a record-style speed change. An Akai-style time-stretch is a third way (OD-141). A time-stretch with the FFT unit stays a later experiment (PROP-11). |
| OD-12 | Drum kit | 8 configurable hits, with sampled transients and synthesized tones. OD-63 adds noise. |
| OD-13 | Synthesizer | Virtual analogue first, then FM, then wavetable. OD-224 replaces the part after the virtual analogue engine. |
| OD-14 | Modulation | A fixed number of modulator slots per track. Each slot can drive any parameter of that track. |
| OD-15 | Automation | A value per step, with configurable interpolation between steps |
| OD-16 | Notes | Per-note level, pan, and one parameter that depends on the engine |
| OD-17 | Arrangement | Scenes, with a clip chosen per track. OD-56 sets their number. |
| OD-18 | Storage | Several projects, whose number OD-58 sets. The first playable version can save only while playback is stopped. OD-59 says when it saves. Saving during playback is a later feature. |
| OD-19 | Audio format | Stereo, 44.1 kHz nominal |
| OD-20 | USB audio | A stereo master, plus 4 stereo tracks if possible |
| OD-21 | Flash | A balanced split, starting from about 240 KiB for samples |
| OD-22 | Unsafe code | Allowed in hardware crates, with short comments that explain why. Not allowed in portable crates. |
| OD-23 | Processor cores | Effective use of both CPU cores is a goal |
| OD-24 | FFT acceleration | Effective use of the FFT acceleration is a goal |
| OD-25 | Note effects | Instruments, mainly the synthesizer, support note effects on their input: arpeggiator, chords, key and mode selection, custom tunings, note repeats (ratchets, bursts, and Euclidean patterns), strum, randomize/humanize (chance, and variation of timing, velocity, pitch, or timbre per note), and latch |
| OD-26 | Later note effects | Bouncing repeats. Harmonizing to another track, note echo, and bend were not chosen. |
| OD-27 | Glide | The synthesizer supports glide, with a configurable glide curve |
| OD-28 | Recording | The sequencer records notes as played, before the note effects |
| OD-29 | Key and mode | Set for the project, and a track can override them. Drums and breaks ignore them, so all notes can be played there. |
| OD-30 | Tunings | A built-in set. The pitch of each note can be edited on the device and saved with the project. Loading tuning files was not chosen. |
| OD-31 | First maqamat | The ones with quarter tones: Rast, Bayati, Sikah, and Saba |
| OD-32 | Changes within a song | Key and mode can change per scene. A scene sets no tuning (OD-45). |
| OD-33 | Note effects for drums and breaks | The drum kit and the sampler support the rhythm effects only: note repeats, randomize/humanize, latch, and bouncing repeats |
| OD-34 | Interface modes | The user interface has several modes, for example sound design, arrangement and sequencing, and performance. The set is not final, and the details come later. |
| OD-35 | Battery information | The firmware lets a host read battery information over USB, so that an agent can manage charging |
| OD-36 | Clip playback | Clips loop, as in the clip launcher of Bitwig Studio. A launched clip repeats until another clip is launched on the track or the track stops. |
| OD-37 | Number of clips | 4 per track to start with, which is 16 per project |
| OD-38 | Scene without a clip for a track | The track keeps playing |
| OD-39 | Start of the maqam tunings | Plain quarter tones. The user can edit each pitch. |
| OD-40 | Randomness | "Have a per-project randomness seed variable. Freeze it by default, let the user change it." |
| OD-41 | Automation at the end of a clip | "Have one 'phantom step' at clip end" that lets the user choose how automation goes from the end of the loop to its beginning |
| OD-42 | Value on a step | It replaces the value of the knob. No mode adds the two. |
| OD-43 | Amount of modulation | 32 connections and 4 macros per track. OD-55 replaces the former number of 8 modulators. |
| OD-44 | Modulator types | LFO, envelope, steps, and random first. An envelope follower comes later and has to accept the signal of another track as its source (sidechain). |
| OD-45 | Place of the tuning | "Tuning should only be a note effect, applied per track." The project and its scenes set no tuning. |
| OD-46 | First playable version | It includes glide, besides one looping clip per track with values per step. Swing, live recording, and the external clock come right after it. |
| OD-47 | Glide curves | Two to start with: an even slide, and one that starts fast and settles slowly. An adjustable curve comes later. |
| OD-48 | Screens and controls | Planned with the owner. The planning began on 2026-12-24 at the owner's request, before the first flash of this project's firmware. |
| OD-49 | Break tracks | At most one track of a project uses the sampler |
| OD-50 | Sounding drum hits | At most 4 hits of a drum kit sound at the same time. The owner said "less than 8 at a time (e.g. 4)", and 4 is the value chosen from that example. The kit keeps its 8 configurable hits (OD-12). |
| OD-51 | Longer control tick | "Option 1 sounds good if we need it." A control tick may last 64 frames instead of 32 if the load does not fit otherwise. It stays at 32 until a measurement on the unit shows that the load does not fit. |
| OD-52 | Drum tracks | At most 2 tracks of a project use the drum kit. The owner said "you may also limit to 1 or 2 drum tracks", and 2 is the value chosen. 1 is also accepted if the load does not fit otherwise. |
| OD-53 | Name of the project | "tetrapod", also in code. The names in the code and the documents change together in one separate commit. |
| OD-54 | Theme | The number four: "we have four of each thing: tracks, modulators, clips, synth engines, etc." The user interface shows a breakwater of tetrapods. The owner first said: "A breakwater with tetrapods - sure, if there's space. Show me a sketch though." About the sketches, they said: "I like screen a, and I like the idea of having screen C as part of a start up screen / animation". Screen A has a strip of tetrapods with waves at the lower edge of the overview. Screen C is the large breakwater. About Tetra in the animation, they said: "Also, make tetra the same size as the rest of the tetrapods in the intro". Section 5.15 of `docs/design/interface.md` proposes the details. OD-212 decides the flow of the animation, and OD-222 how the waves of the strip follow the sound. Since OD-224, there are two synthesizer engines and not four. |
| OD-55 | Modulators per track | At most 4, in place of the 8 of OD-43. This is an agent's reading of the message in OD-54. The owner was told of it and did not object. |
| OD-56 | Number of scenes | 4 per project |
| OD-57 | Synthesizer engines | Four: virtual analogue, FM, wavetable, and physical modelling as the fourth. The first playable version has only the virtual analogue one. OD-224 replaces the four engines with two. |
| OD-58 | Number of projects | "4. Let's repurpose the extra space elsewhere". Section 7.2 proposes a use for the space. |
| OD-59 | Saving | When the user asks for it, and by default when the user opens another project while the open one has unsaved changes: "auto-save by default, but have a global setting that can be toggled so that saves ask for confirmation." For the moment of the save, the owner chose the answer "Save when opening". Looking at the list of projects saves nothing, and the music goes on. Stopping playback never saves. On 2026-12-31 the coordinating agent asked again what happens to unsaved changes when another project opens, and the owner chose "Save automatically". The option said that this replaces the version saved before, and that the setting for the question stays planned. |
| OD-60 | Start of the unit | The user chooses the project from a list at power-on. No saved project opens by itself. If no project is saved, the unit skips the list: "if there are no projects saved, perhaps we skip that". It then starts with an empty project, until the owner has made a demo project: "Demo project. I will make it, once we have exporting. For now: empty." OD-241 says where the demo is stored. On 2026-12-31 the owner added: "Last project is not needed. Just restart into list of projects". The unit therefore does not remember which project was used last. The owner did not say which project is selected in the list at first. |
| OD-61 | Names | A track shows its instrument, and a clip or a scene its number. OD-146 and OD-170 replace the former first part, by which only projects have names, of at most 12 characters. |
| OD-62 | End of a replaced drum hit | It rings down (PROP-18) and does not go on for a full fade. The paragraphs after this table quote what the owner heard. They accepted the ring-down of the present kernel on 2026-12-24. |
| OD-63 | Noise in drum hits | Noise is a choice in the parameter that selects the recording of a hit, so a hit has a recording or noise beside its tone, and never both. For noise, `Smp level` sets the level and `Smp pitch` the brightness. Each hit also gets three parameters: a separate decay for the recording or noise, the FM feedback of the tone, and a choke for hi-hats. The owner answered "Yes, sounds good" to this proposal. |
| OD-64 | Format of the breaks | Mono, in 3 bits per sample at about 22.05 kHz: "mono is fine for the breaks. just sum their channels" and "i think 3 bit is acceptable for all 3. sample rate matters way more". The paragraphs after this table describe the tests, and two ways to save space that are not used. |
| OD-65 | Breaks in the firmware | 11 bars from 6 breaks: 3 of the Amen, 2 of Think (the one with the voices and one with drums only), 2 of Soul Pride, 2 of Hot Pants, 1 of Apache, and 1 of Funky Drummer. Which bars of each recording are used is an agent's choice, except for Think. The owner has not judged the cuts yet. |
| OD-66 | Levels of editing | Holding a thing and pressing EDIT opens the editor of exactly that thing, on the whole device. The owner said, with corrected spelling: "Yeah. Definitely. Keeping that kind of pattern will help a lot with navigating the dense feature set." OD-109 and OD-110 replace the former second part, by which EDIT alone went back up one level. |
| OD-67 | Help text | None on the screen: "All of the help text can go. Screen real estate matters. Help text can go in web docs." |
| OD-68 | Grid of the sampler | The screen shows only a 4 x 4 grid of the 16 chops, as small waveforms with the numbers 1 to 16. "Press a key: highlights & auditions the chop it corresponds to." |
| OD-69 | Editor of a chop | A screen of its own, which shows only the start, the end, and the waveform. OD-154 adds the fade-out of shot mode to the waveform. Knob 1 moves coarsely, knob 2 moves finely, knob 3 zooms, knob 4 scrolls "without changing zoom or start point", and PRESETS changes the break. When the view is zoomed in closely, the values have decimals. |
| OD-70 | Way to the projects | A tap on HOME in the overview (OD-110). This replaces the former way, which was to hold HOME and press EDIT. |
| OD-71 | Overview | "we should have the four tracks with, as squares, bigger squares, and each has four nested squares that represent the clips, so that the home screen also serves as a clip launcher." About the clips: "They should show a clockwise motion when playing that indicates progress though the clip". The motion is a line along the border of the clip, which the owner preferred among the drawings: "I think i like c2 more." |
| OD-72 | Colours | The four main colours stand only for the tracks, on every screen. The sampler tells the breaks apart by shades of the colour of its track. The notes of a melody are an exception (OD-81). |
| OD-73 | Track selection on the overview | With the SELECT knob: "you don't need the black keys to be selecting tracks. That's what the select knob is for." |
| OD-74 | Step editor of a drum clip | "Show all drum hits on the sequencer, with track selection using the select knob. Then selected instrument lets you use white keys to insert hits." An agent reads "track" here as the row of a hit, which the SELECT knob chooses. |
| OD-75 | View of the step editor | OCT+ and OCT- move the view by 16 steps. The owner said, with corrected spelling: "Oct +/- let you move 16 notes right / left in the sequencer clip". OD-201 and OD-202 move this to PRESETS. |
| OD-76 | Step editor of a melody | All 27 keys are piano keys: "this screen should definitely be an exception to the Black Keys rule. Since when we're putting in melodies like on the piano roll, really we're going to want to be able to play piano keys like piano keys." They enter notes at the selected step: "we should be able to press keys to input notes at the currently selected step, and if we press and hold those keys and advance the step, keys stay held through multiple steps." For the way to advance, the owner suggested a knob: "Advancing steps could be done with a knob." |
| OD-77 | Screen keys | The first six black keys switch between the screens that matter most for performing, among them the overview and the mixer. A tap switches to the screen of the key, and holding the key shows the screen until it is released. About this proposal the owner said: "Your ideas for both the screen keys and the clickable browser thing are approved both sound good." The other screens are open. |
| OD-78 | Values of a note in the step editors | They belong to each note (OD-16), and knobs change them while the note is held: "you can press and hold on a note, either that you just created or that already is on the step that you are currently at, and for that specific note, you can change the volume, the pan of the note if possible, and the other note-based parameters. They shouldn't be per-step, they should be per-note." |
| OD-79 | Colour of a note in a melody | The owner said, with corrected spelling: "The colour of notes that are input should be lighter or darker depending on the selected note volume". |
| OD-80 | Key of a lasting note in a melody | If a note began at an earlier step and still lasts at the selected one, its key means that note. An agent proposed this, and the owner answered "you were correct". |
| OD-81 | Pan of a note in a melody | The hue of a note shows its pan, with the same colours for all tracks. The owner said, with corrected spelling: "We don't need to have distinct colour palettes for the piano rolls for each different track that's just going to be confusing. Instead, we should have the same colour palette for notes, visualizing pans on the track." |
| OD-82 | Shapes | Larger shapes are rounded, and the notes in the piano roll are not: "less blocky graphics, more round edges on larger interface screens. So, not individual notes in the piano roll. Those should be rectangles like you have them, but like the squares that you have in the clip launcher could be rounded, for example." |
| OD-83 | Palette | Tokyo Night for the dark surfaces, the four tracks, and the pan, and Radix (`radix-ui/colors`) for the yellow of the selection and the white tones. The owner chose from six drawn palettes: "Tokyo with radix for the yellow and white tones (e.g. white of piano roll) is good". They also said that the aesthetics need "a lot of refinement", so the look is not final. |
| OD-90 | Name of the instrument for breaks | Sampler: "This instrument should really be called a sampler" |
| OD-91 | Chops of a sampler | 16 for each track, one for each white key. The chops of one track may come from different breaks: "Yes, mix breaks". The user sets them by hand: "When chopping a break, I'll set the start point graphically from the waveform, then fine-tune it" (spelling corrected). |
| OD-92 | Start and end of a chop | Each chop has both. The owner asked for an editor that "lets you edit chop start and end, and also to change the break source" (spelling corrected). An earlier answer was that a chop stops at the next start point. |
| OD-93 | Drum models | The drum kit has separate models for the drums of the Roland TR-808 and TR-909, beside the tone of OD-12 and the noise of OD-63. The owner accepted their sound: "The new 808 and 909s sound very good". The hi-hats and cymbals of the 909 stay recordings. The LinnDrum was next in priority, and OD-226 drops it. The paragraphs after this table quote the owner. |
| OD-94 | Voices under overload | A direction and not a decision on details: "If we're running into computing power constraints under extreme conditions, rather than ordinary conditions, consider the idea of using a voice stealing scheme where the least recently triggered voice is just cancelled and swapped out for anyone." Section 10.1 of `docs/design/engine.md` proposes the details. |
| OD-95 | Last voice of a track | Under overload, the last voice that still sounds on a track goes last: "Yes, last on the track." Section 10.1 of `docs/design/engine.md` proposes what this means for chords, held notes, and releases. |
| OD-96 | Undo of live recording | One undo takes back everything since REC was pressed: "The whole recording". An agent had recommended one round of the loop. |
| OD-97 | Live recording into a clip that has notes | The old notes stay, and the new ones join them: "Keep and add" |
| OD-98 | Timing of recorded notes | Notes play back "Exactly as played". A setting moves them to the nearest step instead. |
| OD-99 | Live recording from the stop | "One bar of clicks" comes before the song |
| OD-104 | Preview of the modulators | While LFO is held on the overview, the 16 squares of the clips show the four modulators of each track instead, "in a way that's not overly cluttered but is informative". "When released after a hold, nothing happens." OD-206 replaces the view of all 16 modulators. |
| OD-105 | Direct way to a modulator | On the overview, holding LFO and pressing a white key opens the modulator of that key. The 16 white keys stand for the 16 modulators, four for each track. OD-206 replaces the view of all 16, so which keys open a modulator is open again (question 21 in Section 6 of `docs/design/interface.md`). |
| OD-106 | Selecting a modulator | Tapping LFO on the overview keeps the view of OD-104 open, with a yellow outline on one of the 16 modulators. SELECT moves the outline through all 16, and SEL or EDIT opens the modulator. By OD-206, the view holds only the four modulators of one track. |
| OD-107 | Unipolar and bipolar modulators | Each modulator can be switched between the two on its own screen. A unipolar one moves a parameter by the chosen amount in one direction, positive or negative. A bipolar one takes the set value as the midpoint and moves the parameter in both directions. |
| OD-108 | Assigning a modulator | On the screen that shows the parameter, the user holds LFO and turns one of knobs 1 to 4. While LFO is held, ALGORITHM chooses which of the four modulators is assigned. |
| OD-109 | HOME and EDIT | HOME goes back up one level, and EDIT opens whatever is selected: "I am thinking that we may want to use home as the back button instead of edit. I think that is more intuitive and instead edit should allow us to go one screen down the hierarchy depending on what we have currently selected or highlighted in the UI". The owner added: "I need to think more about the details". Holding a thing and pressing EDIT still opens exactly that thing (OD-66). |
| OD-110 | Tapping and holding HOME | A tap goes up one level, and in the overview it opens the list of projects. Holding HOME leads straight to the overview. The owner chose this from the answers that an agent offered. |
| OD-111 | Connections of a modulator | On the screen of a modulator, EDIT opens "a page screen that shows all of the current assignments for that modulator". |
| OD-112 | Pages | "When we are on page screens, I think we should use the octave minus and plus buttons to move forward and backward between pages." In a step editor, a page is 16 steps (OD-75). The step editors are an exception, because PRESETS turns their pages (OD-201, OD-202). |
| OD-113 | Sends | The two effects that all tracks share are called sends, and they need not stay fixed: "Those could be modifiable effects slots or perhaps chains". From the answers that an agent offered, the owner chose one free effect per send, with delay and reverb at the start. |
| OD-114 | Names under icons | None. An agent asked about icons that are hard to guess, and the owner chose "No names". |
| OD-115 | Breaks in the public firmware | The public firmware comes preloaded with the breaks (OD-65), with a disclaimer, "at least for an initial release". |
| OD-116 | Undo and redo | Holding EDIT and pressing OCT- undoes one step, and OCT+ redoes it. An agent concludes that EDIT has to act when it is released, and that it opens nothing if OCT- or OCT+ was pressed in the meantime. Replaced by OD-218, by which GLO is held instead of EDIT. |
| OD-117 | A chord on a sound with one voice | "Last played, tiebreak highest, no setting". The last note played wins, and among notes that start together the highest. |
| OD-118 | Switching projects without stopping the music | The memory for a second project is reserved now, and the feature is built later. The owner chose this from the answers that an agent offered. |
| OD-119 | Instruments of the empty project | Drum kit, sampler, synthesizer, and synthesizer, on tracks 1 to 4 |
| OD-120 | Swing | An operation on a clip that moves its notes, for a grid size that the user selects. No note, clip, or project stores a swing, and playback does not know it: "swinging a clip is an operation that modifies the note positions on the clip and it's not a per note value". It "is at the clip level and in general like you would select the sort of grid size that you are swinging at", and "you would simply swing all of the notes in the clip". The interface for it is open: "that is not something we need to think about right away". Section 3.2 of `docs/design/sequencer.md` proposes the details. |
| OD-121 | Chance of a note that repeats | It decides once for all repeats: "chance should skip the note (and thus the whole roll)". |
| OD-122 | Level of repeats that fall or rise | Quieter than the 18 dB below the loudest repeat that the owner heard: "not bad. definitely could go a bit quieter". An agent chose 24 dB. The steps between are equal in decibels, which the owner chose by ear on 2026-12-25: "The first two rolls sound better." |
| OD-123 | Gap between the repeats of a note | "no gap. gaps either come from an arpegiator's gate param, or from adsr settings" |
| OD-130 | Light of a playing clip | The light of its white key flashes: "When a clip is played [...] that clips key should have its light flash to indicate that it's playing." |
| OD-131 | Stopping a clip with its key | "when a clip is playing if I press that clip's white key again, it should stop at the start of the next bar." |
| OD-132 | Light of a clip that does not play | "clips that are not playing but are populated [...] should show with a solid lit white key." |
| OD-133 | Where the owner judges the interface | On the unit: "Ultimately, it's going to be easier for me to test out the UI on the device itself. So the phone UI, while useful, should not be relied upon, at least for my own evaluation". The phone UI is the published page of the interface. |
| OD-134 | Chops on the page | The sampler of the published page shows filled chops: "it would be very helpful for the brakes in the sampler to be populated". The owner means the breaks. |
| OD-135 | Cymbal of the 808 | The owner accepted its sound in the drum kit: "808 cymbal is bang-on." |
| OD-136 | Playing without a computer | The build with sound can be unplugged from the computer and played: "I want it to be possible for the version with sound to simply be unplugged and played with." It therefore has no keep-alive timer. |
| OD-137 | Recordings on the page | The published page may hold the real recordings of the breaks: "Real recordings may go [...] on the public page." These are the breaks of the firmware (OD-65), in the interface that can be played from the phone. |
| OD-138 | Screens of the synthesizer and the drum kit | The owner welcomed the direction of the sketches, with one exception: "The screens look pretty good, except for high hat body. It is not clear what the screen is showing". This decides no detail of the other screens. |
| OD-139 | First page of a hi-hat | Two pictures side by side. The left one is the wave that dies away, above knob 1 for the bite and knob 2 for the decay. The right one is a filter curve, above knob 3 for the tone, which moves the peak, and knob 4 for the low cut, which moves the edge. What the low cut removes turns grey. The owner chose this from two new versions: "B looks good". |
| OD-140 | Choosing a synthesizer engine | Provisional. The owner said about the way described here: "That way of choosing sounds like a decent start. I will come back to it later". Turning ALGORITHM on the first screen of a synthesizer track opens a picker with one picture for each engine. These were the four of OD-57 and are now the two of OD-224. SEL confirms, and HOME cancels. The settings that the engines share stay, such as the envelope of the loudness and the glide. The settings of the new engine start with a good basic sound. Undo should bring the old engine back. A preset brings its engine with it. |
| OD-141 | Akai-style time-stretch | "Definitely add akai style stretching to the plan". The owner answered an agent's offer: the sampler cuts a break into short pieces and repeats or skips them, so the tempo changes and the pitch stays. The offer described the sound as metallic and grainy, as known from jungle, and made the stretch a third choice of the sampler's parameter `Speed`. Section 4.2.6 of `docs/design/engine.md` describes it. |
| OD-142 | Android app | The owner asked: "could we feasibly make an android companion app with similar function to the web app. And with the ability to record live sessions to phone storage?" An agent proposed to build the web tool first, then to make the app from it, and to add the recording once the firmware has stereo USB audio. Asked whether to add it to the plan that way, the owner answered: "Sure". Section 6 of `docs/design/roadmap.md` describes the app. |
| OD-143 | Sound of the time-stretch | The owner heard examples of the stretch of OD-141 on the Amen break and said: "The time stretching sounds good". This decides none of its details. |
| OD-144 | Engines and features of the sampler | Wanted on the condition that they fit. The owner asked to "consider what other sampler features / engines we might want to include". An agent proposed four sampler engines, which are ways of playing a chop, and a list of features. The owner answered: "Yeah, if that all fits, it sounds great" (spelling corrected). Section 4.2.7 of `docs/design/engine.md` describes them and estimates what fits. |
| OD-145 | Mascot | A cute tetrapod with three legs and one limb up as the head. The name is the owner's idea: "Mascot could be named tetra". Tetra has a prominent role in the interface. |
| OD-146 | Looks in place of names | The user dresses Tetra by turning through slots, and the look stands in place of a typed name: "those can be used in place of custom names for things like projects and preset". OD-170 takes projects out of this decision, so it holds for presets. |
| OD-147 | Number behind a look | A look shows a 32-bit number. Repeats are allowed if they are rare: "It is ok for different seeds to show the same outfit on the mascot". A slot does not need 16 choices. |
| OD-148 | Look of the seed | The random seed of a project (OD-40) has a Tetra of its own. The project itself has none (OD-170). |
| OD-149 | Looks of samples | Samples have looks too: "use an outfit to represent funky drummer, or hot pants" |
| OD-150 | Presets | Saved separately from projects and shared between them. There are 12 slots: 4 for drum kits, 4 for samplers, and 4 for synthesizers. A preset includes the modulators and the effects of the track. |
| OD-151 | Wardrobe of Tetra | No shirts, jackets, or trousers, because they looked odd on the body, and ties instead. Tetra holds the drumsticks in its two outer legs. A djembe stands for the Apache break. The owner called the rest "good enough for now". |
| OD-152 | Factory presets | The firmware has factory presets, and each shows a grey, dressed Tetra: "You can keep the built-in presets grey, but dressed up. I may change that later after our first release, but that's fine for now" (spelling corrected). |
| OD-153 | Shot mode of the sampler | "Sampler should also have a shot mode instead of adsr". The owner confirmed that it is set for each chop, and added: "Should still have a fade-out param if possible (how much of the tail to fade out)" (spelling corrected). Section 4.2.8 of `docs/design/engine.md` proposes the details. |
| OD-154 | Picture of the fade-out | The waveform of a chop in shot mode gets smaller towards its end, as the fade-out makes the sound quieter. No line shows the fade: "for the chops you should be showing the fade on the waveform graphically, fading out and getting smaller towards the tail, shrinking. So rather than showing the line, actually show how the waveform falls off." The original height stays visible behind the smaller waveform, very dim. The owner chose this from two sketches, of which the other showed only the smaller waveform. |
| OD-155 | Principle for the interface | The user sees what they hear. An agent had said about OD-154: "what you see is exactly what you hear". The owner answered: "Note that your observation that you see what you hear is a good design principle for UI elements in general for this project." Section 3.19 of `docs/design/interface.md` proposes what this means in practice. |
| OD-156 | Analysis screens | A wish for later, which decides no details: "whether we can also have some more analytical tool screens specifically for spectrum visualization, so live visualization of the audio spectrum that is coming out of the master bus or possibly out of specific track buses, and then an oscilloscope so that one can visualize a waveform from either a track or a master bus. The spectrum visualization potentially could heavily benefit from the FFT hardware acceleration." Section 6 of `docs/design/roadmap.md` lists what is open. |
| OD-157 | Functions of the buttons | The names of the buttons say what they open: "look at the names of each button and, where the meaning fits, use them for different navigation functions between screens." An agent proposed functions for HOME, EDIT, LFO, ARP, SEQ, ENV, FX, GLO, and SAVE, and for ALGORITHM on the overview. The proposal also extends OD-66: holding a thing and pressing a button opens the function of that button for that thing. The owner answered: "That all sounds good." OD-193 and OD-211 replace the held SAVE, and OD-191 changes how SEQ automates. OD-218 replaces the tap on GLO, and OD-217 forbids that a button has a function for a press and one for a hold on the same screen. Section 5.4 of `docs/design/interface.md` lists the functions. |
| OD-158 | Lights of the buttons | Each state of a light has one meaning on all 14 buttons: "if a button does nothing, it should be off, otherwise it should be either statically (solid) or dynamically (blink or pulse) illuminated. Consider how to consistently assign meaning for button illumination" (spelling corrected). An agent proposed five states, and the owner accepted them with the same answer as OD-157. The lights of the piano keys are an exception, because they show what is there (OD-130, OD-132). OD-217 gives the slow pulse of a button another meaning. Section 3.20 of `docs/design/interface.md` lists the states. |
| OD-159 | Early and late notes in the step editors | The bar stays on its step, and a mark below it shows how early or late the note plays. For drum hits and chops, the owner chose "B: mark below" against moving the bar. For melodies, they later chose the form of the mark: "D: dot on a short line". The line is thin and one step long. The option said that drums would get the same mark, so the project reads the answer as covering drum hits and chops too. |
| OD-160 | Rolls | A roll is a note with repeats, and it means and looks the same in every step editor. The brightness of the repeats shows their levels, and their height stays equal: "Brightness only. Should be the same in the drum editor." A drum hit can last several steps: "rolls in the drum sequencer and piano roll should have identical meaning & ux. That also means that a drum note should be possible to hold for multiple steps" (spelling corrected). A roll therefore covers the whole length of its note. For the level of single drum hits, the owner chose "B: brightness", as in a melody, so the height of a bar no longer shows it. The project reads the whole decision as covering the chops of a sampler clip too. |
| OD-161 | Large view of a held step | While the user holds a step and turns its timing or its repeats, a large view of that step appears, in all step editors. The owner answered "Yes" to this question of an agent. |
| OD-162 | Picture of a chance below 100% | No horizontal stripes. After a sketch with a striped bar, the owner said: "Try something else, also just try not showing it." From new sketches, they chose "B: cut corner": the bar has a cut corner at the top right. By the text of this option, the amount shows only while the step is held. |
| OD-163 | Sound page of the sampler | Speed, pitch, level, and pan share one page, and OCT+ opens it from the grid of the chops. The owner chose both from the answers that an agent offered. The four values apply to "One chop" and not to the whole track, so the page shows the number and the waveform of that chop. The option said that an agent still has to check whether each chop can have its own speed. Section 4.2.9 of `docs/design/engine.md` holds the result. |
| OD-164 | Attack and release of a chop | They belong to each chop, as shot mode and the fade-out do (OD-153). The owner chose this from the answers that an agent offered. |
| OD-165 | Signs in the grid of the sampler | The grid marks each chop: "Shots with arrow A, ADSR with a different icon". Arrow A is one of the sketched arrows. For a chop with an envelope, the owner chose "B: full envelope curve". The text of this option said that the sampler has no decay and no sustain. |
| OD-166 | Pulse and flicker of the lights | The owner saw test lights on the unit. The lights are to "flicker less". This was the answer to whether the slow pulse should also be faster, so its present speed is right. Section 3.20 of `docs/design/interface.md` describes what they saw and the plan of the project. |
| OD-167 | Measuring on the unit | "Let's test the real sound engine on the device, instrument it, and see how much cpu time we actually need to save." The owner also asked for a more accurate emulator: "make sure to do sufficient tests to improve the emulator's accuracy in simulating real device performance". Section 2.4 of `docs/research/hardware.md` holds the first comparison of both. |
| OD-168 | Length of a drum hit without a roll | "Nothing to the sound": the hit sounds until it dies away, however long its note is |
| OD-169 | Envelope page of a chop | It shows the values that the mode of the chop does not use, but "dim". Each knob therefore keeps its function: mode, fade-out, attack, and release. |
| OD-170 | Picture of a project | The list of projects shows small pictures of the clips of each project, and no Tetra: "I think the built version is clearer than the tetra version. cancel using tetra for this". The built version shows the 16 clips and the number of each project. The project reads "this" as the projects only, so the seed (OD-148), presets (OD-146), and samples (OD-149) keep their Tetras. It also reads the answer as leaving projects without a typed name, because the built version has none. |
| OD-171 | Controls of the list of projects | "SELECT and SEL. Also the first 4 white keys". A key that is not selected is lit "solid", and the selected one is to "pulse". The owner added: "press once to select" and "press same button again to open". The keys of empty places are solid too: "Empty places can be lit". |
| OD-172 | Question about unsaved changes | Cancel gets no button on the screen: "Home is enough. Both home and save should be illuminated solid." The owner also answered "Yes" to the question whether the green and the red of the two buttons are fine, although the red is close to the colour of track 1. |
| OD-173 | Way to the project actions | "this seems like it should be edit/home, for consistency". The comment is on the map of the screens and names no exact place. The project reads it as the way between the list of projects and the project actions: EDIT opens the actions of the selected project, and HOME goes back to the list. EDIT then does not open the project itself. OD-242 confirms that EDIT opens the actions. |
| OD-174 | Engines that do not exist yet | The picker of OD-140 shows them dim, as an agent had recommended: "this is fine" |
| OD-175 | Filter envelope of the synthesizer | It may use one of the four modulators of the track, and it has no place on the pages of the synthesizer: "yes, but also don't put the filter envelope in the synth pages. just have filter cutoff envelope modulation as part of presets" |
| OD-176 | Page of the loudness envelope | "This should come before the filter, and should have an icon to indicate what it does" |
| OD-177 | Key tracking of the filter | "the filter should have a parameter to configure keytracking on the filter cutoff". It goes from 0 to 250%, and at the note C2 it changes nothing: "Keytracking should go up to 250% Baseline note should be C2". The project reads C2 as MIDI note 36, the note that the interface calls C2. Section 4.4 of `docs/design/engine.md` proposes the other details. |
| OD-178 | Legato | The parameter `Retrigger` of the synthesizer gets the name legato, leaves the page with the level and the pan, and stands beside the glide. The owner first said: "retrigger on a synth? this seems like a note fx thing." An agent explained that it repeats no notes and proposed this change. The owner answered: "Yes, legato is a much better name. Go with your suggestion". The glide that slides only between connected notes is therefore called `Connected` and not legato. This name is the project's choice, which was explained to the owner. |
| OD-179 | Sub oscillator | The synthesizer gets one: "Sub osc should have similar tuning settings to typical synth VST plugins. Octave at a minimum." After two sketches, the owner chose a page of its own: "Own page is better". The sketch of that page holds the waveform, the octave, the semitones, and the level. Section 4.4 of `docs/design/engine.md` proposes the parameters. Their cost has to be measured on the unit first (proposal). |
| OD-180 | Key of a waiting clip | It flashes twice as fast as that of a playing clip, to which the owner answered "Yes". A second press takes the launch back, and GLO with the key held does not: "No. Pressing the key again takes the launch back". |
| OD-181 | Key of the playing clip while another clip of its track waits | "The clip corresponding to the key pressed is now the clip queued for launch" (spelling as written). The project reads this as follows: the waiting clip is dropped, and the playing one stays. |
| OD-182 | Key of an empty slot | A press selects the slot, as in the sketch, which marks it with a yellow plus. The owner answered "Yes". |
| OD-183 | Copying a clip | A clip may also be copied to another track with the same instrument. The owner answered "Yes". |
| OD-184 | Black keys in the step editor of a drum clip | "Select the specific drum element (8 of the black keys, 3 do nothing), like kick or snare" |
| OD-185 | Rows in the step editor of a sampler clip | "The 16 should all show, but 8 can show on the display at once (page between them), use 2 of the unused black keys to jump between the first and second set of 8 chops in the sequencer. Also use SEQ + OCT+/-". The owner rejected the proposal to show only the rows of used chops. The project reads "unused" as meaning that the other 8 black keys choose a chop of the set, as in OD-184. By OD-202, OCT- and OCT+ change the set without SEQ too. |
| OD-186 | Octave of the keys in the step editor of a melody | "Hold SEQ, press OCT +/-, like with chops". By OD-201, OCT- and OCT+ do this without SEQ too. |
| OD-187 | Key of a step that a longer drum hit covers | "Truncates the longer step, and insert a new step". One press does this. The project reads it as covering the chops of a sampler clip too. |
| OD-188 | Length of a drum hit or a chop | Turning SELECT while the step is held changes it, as in a melody: "Recommendation here is good" |
| OD-189 | Splitting a note of a melody | A double tap splits it. The owner answered "Yes" to the question whether they like it. |
| OD-190 | Values and pages of a note | While a note is held, knobs 1 to 4 change its level, pan, instrument value, and chance ("Yes"). Holding it and pressing EDIT opens full pages for the note: "These are good". A spacing of the repeats that gets tighter or wider is not wanted ("No"). |
| OD-191 | Setting an automation value | "The way it should work for editing an.automation curve is: press and hold a white key, and move knob to set an automation value at that step" (spelling as written). To open the curve of a value, the user holds SEQ and turns the knob of the value, on any page of the sound. The owner chose this from the answers that an agent offered. |
| OD-192 | First screen of the drum kit | White keys 9 to 16 have no function: "No, they should just not do anything". Knobs 1 to 4 change the pitch, the pan, the choke, and the level ("Yes"). |
| OD-193 | Function that only a hold of SAVE reaches | The owner objected to it: "When does only holding it do something? That seems like bad UX". This concerns saving a preset by holding SAVE (OD-157). What replaces it was open at first, because the owner wanted to look at the list of presets: "Tbd." OD-211 decides it: on the screens of an instrument, a press of SAVE saves the preset. |
| OD-194 | Battery indicator | The interface shows the state of the battery: "we should add some kind of battery indicator to the UI". On how to read the level, the owner said: "instead of measuring: look for what other custom firmwares do about battery level". The settings that GLO opens show the battery: "battery should be able to be quickly viewed on the global params screen (press & hold GLO?)". OD-218 replaces this way: GLO is held and EDIT pressed. Section 5.14 of `docs/design/interface.md` proposes the other places and the form, which the owner has not confirmed (question 59 in Section 6 there). |
| OD-195 | Goal: the limits of the device | "part of the goal with this project is to squeeze every last drop of performance out of the device. to show how much it can do when pushed to the very limits. so: performance compromises ultimately are a good thing, it means that we've found how far we can push the device". On claims that a limit is reached, the owner said: "in general, for optimization: if you, or an agent believes that a performance limit has been reached (cannot optimize anything any more), prove it. and if you can't, try harder". PROP-19 proposes what follows from the goal, and Section 5.7 of `docs/design/benchmark.md` what a proof has to show. |
| OD-196 | Basic look of Tetra | Concrete grey, without hair, and with headphones in the blue of the water: "Looking at the intro, I think.tetra should be concrete coloured. And no hair. Just headphones" (spelling as written), "In general, not just for the intro", and "No, headphones should match the water". A hat takes the place of the headphones: "Hat replaces headphones". By the project's reading, hairstyles and body colours stay in the wardrobe of OD-151. Section 4 of `docs/design/tetra.md` proposes the details. |
| OD-197 | Looks of the seven breaks | They stay as drawn, with their hair. The owner agreed to keep the "tetras for the breaks as is". Section 6 of `docs/design/tetra.md` lists them. |
| OD-198 | List of the functions for RAM | The list leaves the files that the dependency hash covers, so that agents can test new versions without a new bootstrap session each time. Every flash checks it automatically instead. The owner decided this on 2026-12-27, on a proposal of an agent. It takes effect with the next bootstrap session, whose attestation covers the new hash. Section 3.5 of `docs/design/device-toolchain.md` gives the limits of the list. |
| OD-199 | Start of CPU1 without a recovery dongle | The test of CPU1 on the unit does not wait for a tested recovery dongle, and the owner accepts the remaining risk: "No. Test the second core now. I doubt it'll be a problem. Worst case, I'll need to buy a new fm-1, and then I'll be more careful". The owner decided this on 2026-12-27, against the recommendation of an agent. Section 5.9 of `docs/design/benchmark.md` holds the steps and their stop conditions. |
| OD-200 | One bootstrap session without the owner | The session with the build that tests CPU1 may run while the owner is away: "Can you relax the rules and run this without me being there?" The owner asked this on 2026-12-28, and the coordinating agent passed it on. The limits of this session are proposals (Section 5.2 of `docs/design/device-access.md`). |
| OD-201 | Octave and pages in the step editor of a melody | OCT- and OCT+ move the keys by an octave, and PRESETS turns the pages of 16 steps. After a trial on the unit, the owner said: "I don't think there is a way to octave shift notes / note input rn. needs to be fixed. Oct +- move pages in the piano roll rn. that should be the presets knob, and oct +/- should do octave shivting of keyboard" (spelling as written). While a note is held, PRESETS still turns the pages of its values. SEQ with OCT- or OCT+ (OD-186) does this no more, because the two buttons do it alone (proposal, Section 5.17 of `docs/design/interface.md`). OD-202 extends the decision to the other step editors. |
| OD-202 | Pages and OCT in the step editors of drums and of the sampler | PRESETS turns the pages of 16 steps there too: "Yes, in all three". In the editor of a sampler clip, OCT- and OCT+ switch between chops 1 to 8 and 9 to 16. In that of a drum clip, they do nothing and stay dark: "Sampler: chops, drums: off". The owner chose both from the answers that an agent offered. While a step is held, PRESETS still turns the pages of its values, and OCT- and OCT+ still undo and redo while another button is held, which is GLO by OD-218. SEQ with OCT- or OCT+ (OD-185) does this no more, because the two buttons do it alone (proposal, Section 5.17 of `docs/design/interface.md`). |
| OD-203 | Occurrence of a note | A note or hit can play in only some of the passes of its looped clip, in the step editors of drums, chops, and melodies. On 2026-12-28, the owner asked for "note occurrence" as in Bitwig Studio: "for example: one could set a note to only trigger every 4th pass." They proposed the form: "a 4-bit bitmask per note. each bit indicates whether a note is triggered on that pass of a loop. so users can write 16-bar effective clips within the 4 bar clip limit". On 2026-12-29, the owner saw sketches of the controls and of a mark in the grid, which was four small dots, and said: "this looks fine for a first try". After pictures of the built mark, they said on the same day: "the look of the occurrences feature on notes in the sequencer is very cluttered and needs revision or to be omitted, but we can come back to that later." The grid therefore has no such mark for now (question 63 in Section 6 of `docs/design/interface.md`). Section 5.8 there describes the rest. |
| OD-204 | Track arming | "in the track overview, rec should allow a user to arm a track". "when a track is armed, the keys functions are only to play notes/chops/hits from that track". "pressing rec again with the same track highlighted un-arms it". "pressing rec on a different track un-arms the currently armed track and arms the highlighted one". "pressing home on the track overview un-arms any armed track". "the intended purpose of this is for sound auditioning and live playing (not clip recording)". |
| OD-205 | LFO without a fade-in | "lfo should not have a fade-in. review what options bitwig's lfo modulators have". After this review, Section 5 of `docs/design/modulation.md` proposes the parameters. |
| OD-206 | View of the modulators | "no need for a view of the 16 modulators of the whole project, just the 4 for each track". This replaces the parts of OD-104 to OD-106 that speak of 16 modulators. On the overview, LFO then opens the four modulators of the selected track (proposal). |
| OD-207 | Options of the distortion | "distortion should have more options. consider what options bitwig distortion modules have, and also what other vsts have". Section 7.3 of `docs/design/engine.md` proposes the options. |
| OD-208 | Slope of the filter | A wish that depends on the computing power: "filter should ideally have a configurable steepness option (e.g. -6/-12/-24dB/oct), but this may be computation limited (but maybe acceleratable with hardware fft/ifft?)". The wish covers the filter inside the synthesizer too. Asked whether that filter also gets the choice of 6, 12, and 24 dB per octave if there is enough computing power, the owner said: "yes". In the synthesizer, knob 1 of the filter's page chooses the type and the slope together, as in "Low 6, Low 12, Low 24, Band...". An agent proposed this, and the owner answered: "Sounds good". Section 8.1 of `docs/design/engine.md` proposes a way without the FFT unit and estimates its cost. |
| OD-209 | Equalizer | "we seem to be lacking any form of equalizer. 3-4 fixed bands (e.g. low shelf, bell, bell, high shelf) would be acceptable - again, tbd based on compute capabilities". The EQ in Section 7.3 of `docs/design/engine.md` has these four bands, and Section 3.6 of `docs/design/interface-code.md` describes its pages. |
| OD-210 | Random modulator | "random mod should offer the choice of either jumpy noise, or smooth, randomly varying value (i.e. randomly sampled sequence vs randomly sampled delta), with options to constrain magnitude & rate (and maybe other things)". Section 5 of `docs/design/modulation.md` proposes the parameters. |
| OD-211 | Ways to the presets | "we should get to presets list in the following ways": "from track overview by pressing SEL (presets of highlighted track)". "from instrument edit screen by pressing SAVE (this should either jump to the first free custom preset slot, or require a user to select a preset slot to overwrite with a confirmation dialog)". "should show quickly & ephemerally when rotating PRESET knob from either of track overview (rotate preset of highlighted track) or instrument edit screen (load preset of current instrument, no confirmation dialog)". The project reads "instrument edit screen" as the first screen of a track and the pages of its instrument. SAVE therefore saves the preset there, and the project on the other screens. Asked whether the presets shown while PRESETS is turned disappear after one second, the owner said: "yes". If PRESETS replaces a sound that was changed and not saved, undo brings it back. An agent proposed this with EDIT held and OCT- pressed, and the owner answered: "that undo method works". By OD-218, GLO is held instead of EDIT. OD-220 gives PRESETS another function on the first screen of a drum track and none on the pages of a hit. Section 5.12 of `docs/design/interface.md` says what has to be built for it. |
| OD-212 | Flow of the start animation | "ideal intro scene should have the following flow": "darkened outline of breakwater, like calm intro". "stormy, rainy". "thunder clouds, lightning flashes briefly illuminate breakwater with tetra". "large wave crashes from left to right onto breakwater". "storm clears, sky brightens, breakwater with tetra fades to be fully illuminated". "title fades in: tetra pod, with words on two lines, superimposed over the scene, and styled like the concrete of the tetrapods". This replaces the choice between the calm and the lively variant. About a sketch of this flow, which lasts 6.7 s, the owner said: "clouds and storm should start onscreen, and clear to the sides (like they are blowing offscreen, like how real weather clears), giving way to clear sky (maybe sun?)". "title looks good", which concerns the variant with bright top faces. "tetra is sitting unnaturally, make the mascot blend in with the breakwater's other tetrapods". A second sketch has the storm from the first picture, clouds that part to the sides, a low sun, Tetra as one of the blocks, and the title with bright top faces. About it, the owner said: "Intro looks great. Can it be written procedurally and fit on the device?" The project reads this as a decision for the sun. Both sketches last 6.7 s, and the owner neither objected to the length nor answered the question about it (question 61 in Section 6 of `docs/design/interface.md`). Section 5.15 there proposes how the animation is computed. |
| OD-213 | Priority of a playable version | A version that the owner can play on the unit comes first: "the earlier I get a version playable on the FM1, the earlier I can give proper ux feedback about what needs to change. the artifact helps me with getting overview, but a lot of the detailed review requires actual user testing". The artifact is a page on which the owner tries the interface. Section 3 of `docs/design/roadmap.md` says what follows. |
| OD-214 | Sketches of the effects and modulators | "the sketches look like a decent start. some things are off". OD-205 to OD-210 are the things that the owner named. This confirms no other detail of these screens. |
| OD-215 | Switch of an effect | The screen with the effects of a track switches each effect on and off, and the page of an effect does not. An agent proposed that knobs 1 to 3 switch slots 1 to 3 there, and the owner answered: "yes. on/off should go in the fx chain screen, rather than on the effect edit screen". |
| OD-216 | Sound of the start animation | A wish that depends on the budget, after the animation has run on the unit: "Once it is proven on device: we should see if there is budget to have some sounds play during the intro". Section 5.15 of `docs/design/interface.md` proposes the sounds. |
| OD-217 | One kind of function for each button | On one screen, each of the 14 buttons has functions for a press or functions for a hold with other controls, never both. Keys may have both where it fits: "Keys will be allowed the dual hold/press function in appropriate contexts, buttons never". The lights of the buttons tell the kind: "Solid illumination should indicate a press function. Slow pulse illumination should indicate a hold function. When a button with a hold function is held, the other buttons or keys that can be pressed in combination with the held button should be illuminated solid." "This means that some of our single press functions may be better off if moved to hold based functions." "In general, I think that we should avoid buttons with hold-based functions doing anything when just held aside from illuminating the keys that they can be combined with. Some buttons or keys that have single press functions could show quick previews when pressed and held. But those keys or buttons have single press functions that are what dictates their illumination state." The purpose is that a user can discover every function "through exploration and following the button illumination conventions". This replaces the meaning of the slow pulse in OD-158. OD-104, OD-106, OD-108, OD-110, OD-157, OD-185, OD-186, and OD-191 give some buttons both kinds, and Section 5.17 of `docs/design/interface.md` proposes how to resolve these collisions. |
| OD-218 | GLO is held | Undo, redo, and the global values belong to GLO, which is only held, on every screen: "I think that undo and perhaps redo if we have that should be done by holding GLO and pressing the respective OCT plus or minus buttons." "For editing global parameters like Tempo, as well as reaching the battery indicator from anywhere, I believe that the correct route is to hold GLO and press edit." Holding GLO and pressing OCT- therefore undoes one step, and OCT+ redoes it, which replaces OD-116. Holding GLO and pressing EDIT opens the global values with the battery, which replaces the tap on GLO in OD-157 and the battery on GLO alone in OD-194. |
| OD-219 | Light of REC with an armed track | REC flashes with the beat while a track is armed. An agent asked what REC shows, because the slow pulse no longer means "on" (OD-217), and the owner chose: "Flash with the beat". |
| OD-220 | Type and engine of a drum hit | While playing the first build with sound on the unit, the owner asked "how do I change between 808 kick and 909 kick", and then decided how it should work. "in the main drum track screen (after pressing edit)": "select hit either with a key or the select knob", "use PRESETS knob to choose the type of hit (kick, snare, clap, etc)", "use the ALGORITHM knob to choose the engine for the hit (808, 909, FM, etc.)". "in the hit editor (after pressing edit on a specific hit)": "ALGORITHM changes engine, nothing else". This changes OD-211 for a drum track: PRESETS loads no preset of the kit on these two screens. The presets stay reachable from the overview, with PRESETS and SEL, and SAVE still saves one. The project reads "nothing else" so that PRESETS does nothing in the hit editor, and that no other control there chooses the sound of the hit. Section 5.11.5 of `docs/design/interface.md` proposes the details. |
| OD-221 | Flashing without proofs | A flash with the owner at the terminal needs no bootstrap session, no proofs, and no new attestation, whatever hash has changed: "enough with the safety proofs. that's why we're using rust". The coordinating agent passed this on after a session with all proofs. The way back does not depend on the firmware, because M-Bootloader answers REC at power-on and lies outside the area that this project writes. By the project's reading, every automatic check stays, also the refusal of a recovery core with a stored failure, and so do the limits of an unattended flash, because nobody could press REC then. Section 5.2 of `docs/design/device-access.md` gives the rule. |
| OD-222 | Waves that show the spectrum | The water of the strip on the overview shows the parts of the sound: "waves on the overview screen could be a good way to visualize the spectrum of the currently paying audio." "could also use several bands to generate different waves that show in different ways (e.g. bass makes big waves that propagate left to right, mid makes ripples, treble makes spray) not sure. depends on if it looks cool". Of the moving sketches, the owner chose the one with these three parts: "B looks great. maybe a bit of randomization of ripple width / amplitude across the screen since that looks a bit too uniform". The second round had a moderate and a stronger version of irregular ripples: "i like it. moderate is good". Section 5.15 of `docs/design/interface.md` describes the chosen sketch. It is not built. |
| OD-223 | Flashing without a command of the owner | The coordinating agent writes builds itself, and the owner types no command: "You need to start doing.these flashes without my manual sommand input" (spelling as written). The coordinating agent passed this on. By the project's reading, the owner still approves flashing in the chat of the current session and is present for an audible build, and every automatic check stays. Section 5.2 of `docs/design/device-access.md` gives the rule. |
| OD-224 | Two synthesizer engines | The virtual analogue engine stays, and one wavetable engine joins it. This replaces the engines of OD-13 and OD-57, so a separate FM engine and physical modelling are dropped. The owner asked whether one wavetable synthesizer could replace all wanted engines with less code. To the combined plan of OD-224 to OD-227, they said: "that sounds like a good plan. loads of sonic potential". A voice has two wavetable oscillators, a sub oscillator, and noise, with FM between the two oscillators while the note plays. Unison of about two is a goal. The cost of a voice is measured before the design is fixed. The owner added: "if we need to keep a voice cap, the ui should somehow show the unison voice budget to users, who can balance between oscillators". If the measurement leads to a cap, unison is therefore one shared budget of the synthesizer. Each of the two oscillators takes a part of it, and the screen shows how much is used and how much is left. When the budget is full, turning a value up stops there, and no other value changes: "stop is good". Section 4.6 of `docs/design/engine.md` proposes the details of the engine, and Section 5.11.6 of `docs/design/interface.md` those of the budget. |
| OD-225 | Warps | A warp is rendered into a new wavetable and not calculated while a note plays: "warp could be a non-real-time feature that is only used to resample a wavetable". The amount of the warp rises from the first wave of the new table to the last, so the position in the table then moves the warp. Warps can be stacked, and undo brings the old table back. A cheap warp that is calculated live may follow if the measurement of OD-224 shows room. The owner has not confirmed a list of warps. Section 4.6.1 of `docs/design/engine.md` proposes one. |
| OD-226 | Space for the wavetables | The LinnDrum is dropped, and its planned space in flash goes to the wavetables. The owner also offered breaks: "potentially give up a break or two if needed. and if there is space still reserved for the linn drum samples, we could drop that also". The breaks of OD-65 stay unless the space is needed. Section 7.2 gives the figures. |
| OD-227 | Wavetables of the user | The unit has some user slots for wavetables, and the user can resample the sound of the synthesizer into a table: "ideally, some number of user preset wavetable slots could exist in storage. then the synth could also resample a wavetable". The number and the size of the slots are open. |
| OD-228 | Writes of the firmware to the project area | On 2026-12-29 the owner answered yes to the question whether the firmware may write to the flash `0xC8000..0xDC000`. The coordinating agent asked it and passed the answer on. The writes come in three steps, each flashed separately: a silent build that only reads, a silent build that writes one block of this area and after which the whole flash is compared with the backup, and the build with sound and saving. Projects of tests may be lost until the format is final, and the unit is switched off once during a save as the last test. The decision covers no other address, no write to a status register of the flash chip, and no answer about a recovery dongle. Section 7.1 of `docs/design/flash-storage.md` describes the steps. |
| OD-229 | Flexibility of the sampler | The owner gave the manual of the plug-in Amigo and wrote: "I want tetrapod's sampler to have similar flexibility". Tetrapod is the later name of this project. About a planned issue with slices at the transients, a chop that plays on past its end, and a keys mode with glide and chords, the owner wrote: "16 chops is plenty. nothing in 62 really fits this project. you can get rid of that. ideally pitching a sample should be possible per-note (a note parameter)." This removes the keys mode from the features of OD-144. On the same day, the owner heard examples with cycles of 3 to 90 ms, a free length of 200%, an LFO on the cycle, and a melody of note pitches, and said: "Stretch sounds are good." The owner also approved the pictures of the pages. The coordinating agent passed all of this on. Sections 4.2.6 to 4.2.9 and 4.5 of `docs/design/engine.md` describe the time-stretch and the pitch of a note. |
| OD-230 | Scope of the modulators | Each modulator runs once for its track: "modulators are always per track". The user cannot choose one for each voice, so an envelope is also one for all notes of the track. The envelopes of the loudness that belong to a voice, a chop, or a drum hit are no modulators and stay as they are, and so do the level, the pan, and the pitch of a note. The note level, key tracking, and the random value of a note are sources of each voice and take none of the four slots, so this decision does not concern them. Section 5 of `docs/design/modulation.md` proposes how such an envelope follows the notes. |
| OD-231 | Shorter checks before a flash | The owner approved three shortcuts that the coordinating agent had proposed, and the coordinating agent passed this on. Each recovery scenario runs once for each distinct image that it boots, on the application in the package, and no longer on the raw image too. `just flash-approved` leaves the emulator scenarios out if `just flash-check` has passed them for the same bytes and programs within the last 24 hours. The test with an image that has no recovery core uses a shorter time limit. Everything else about a flash stays. Section 5.2 of `docs/design/flash-gate.md` and Section 8 of `docs/design/device-toolchain.md` give the details. |
| OD-233 | Macros and key tracking | Each track has 4 macros, as in OD-43. While a track is armed on the overview, knobs 1 to 4 turn the macros of that track. Key tracking is a further choice when the user assigns a modulator (OD-108). Each note uses its own pitch for it, and it takes none of the four modulators. The coordinating agent passed this on. Section 5.10.4 of `docs/design/interface.md` proposes the details. |
| OD-234 | Two voices of the sampler | The sampler gets 2 full voices, which are enough for the owner, so that it can also play samples for effects over a break. Each chop gets a choke group, if a measurement shows that both voices fit. The run of 2026-12-31 shows it (Section 2.5.16 of `docs/research/hardware.md`). Section 4.2.10 of `docs/design/engine.md` has the rules, which are proposals. |
| OD-235 | Measuring both cores without the owner at a terminal | The coordinating agent asked: "May I change the project rule so that I can start the two-core measurement on your FM-1 myself, without the terminal session and the four safety proofs?" The owner answered: "Yes, change the rule and do the test". The coordinating agent passed this on. The permission covers step 8 of the test of CPU1 and no other step. Section 5.2 of `docs/design/device-access.md` gives its limits, which the owner was told before the answer. It also describes the extension of 2026-12-31 to moving tracks and about 3 s of the demo song without sound. |
| OD-236 | Scheduler for both cores | A small scheduler shares the work of each block between both cores: "go ahead with the scheduler". The coordinating agent passed this on. The owner was told before that each block has a short list of jobs with estimated costs, that a job always runs to its end, that a plan for each block comes first, and that a core takes a job from the other one only if this measurably helps. Section 6.2 of `docs/design/instrument.md` proposes the details (PROP-21). |
| OD-237 | Turning the values of a chop | A turned value of a chop does not start the chop again: "can we make adjusting the sample playback params (e.g. like grain length) not retrigger the sample?" The project reads this as all ten values on the three pages of a chop, also while the song is stopped. A chop that sounds already follows the turn. The start and the end of a chop, the choice of its recording, and the choice of a drum sound still play the sound (proposal). Section 3.1 of `docs/design/interface-code.md` gives the details. |
| OD-238 | Space of the stock firmware | The firmware of this project may use the flash that is reserved for the stock firmware, because the stock firmware is not installed. The coordinating agent asked whether it may flash the unit up to `0xE8000`, and whether the firmware may save projects in `0xEA000..0xFE000`. The owner answered "Yes" on 2026-12-31, and the coordinating agent passed this on. The application area therefore ends at `0xE8000`, and `0xEA000..0xFE000` is the store. The approval covers the writes of the running firmware to this store. An earlier one, OD-228, covered only `0xC8000..0xDC000`. All other conditions for a flash stay. `0xE8000..0xEA000` lies in neither range and stays untouched, and so does `0xFF000..0x100000` (proposal). Both hold data of the unit and not of the firmware. Section 4.12 of `docs/research/device-safety.md` holds the evidence, and Section 7.2 the division. |
| OD-239 | Notes and voices of a synthesizer | The settings `Voices` and `Unison` with `Off` and `On` were counterintuitive: "Should be a mono/poly setting, and then unison should be 1-4 instead of on/off." The owner wants to consider more voices later, close to the release, when the firmware is otherwise complete. 2026-12-31. |
| OD-240 | First version that saves, without protection bits and without a recovery dongle | On 2026-12-31 the coordinating agent asked the owner in the chat whether it may flash the version that saves without the protection of the boot area and without a rescue dongle, once all its checks are green. The answer, which the agent passed on: "Yes to flashing for 0.12.0". The owner had been told that the risk is very small, that no test hit the boot area, and that without a dongle nobody could write the backups back if the boot area were damaged. Step 3 of OD-228 therefore goes on the unit as version 0.12.0 without the protection bits of the flash chip and without a tested recovery dongle, after all its checks have passed. The test in which the unit is switched off during a save stays with the owner. Corrected afterwards on the same day: that no test hit the boot area is true only for the trials of an erase. In later trials in the emulator, a random jump during the program of a page changed the boot area in 6 of 4,344 runs (Section 5.7 of `docs/design/flash-storage.md`). The coordinating agent told the owner this, and also that such damage could not be repaired without a dongle and that no way in the software to such a jump is known. It then asked again on the same day: "If the tests show that the step counter works, may I flash v0.12.0 with it to your FM-1, still without the chip's own boot area protection and without a rescue dongle, once all its checks are green?" The answer, which the agent passed on: "Yes flash". The approval of version 0.12.0 thus has two conditions: the image counts the bytes that it sends to the flash chip, and the trials show that this count works. A build that saves without the count is not covered. |
| OD-241 | Demo song in a project slot | "the demo song should be in one of the project slots, not in the code block." It becomes an ordinary project in one of the four slots. The coordinating agent asked whether the user can bring it back after deleting it, and the owner chose "No, deleted is deleted". Ways to bring it back from the computer or on the FM-1 itself were offered and not chosen, so it comes back only from a backup. By the project's reading, a unit whose last project is deleted starts with the empty project of OD-60, even if the deleted project was the demo. The move into a slot is not built, and how the demo gets there is open. |
| OD-242 | Project actions | In the list of projects, EDIT opens the actions of the selected project. The coordinating agent asked which ones the owner wants there, and the owner chose "Copy" and "Delete, with a question first". "Go back to the saved version" was offered and not chosen. Section 5.12 of `docs/design/interface.md` proposes the details. |

The owner was also offered four as the number of connections, inserts, and drum hits, and did not choose it. The 32 connections (OD-43), 3 inserts (OD-6), and 8 configurable hits (OD-12) therefore stay. On 2026-12-24, the owner asked to consider a fourth insert if computing power is left (Section 6 of `docs/design/roadmap.md`).

On 2026-12-26, the owner asked to consider later how far the synthesizer engines can go, for example with warps. OD-224 and OD-225 answer this.

For OD-62, the owner compared the full fade, a ring-down, and a hard cut on 2026-12-23, in blind files with a deep kick, hi-hats, a full kit, and an exposed kick. They said: "1, 3 and 4 sounds fine. 5 has some weird misalignment with the kick top and body". File 5 is the exposed kick, which plays three times. An agent asked in which parts of file 5 they heard the misalignment, and offered the answers all three, only part 1, only part 2, and only part 3. They said: "All three sound like there is an echo or something on the kick body. Part 2 has an extra out of place click". Part 2 was the hard cut. An agent reads the echo as the quiet second kick of that example, which the owner has not confirmed.

On the same day, the owner heard a blind file with a cowbell, a rim shot, and high toms, once with the full fade and once with the ring-down of commit `83a3ff2`, which read only the last 32 samples of a hit. That commit is not on `main`. About both parts they said, with corrected spelling: "They sound a bit weird, but I can't hear any thump. I think I just need to get you some reference samples". The kernel was changed again after both tests.

On 2026-12-24, the owner heard the present kernel in another blind file. A quiet hi-hat replaces a kick, a low tom, a snare, and two FM tones at a ratio of 1 (196 Hz with an index of 0.3, and 262 Hz with an index of 0.5), each at three different moments. The first three are recordings of drum machines. Part 1 was the ring-down and part 2 the full fade. The owner said: "The cuts all sound fine".

For OD-64, the owner compared four versions of the Amen, Funky Drummer, and Think at 165 BPM on 2026-12-23, in a blind file: the original, 4 bits at 22.05 kHz, 4 bits at 16 kHz, and 3 bits at 22.05 kHz. They found 3 bits "a bit muddy" for the Amen and acceptable for the other two, and 4 bits at 16 kHz acceptable for the Amen and muddy for the other two. After listening again they said: "ok, i think 3 bit is acceptable for all 3. sample rate matters way more". The 3-bit version of that test used the distances and the index changes of the 3-bit form of IMA ADPCM. The present format has others, which give less noise (Section 4.2.1 of `docs/design/engine.md`), and the owner has heard it in the later tests of 2026-12-24, which have no comparison with the original.

After the first test, the owner allowed another way to save space: "you are permitted to cut space by resampling the slower breaks to a faster tempo (e.g. 135 bpm)". This stores a slow break at a lower rate. When an agent offered to cut the tails of the slices instead, they said: "trimming the tails is clever. I like it". The lower rate is not used, because the breaks of OD-65 fit without it (Section 7.2).

On 2026-12-24, the owner compared whole slices with three ways to cut the tails, in a blind file with Think and Funky Drummer. They said: "1st of the first break, and 2nd of the second are the only that have zero audible choppiness". Both were the whole slices, so slices stay whole.

In another blind file on that day, the Amen and Funky Drummer played plain, with noise shaping, with more treble, and with both. The owner said: "maybe 2nd sounds a bit better". For both breaks, the second version had shaping of 0.5 and no added treble. Breaks therefore use this setting. The preference is weak.

For OD-65, the owner said on the same day: "3 from amen, 2 from think (woo yea, and drums only)", and later: "you can drop tighten up. i want a second hot pants bar though". The second answer was to a list with 2 bars of Soul Pride and 1 each of Apache, Hot Pants, Funky Drummer, and Tighten Up, beside the bars of the Amen and Think, so it settles the breaks and the number of their bars. On the bar of Think with the voices they said that its loop is better without the end of the voice at its start: "the tail of the woo sounds weird on the kick when not continuing a loop". Every recording is therefore cut so that its start holds only its own sound.

About the first set of these cuts, the owner said on 2026-12-24: "loops are smooth. Some might be slightly off time (like 2nd loop starts a bit too early)". The second recording was the bar of Think with the voices, whose loop was 9.9 ms too short. Section 7.2 gives the corrected cuts, which the owner has not judged yet.

For OD-93, the owner compared a first set of sounds from the FM tone and noise with recordings of both machines. On 2026-12-24 they said: "some of the 808 sounds are quite off. consider: could we use several different synthesis engines for different drum hits (e.g. kicks vs snares vs cymbals)? is there compute budget for more accurate emulation of the 808 and 909?" They added that otherwise fewer recordings and better 808 and 909 drums may be the better choice.

About the recordings they said on the same day: "cymbal samples for the 909 sounds good. linndrum takes priority after 808 and 909." OD-226 has since dropped the LinnDrum. After hearing the models beside the originals, they said: "The new 808 and 909s sound very good". This accepts the use of separate models. The owner was also asked whether the 808 clap, closed hi-hat, and cymbal should be recordings, and named no exception. That the clap and the closed hi-hat are therefore synthesized is an agent's reading and not a decision. The owner decided on the cymbal later, as the next paragraph says.

The owner then compared the 808 cymbal with the recording again and said: "The tail is what really sounds different". On 2026-12-24 they heard four versions beside the recording and chose version a, a corrected synthesis: "A sounds pretty close. Just needs to be louder on the attack". The others were the model of that time, a synthesized attack with a looped recording, and a recording that was cut short. Version a then got a louder attack. The owner heard it beside the recording on the same day and accepted it: "808 cymbal is bang-on. nice". Section 4.3.1 of `docs/design/engine.md` describes the chosen version.

Sections 4.3.1 to 4.3.4 of `docs/design/engine.md` propose the design.

For OD-94, the owner compared three ways to end a stolen synthesizer voice on 2026-12-24, in blind files. In each file, one take ends the voices in the ring-down of OD-62, one with a hard cut, and one with a fade over 256 frames, which lets the old voice go on under the new note:

| File | Sound | Take 1 | Take 2 | Take 3 |
| --- | --- | --- | --- | --- |
| 1 | Loud low saw through a dark filter | Ring-down | Fade | Hard cut |
| 2 | Two loud low saws through an open filter | Fade | Ring-down | Hard cut |
| 3 | Pad chords that lose their oldest note | Ring-down | Hard cut | Fade |
| 4 | Line in which each pluck is stolen by the next one | Ring-down | Hard cut | Fade |

They said: "1: take 3 clicks / 2: 3 clicks / 3: maybe 2 clicks. Not super clear / 4: no clicks, last take sounds louder". An agent reads the answers for files 2 and 3 as takes 3 and 2. The takes that click are then the hard cut each time, and the owner named no fault of the ring-down. The louder take of file 4 is the fade. Its peak is 0.15 dB higher, and its mean level is the same (measured). The owner judged the sound and did not choose a method. Section 10.1 of `docs/design/engine.md` gives the choice of this project.

`docs/design/interface.md` describes the screens, controls, and look of OD-66 to OD-83, OD-104 to OD-114, OD-116, OD-119, OD-130 to OD-134, OD-137 to OD-140, OD-154, OD-155, OD-157 to OD-166, OD-169 to OD-194, OD-206, OD-211, OD-212, OD-215 to OD-220, OD-222, OD-241, OD-242, the unison budget of OD-224, the page of OD-239, the breakwater of OD-54, and the question of OD-59, and holds the proposals and open questions for the rest of the interface. `docs/design/project-format.md` proposes the details of OD-58 to OD-60, and in its Section 5.4 how a project stores the values of OD-164. `docs/design/tetra.md` proposes the details of OD-145 to OD-152, OD-196, and OD-197, and Section 5.12 of `docs/design/interface.md` the screens for them. `docs/design/sequencer.md` proposes the details of OD-40 and OD-41 in its Section 4, and those of OD-45 in its Section 8. PROP-18 proposes what happens to a fifth hit (OD-50) and how the replaced hit ends (OD-62). Sections 4.3 and 7.2 of `docs/design/engine.md` propose the details of OD-63, such as the seed and the level of the noise, the choke groups, and all ranges and defaults.

OD-117 replaces the rule that the lowest note of a chord stays on a sound with one voice, so the engine has to change. If a sound has several voices but fewer than the notes of a chord, the same rule could choose the notes (proposal).

The methods for the goals OD-23 and OD-24 are proposals: PROP-4 for the cores, and PROP-11 for the FFT acceleration. The design for OD-25 to OD-33 is also a proposal, in PROP-12 to PROP-16 and Sections 6.5 to 6.7, and so is the design for OD-35, in PROP-17. PROP-19 proposes how the project works towards the goal OD-195.

## 4. Crates

The directory `crates/` shows which crates exist. The names of crates that do not exist yet are proposals.

| Crate | Kind | Content |
| --- | --- | --- |
| `vave-dsp` | Portable | Oscillators, noise, drum models, filters, envelopes, a limiter, delay lines, codecs, and ramps |
| `vave-mod` | Portable | Parameters, modulators, and automation curves |
| `vave-engine` | Portable | Instruments, effects, voices, tracks, mixer, and master chain |
| `vave-seq` | Portable | Clock, steps, clips, scenes, note effects, and tunings |
| `vave-canvas` | Portable | The packed icons and characters, and the functions that draw shapes, apart from the screens so that they are built for speed |
| `vave-ui` | Portable | The screens, the meaning of the controls, and the pictures |
| `vave-demo` | Portable | The sounds of the instrument: the tracks and the mixer of `vave-engine`, driven by the interface |
| `vave-web` | Host tool, for a browser | The interface and these sounds as a WebAssembly module, and the page that shows them |
| `vave-project` | Portable | The project format, its versions, and its validation |
| `vave-hal` | Hardware | The interface to fm1-rust, the core mailbox, flash ranges, and the FFT unit. Today it holds only the driver of the project store. |
| `vave-store-check` | Hardware | An image for the emulator only, which saves, deletes, and loads projects with the driver of `vave-hal`. It has no recovery core, and nobody flashes it. |
| `vave-recovery` | Portable | The decisions of the recovery core, as state machines |
| `vave-recovery-core` | Hardware | The recovery core, a program linked on its own and embedded in the firmware image |
| `vave-app` | Portable | The instrument as the firmware runs it: the interface, the sounds, the input, and the load report, and a measurement of the sound engine that only the test build holds (`docs/design/instrument.md`) |
| `vave-panel` | Portable | The commands that set the display up, and the matrix of the keys, knobs, and lights, under the licence of their sources (Sections 4 and 5.2 of `docs/design/instrument.md`) |
| `vave-firmware` | Hardware | The binary: start-up, scheduling, screen, controls, and USB. Its package also holds the test binary `vave-dsp-check`, which runs the test kernels as target code, and two binaries for the emulator only: `vave-prototype`, which runs the interface, and `vave-drawing-cost`, which draws its screens for an estimate of their time. |
| `vave-kernels` | Portable | Test kernels that the host and the target both run, the log contract between the images and the runner, and the portable parts of the benchmark: the full load, the cases, the statistics, and the records |
| `vave-ram-timing` | Hardware | The timing program that M-Flasher runs in the RAM of the unit in download mode, and the format of its results |
| `vave-samples` | Host tool | The program that turns WAV files into compressed samples |
| `vave-unit` | Host tool, for Linux | The program on the Raspberry Pi 2 that sends messages to the unit and decodes its answers and the records in RAM |
| `tools/vave-emulator-runner` | Host tool, in its own workspace | Boots images in the emulator and checks their audio, their log, the recovery functions, the clock switch, and the status message |

Section 4 of `docs/design/device-toolchain.md` specifies `vave-dsp-check`, `vave-kernels`, and the runner. `docs/design/recovery-core.md` specifies the two recovery crates, and `docs/design/clock-and-status.md` specifies the clock switch and the status message in `vave-firmware`. Section 9 of `docs/design/flash-gate.md` specifies `vave-unit`, and Section 4.2.1 of `docs/design/engine.md` the formats that `vave-samples` writes. `docs/design/engine.md` specifies `vave-engine`, which also uses `vave-seq`. `docs/design/interface-code.md` specifies `vave-canvas`, `vave-ui`, `vave-demo`, `vave-web`, and `vave-prototype`.

Dependencies point downwards only. `vave-dsp`, `vave-canvas`, `vave-panel`, and `vave-recovery` depend on no other crate of the project. `vave-engine`, `vave-seq`, `vave-project`, and `vave-ui` use `vave-mod`, which uses `vave-dsp`. `vave-engine` also uses `vave-dsp` and `vave-seq`. `vave-ui` also uses `vave-dsp`, `vave-seq`, `vave-engine`, and `vave-canvas`. `vave-project` also uses `vave-seq` and `vave-engine`, and its example uses `vave-dsp`. `vave-hal` uses `vave-project`, and only `vave-firmware`, the image `vave-store-check` for the emulator, and the runner depend on `vave-hal`. The runner takes its simulated chip from there. `vave-recovery-core` and `vave-unit` use `vave-recovery`, and no firmware image contains `vave-unit` or `vave-samples`, which uses `vave-dsp`. `vave-firmware` embeds the linked program `vave-recovery-core` and takes the interface to it from `vave-recovery`. `vave-app` uses `vave-demo`, `vave-engine`, `vave-project`, `vave-recovery`, and `vave-ui`, and with its feature `measurement` also `vave-kernels`, and `vave-firmware` uses `vave-app` and `vave-panel`. `vave-ram-timing` uses `vave-dsp` and `vave-kernels`. `vave-kernels` uses `vave-dsp`, and also `vave-mod`, `vave-seq`, `vave-engine`, and `vave-project`. `vave-store-check` uses `vave-hal`, `vave-kernels`, `vave-mod`, `vave-project`, and `vave-seq`. The runner uses `vave-engine`, `vave-hal`, `vave-kernels`, `vave-mod`, `vave-panel`, `vave-project`, `vave-recovery`, `vave-seq`, `vave-store-check`, `vave-ram-timing`, whose results it reads, and `vave-unit`, with which it carries out step 8 of the test of CPU1 (Section 5.9 of `docs/design/benchmark.md`) and collects the times of the instructions. `vave-firmware` itself uses `vave-kernels` only with its feature `emulator-log`. `vave-demo` uses `vave-dsp`, `vave-engine`, `vave-mod`, `vave-project`, `vave-seq`, and `vave-ui`. `vave-web` uses `vave-demo` and `vave-ui`, and so does `vave-firmware` with its feature `emulator-prototype`, which also uses `vave-seq`. Until `vave-hal` holds the interface to the rest of the hardware, `vave-firmware` depends on `fm1`, the board support crate of fm1-rust, directly.

Portable crates use `no_std` and allocate nothing. They take buffers and tables from their caller, so the same code runs in a host test, in the emulator, and on the unit.

## 5. Proposals

| Proposal | Subject | Content | Settled by |
| --- | --- | --- | --- |
| PROP-1 | Block | 128 frames, as in most FM-1 firmware | Benchmark |
| PROP-2 | Control tick | 32 frames, which is 0.73 ms, with ramps between ticks. OD-51 allows 64 if the load does not fit. | Benchmark and listening |
| PROP-3 | Clock | 320 MHz at first, set by the firmware at start-up because the V15 bootloader hands over 360 MHz, and M-Bootloader 3.1 does too according to its source code (`docs/design/clock-and-status.md`) | Stability test of this unit |
| PROP-4 | Cores | CPU0 runs interrupts, USB, screen, controls, sequencing, and note effects. CPU1 renders. CPU0 takes over part of the rendering if CPU1 is too full. The present firmware renders two tracks and the mixer on CPU0, and the synthesizers and the reverb on CPU1 (Section 6.1 of `docs/design/instrument.md`). | Benchmark |
| PROP-5 | Budget | The slowest block of the heaviest supported project uses at most 80% of a block, which is 2,320 us, on each core. The figure is open again because of OD-195 (question 17 in Section 10). A reserve is needed, because the interrupts and the drawing also take time. | Owner, and measurements on the unit |
| PROP-6 | Fallback | If CPU1 fails its checks, CPU0 renders with fewer voices. In the present firmware, the tracks of CPU1 are silent instead. | Benchmark |
| PROP-7 | Sample arithmetic | `f32` inside the engine, converted to Q23 at the output. WaveGraph's effects work in Q23, so reusing them needs conversions or a change to this proposal. | Benchmark |
| PROP-8 | Codec | Breaks in 3 bits (OD-64), in blocks of 192 bytes with the step sizes of IMA ADPCM and with distances and index changes of their own. Drum hits in 4-bit IMA ADPCM, in blocks of 256 bytes (Section 4.2.1 of `docs/design/engine.md`). | Listening test of drum hits in 3 bits |
| PROP-9 | Rate of the samples | 21.82 kHz for the breaks of OD-65, so that they fit in 176 KiB. 22.05 kHz by default for drum hits, and 44.1 kHz per sample. | Owner, and listening |
| PROP-10 | Interpolation | Hold, linear, and smooth, chosen per automated parameter in a clip | Owner |
| PROP-11 | FFT unit | The live spectrum of OD-156 first, then a test for a time-stretch that uses the unit. The stretch of OD-141 does not use it. | Benchmark |
| PROP-12 | Note effects | A chain per track in a fixed order, between the note sources and the instrument (Section 6.5) | Owner |
| PROP-13 | Pitch | A scale degree or a note, plus a fine offset, from the first version of the project format and the engine interface (Section 6.6) | Design document of `vave-project`, before M6 |
| PROP-14 | Tuning | 12 offsets per octave, one per semitone above the key that the track uses, so that intervals can be unequal (Section 6.6) | Owner |
| PROP-15 | Precedence of key and mode | The setting of a scene replaces that of the project, and a track override wins over both | Owner |
| PROP-16 | Change of key, mode, or tuning during a note | A sounding note keeps its pitch, and the next note uses the new setting | Owner |
| PROP-17 | Battery information | A SysEx request that the main loop answers, outside the recovery core. The answer holds the battery count and the raw supply flags of the chip. No signal is known that shows the chip whether the battery charges (Section 8 of `docs/research/hardware.md`), so the answer does not say it. Section 4 of `docs/design/clock-and-status.md` specifies the message. | Owner |
| PROP-18 | Fifth drum hit | It takes the place of a sounding hit: the same hit of the kit if it sounds, then the quietest, then the oldest. No hit is too young for this. A hit is dropped only if another one replaces it in the control tick in which it would start. The replaced hit stops, and one ring-down for each kit goes on from its last 64 samples and dies away over a few milliseconds (OD-62, and Section 5.6 of `docs/design/engine.md`). | Owner, and listening |
| PROP-19 | Work at the limit of the device | No feature is cut in advance because it might not fit. If the load is too high, optimizations come first. A compromise comes after them, and its description names the measurement that shows the limit. The safety rules of `docs/design/device-access.md` do not change. | Owner |
| PROP-20 | Reverb on the second core | CPU1 computes the shared reverb beside the drums and the sampler, and the sound keeps every bit. The coordinating agent chose this on 2026-12-30 from a study of the work that can move to CPU1, because the owner had asked for room for a second sampler voice. Section 6.1 of `docs/design/instrument.md` describes the division, and Section 14.1 of `docs/design/engine.md` why it adds no delay. On the unit it saves 8.4% to 9.7% of a block in the slowest blocks of the songs (measured, Section 2.5.14 of `docs/research/hardware.md`). | Owner |
| PROP-21 | Division of each block | CPU0 tries all 48 divisions of the tracks and the reverb with estimated costs and takes the one that ends first, at first once for each change of a patch and later for each block. A block has up to two exchanges, and no core takes a job from the other one (Section 14.3 of `docs/design/engine.md` and Section 6.2 of `docs/design/instrument.md`). | Owner, and the measurements of Section 6.2 of `docs/design/instrument.md` |

The ring-down of PROP-18 holds the sum of all hits that were replaced, so a kit needs memory for 4 hits only. All 4 can be replaced in the same tick. `RingDown` of `vave-dsp` applies the gains that a hit had in its last frame. On the unit, the fade that it replaces took 16 to 18% of the slowest block of the full load (Section 2.2.2 of `docs/research/hardware.md`). Section 5.5 of `docs/design/benchmark.md` estimates the cost.

The battery check in Section 8.1 of `docs/design/device-access.md` uses the answer of PROP-17. The request is in the message list in Section 6.2 of that document, as a proposal. Stock firmware does not answer it.

## 6. Audio Path

### 6.1. Flow of a Block

This is the plan. Section 6.1 of `docs/design/instrument.md` describes the simpler flow of the present firmware.

1. CPU0 advances the sequencer by one block and passes the notes from the sequencer, the keys, and MIDI through the note effects of their track. It collects the resulting note events and the automation and control events with their frame offsets.
2. CPU0 writes a job with the events, a job number, and a check word into the mailbox, and signals CPU1.
3. CPU1 checks the job. It runs only a job whose check word matches and whose number is the next one.
4. For each track, CPU1 evaluates modulation at each control tick, renders the voices, and runs the three inserts and the channel level and pan.
5. CPU1 mixes the tracks and the sends, runs the master chain, and writes the output block with its own check word.
6. The audio interrupt on CPU0 copies the block to the DMA buffer. If no valid block is ready, it writes silence with a short fade and counts the miss.

The check words exist because some units misread shared RAM on CPU1 (Section 9 of `docs/research/hardware.md`). They protect the exchange and not the audio state inside CPU1.

### 6.2. Parameters

Each parameter has a base value that the user sets. While a clip automates the parameter, the automation value replaces the base value (OD-42). At each control tick, the note values and the modulation are added to that value, and the result is limited to the range of the parameter. `docs/design/modulation.md` specifies the order and the arithmetic.

A modulator slot holds one modulator. A connection carries its output to a target with an amount, and one slot can have several connections. Any numeric parameter can be a target, because all parameters of a track are in one indexed table. Choices, such as a filter type, are automated by steps and not modulated (proposal). A ramp carries each audio-rate parameter to its next value.

### 6.3. Effects

Reverb and delay exist only as sends, because four copies do not fit in RAM. An insert that needs a delay line, such as the comb filter or the phaser, gets a small fixed buffer per slot. The slot sets the upper limit of any effect's state, so an effect that needs more does not become an insert.

Each send will hold one free effect (OD-113). This replaces the fixed delay and the fixed reverb of the engine and the stored format, so both have to change (Section 6 of `docs/design/roadmap.md`).

### 6.4. USB Audio

The first version sends the stereo master, which fm1-rust supports. Ten channels need a new driver and fit in a full-speed packet (Section 6 of `docs/research/feasibility.md`).

### 6.5. Note Effects

This section is a proposal, except where it cites an owner decision. Each track has a chain of note effects between its note sources and its instrument. The note sources are the sequencer, the keys, and MIDI.

The chain is portable code in `vave-seq`. It allocates nothing and runs on the sequencer's clock, so an arpeggio stays in time with the steps. The user can switch off each effect, and the order is fixed:

1. Latch
2. Chords
3. Arpeggiator
4. Strum
5. Note repeats and bouncing repeats
6. Randomize/humanize
7. Key and mode
8. Tuning

Randomize/humanize comes before key and mode, and the tuning comes last, so a randomized pitch still lands in the key and gets the pitch that the tuning gives it. Chords come earlier but read the key and mode to choose their notes.

The sequencer records before the first effect (OD-28), so recorded notes pass through the chain on playback, and a changed effect also changes how they sound.

The chain of a drum kit or sampler track holds only latch, note repeats, bouncing repeats, and randomize/humanize (OD-33). It has no key, mode, or tuning, so a randomized pitch there follows none.

Randomize/humanize varies velocity through the per-note level, and timbre through the per-note parameter that depends on the engine (OD-16). It can only delay a live note, because the note has no earlier time at which it could play. A note from the sequencer can also play early if the sequencer reads ahead.

Chords, and repeats or arpeggio notes that overlap, need more voices. These voices count against the voice budget of the track, which is open for the synthesizer (question 4 in Section 10).

The parameters of the note effects are parameters of the track, so a modulator slot can drive the numeric ones (OD-14) and a clip can automate them all. CPU1 evaluates modulation (Section 6.1) and CPU0 runs the note effects. Section 7.1 of `docs/design/sequencer.md` proposes how the modulated values reach CPU0.

### 6.6. Pitch and Tuning

This section is a proposal, except where it cites an owner decision. The project format and the engine interface store and pass pitch as a scale degree or a note, plus a fine offset. Neither holds pitch as a whole semitone alone.

This applies from their first version, although the note effects come later (Section 6 of `docs/design/roadmap.md`). Otherwise tunings would need a change of the project format.

A tuning holds 12 offsets per octave, one for each semitone above the key, so it can express quarter tones and other unequal intervals. It is the last step of the chain, so the other note effects work on notes or degrees.

The built-in tunings are tables in `vave-seq`. A tuning that the user edits is stored in the project (OD-30), so the first project format reserves a place for it, or a later format version adds one.

The tuning is a note effect that each track sets for itself (OD-45). Switched off, it leaves equal temperament. PROP-15 proposes which key and mode a track uses, because the project, a scene, and the track can each set them (OD-29, OD-32). PROP-16 covers a change of key, mode, or tuning while a note sounds.

Section 8 of `docs/design/sequencer.md` proposes the tables for the first maqamat, with their sources. Intonation data needs a cited source before it enters the firmware. The source must name the region that it describes, because intonation varies by region.

### 6.7. Glide

Glide belongs to the synthesizer and is not a note effect (OD-27). The proposal places it in `vave-engine`, where a voice moves from the tuned pitch of the previous note to that of the new one.

The glide time and the glide curve are parameters of the track, so a clip can automate them, and the time can also be modulated (Section 6.2). A time of 0 switches glide off (proposal). The curve is one of two at first (OD-47): linear in pitch, or an exponential approach to the new pitch. Glide belongs to M6 (OD-46). Section 7.4 of `docs/design/sequencer.md` proposes which notes glide and from which pitch.

## 7. Memory

### 7.1. RAM

The linker script gives static data, code in RAM, and both stacks 496 KiB. This split takes 492 KiB with its reserve, so 4 KiB stay free besides the reserve (calculated). It is a proposal for the benchmark:

| Use | KiB |
| --- | --- |
| Tracks: voices, inserts, and modulation, 32 KiB for each of 4 | 128 |
| Reverb | 32 |
| Delay, about 1 s of stereo at 22.05 kHz, 16-bit | 88 |
| Open project, and a second one for switching without a stop (OD-118) | 56 |
| Audio, USB, and screen buffers | 40 |
| Code that runs from RAM | 92 |
| Stacks and system | 32 |
| Loops of the metal oscillators for both drum kits (Section 4.3.3 of `docs/design/engine.md`) | 15 |
| Reserve | 9 |

Of the 56 KiB for both projects, the open one uses 34,756 bytes so far, with 4,160 bytes for the history of the undo (Section 4 of `docs/design/sequencer.md`). The second project takes 15,992 bytes (Section 7.9 of `docs/design/project-format.md`).

Together they take 50,748 bytes, or 49.6 KiB, so 6.4 KiB of the row stay free (calculated). The settings and the chops of the open project and the state of the screen also need room there, and Section 7.9 of `docs/design/project-format.md` counts what is left for the screen.

The main code has a stack of 16 KiB, and the interrupts have one of 4 KiB directly below it. `crates/vave-firmware/stacks.ld` sets both sizes and fails the build if the static data reaches the stacks. The kernels already fill three quarters of a stack of 8 KiB, and rendering on CPU0 (PROP-4) comes on top of the main loop. The interrupts use little, because none of them renders (Section 6.1). `just check-device-stack-depth` reports the use of both stacks (Section 5 of `docs/design/device-toolchain.md`). CPU1 needs a stack of its own, which has to fit into the other 12 KiB of the row.

### 7.2. Flash

This is the division that the project aims for. The owner decided on the end of the application area at `0xE8000` and on the range of the projects (OD-238). The division inside the application area and the use of `0xFE000..0x100000` are proposals.

| Range | Use | KiB |
| --- | --- | --- |
| `0x00000..0x04000` | Boot area | 16 |
| `0x04000..0xA4000` | Code and tables | 640 |
| `0xA4000..0xA8000` | Presets | 16 |
| `0xA8000..0xBC000` | Drum hits and wavetables | 80 |
| `0xBC000..0xE8000` | Breaks, or samples of the user | 176 |
| `0xE8000..0xEA000` | Unit data | 8 |
| `0xEA000..0xFE000` | Projects | 80 |
| `0xFE000..0xFF000` | Free | 4 |
| `0xFF000..0x100000` | Unit data | 4 |

The four rows from `0x04000` to `0xE8000` are the application area, with 912 KiB. Breaks, drum hits, and wavetables have 256 KiB, which is 16 KiB more than the starting point of the owner for samples (OD-21). The wavetables share this space since OD-226. The figure for projects follows from their number (OD-58).

The code has to end before `0xA4000`, and `just device-size` prints its present size. Two C firmwares have images of 492 and 563 KiB (Section 5.1 of `docs/research/feasibility.md`), so code size is a constraint and CI reports the size of each device image.

The projects lie in `0xEA000..0xFE000` in every build that saves them, because projects that are stored at another place would be lost. Two steps are left to this division, and both come before the first release:

1. The packager learns to build a package that ends beyond `0xE0000`, where the pinned one stops (Section 4.1 of `docs/design/flash-gate.md`), and one with samples at a fixed place.
2. The breaks move to `0xBC000` together with step 1, and the limits of the linker scripts change with them.

Neither step is done, and their order is a proposal. At present, the breaks lie behind the code, at the first sector of 4 KiB that is free. When the code grows into another sector, they move, and the next flash writes them again. The linker script `breaks.ld` of `vave-firmware` places them, so the firmware knows their address without a header (Section 5 of `docs/design/device-toolchain.md`). Code and data have to end before `0xC4000`, which `breaks.ld`, `table.ld`, and `build.rs` of `vave-firmware` set.

The breaks are a file of their own in the package and no data in a source file, because they are not under the licence of the firmware. They get a fixed place because a later companion app is to replace them with samples of the user, and an update of the firmware must not overwrite those.

An update package then holds only the code and ends at `0xA4000` at the latest, so M-Flasher leaves everything behind it alone. A first installation needs a second kind of package that also holds the breaks. The samples cannot stay a record in the directory of the application, because M-Bootloader refuses to start an application whose record has changed (Section 4.12 of `docs/research/device-safety.md`). They need a header with a checksum of their own, which the firmware checks.

The running firmware may write only the range of the projects (OD-238, Section 9.2 of `docs/design/device-access.md`). Presets, wavetables of the user, and samples of the user each need a range of their own in the allow-list before a build writes them, and the owner has to approve each one.

The presets have 4 sectors for the 12 presets of OD-150 (Section 8.3 of `docs/design/tetra.md`). They use the 16 KiB that a fifth project would have taken (OD-58).

The 36.5 KiB for drum hits hold this set (proposal, sizes calculated for 4-bit blocks of 256 bytes):

| Recordings | Content | Bytes |
| --- | --- | --- |
| 909 | Closed hi-hat at 44.1 kHz, open hi-hat, the whole crash of 1.22 s, and 1.20 s of the ride | 36,096 |
| 808 | Maracas at 44.1 kHz | 768 |
| Free | | 512 |

All other sounds of the 808 and 909 come from the drum models (OD-93). Without a synthesized clap and closed hi-hat of the 808, their recordings would take 6,656 bytes, which is more than the 512 free ones.

The wavetables get the 43.5 KiB that were planned for the LinnDrum (OD-226). A table takes 8 KiB (proposal, Section 4.6 of `docs/design/engine.md`), so 5 tables fit (calculated). Copies of the waves that keep high notes free of aliasing are not in this figure. The factory tables and the user slots of OD-227 share this space (proposal).

The proposed split is 176 KiB for breaks, 36.5 KiB for drum hits, and 43.5 KiB for wavetables. The bars of OD-65 last 21.7 s. In the 3-bit format, they take 177.6 KiB at 22.05 kHz and 175.9 KiB at a common rate of 21.82 kHz (calculated with `vave-samples`). The rate of each recording differs from this by up to 0.5%, because it fills whole blocks:

| Recording | Seconds | Rate in Hz | KiB |
| --- | --- | --- | --- |
| Amen, bars 2 to 4 | 5.21 | 21,819 | 42.19 |
| Think, bar 1 | 2.12 | 21,873 | 17.25 |
| Think, bar 7 | 2.10 | 21,920 | 17.06 |
| Soul Pride, bars 3 and 4 | 3.56 | 21,869 | 28.88 |
| Apache, bar 2 | 2.08 | 21,806 | 16.88 |
| Hot Pants, bars 1 and 2 | 4.25 | 21,761 | 34.31 |
| Funky Drummer, bar 1 | 2.39 | 21,776 | 19.31 |

Bars that follow each other stay one recording. `assets/breaks/breaks.bin` holds the seven recordings one after the other, in the order of the table, and `breaks.tsv` beside it holds their numbers. `just check-breaks` fails if the directory holds anything other than these two files, their licence note, and `SHA256SUMS`. It also compares the checksums of the first three and decodes every block. No other recording is in this repository, and the files that the breaks were cut from are not. The public firmware contains the breaks, with a disclaimer (OD-115).

A loop has the right length if it equals the time from its first kick to the kick after its end. The next table compares the first cuts, which the owner heard, with that time (measured by this project from the peaks of the kick, to about 1 ms):

| Recording | New start in s | New end in s | Error of the first cut |
| --- | --- | --- | --- |
| Amen, bars 2 to 4 | 1.7588 | 6.9664, end of the file | -0.5 ms |
| Think, bar 1 | 0 | 2.1241 | -9.9 ms |
| Think, bar 7 | 12.7064 | 14.8028, end of the file | +7.2 ms |
| Soul Pride, bars 3 and 4 | 3.5790 | 7.1351, end of the file | 0 ms |
| Apache, bar 2 | 2.0723 | 4.1566 | -1.6 ms |
| Hot Pants, bars 1 and 2 | 0 | 4.2467, end of the file | 0 ms |
| Funky Drummer, bar 1 | 0 | 2.3886 | -0.8 ms |

- A negative error means that the loop repeats too early. The two large ones came from a correction that moved one end of a cut and not the other.
- Where a cut ends with the file, no next kick exists. The error then assumes that the whole file is a loop of the right length.
- Hot Pants may still repeat too early. Its last three hits lie 6 to 19 ms closer to the end of the file than the same hits of bar 1 lie to the next kick. The drummer or the cut of the file can be the cause. The recording stays as it is unless the owner hears a fault.

### 7.3. Saving

`docs/design/project-format.md` specifies the format and the project store. These are the main points:

- The project store writes a project to a free place and marks it valid last, so a power cut leaves the old copy intact. The store has 5 places of 4 sectors each, 4 for the projects and 1 free.
- The firmware saves on request, and by default when the user opens another project (OD-59). The setting that makes it ask first belongs to no project, and its place in flash is open (question 10 in Section 6 of `docs/design/interface.md`).
- Each stored project has one header with the format version, the length of the body, and a CRC each for the header and the body.
- After the first save since the start, a project is written again only if it has changed, to limit flash wear.
- Nothing is written while audio plays, until a test on the unit shows that sliced erase causes no underrun.

## 8. FFT Unit

No firmware was found that uses the FFT unit for audio (Section 7 of `docs/research/feasibility.md`). The proposal starts with the live spectrum of OD-156, where a wrong result spoils only the picture. A test for time-stretch follows, with a software FFT as the reference on the host. The first spectrum, behind the curve of an EQ, uses an FFT in software until a run on the unit has answered three questions about the FFT unit (Section 3.10 of `docs/design/interface-code.md`).

Jobs from two cores run one at a time, so one core owns the FFT unit.

## 9. Testing

| Level | Shows | Does not show |
| --- | --- | --- |
| Host tests | Correct DSP, sequencing, and project handling | Target code generation, speed |
| Emulator library, through the runner | The same results from target code as on the host | The chip's own `f32` arithmetic, speed |
| Emulator | The package boots, draws, answers USB MIDI, and produces audio | Device speed, exact FFT results, some resets |
| The unit | Speed, stability, and sound | - |

A test that compares host and target output guards against wrong code from the young compiler (Section 2.2 of `docs/research/rust-toolchain.md`). The instruction set simulator of pi32v2-isa is an occasional second opinion on that comparison, because it is much slower (Section 5 of `docs/design/device-toolchain.md`).

## 10. Open Questions

Answered questions are removed. The others keep their numbers, because other documents cite them.

- Question 4: How many voices does each synthesizer track have? Section 4.4 of `docs/design/engine.md` proposes at most 4.
- Question 5: How do samples other than the preloaded breaks (OD-115) get onto the unit: built into the package, or sent over USB?
- Question 6: Which USB identifier does the firmware use? `1209:0001` is a default that many firmwares share. The firmware uses it for now, so a host tool must not rely on it (Section 5.2 of `docs/design/recovery-core.md`).
- Question 7: How large are the pools of notes and lanes? Section 4 of `docs/design/sequencer.md` proposes 512 notes and 16 lanes of 64 steps, and Section 4 of `docs/design/project-format.md` calculates that 4 projects with full pools fit in flash.
- Question 8: Which parts of WaveGraph become dependencies?
- Question 9: How does the interface reach every feature with 27 keys, 14 buttons, and 7 encoders? The planning of OD-48 answers this, and `docs/design/interface.md` holds its results so far.
- Question 11: How do modulated values reach the note effects, which run on CPU0 while CPU1 evaluates modulation? Section 7.1 of `docs/design/sequencer.md` proposes an answer.
- Question 14: Which interface modes are there (OD-34, planned as OD-48 states), and which performance effects, if any, does the performance mode have? The owner's example for the effects is "loaf breaker", which no document here describes. On 2026-12-24, the owner said about the effects: "Not sure yet. Let's come back to this later". (Owner)
- Question 16: How do the breaks lie in flash beside the program? They are not under the licence of the firmware, so they stay a file of their own and no data in a source file. The choice is between a place of their own, which the build puts behind the code and the firmware finds by a fixed address or a small header with a checksum, and a part of the image that the linker includes. The first one leaves the breaks alone when only the code changes. The design of the flash storage answers this, with the limits of the flash gate for what a package may write.
- Question 17: How large does the reserve of PROP-5 have to be on each core, now that the project aims for the limits of the device (OD-195)? The interrupts take 3.8% of CPU0 on the unit (Section 2.5.11 of `docs/research/hardware.md`). Nobody has measured what the drawing and the sequencer need beside the engine. All of them run on CPU0 (PROP-4), so CPU1 may need a smaller reserve (inferred). Section 5.6 of `docs/design/benchmark.md` compares the measured songs with both budgets and proposes 50% for the rendering on CPU0. Until this is decided, the documents calculate with 80%. (Owner, after a measurement on the unit)

## 11. Security Considerations

The firmware has no network function. It leaves the radio off (proposal), so an attacker needs a USB or MIDI connection or a crafted project file.

- Project and sample data are untrusted, including the tunings in a project. `vave-project` checks every length, index, and version before use, and a bad record is reported and never loaded in part.
- USB MIDI and SysEx messages are untrusted. Parsers have fixed limits and do not panic.
- The update path accepts packages with no signature, as every FM-1 firmware found does. Anyone with USB access can replace the firmware. That risk is accepted.
- Unsafe code is confined to hardware crates. Each block states why it is sound.
- The compiler, LLVM, and board support come from few maintainers. Versions and checksums are pinned, which detects a changed file and not a malicious release.

## 12. Operational Considerations

- Overload: a voice ends before a new note would exceed the budget of its core, and the budget of a core falls after a block that took more than its limit (Section 10.1 of `docs/design/engine.md`, a proposal). The missed blocks are counted and logged.
- Crash: the watchdog resets the unit, and repeated failed boots put it into download mode (Section 9.1 of `docs/design/device-access.md`).
- Loudness: output starts muted, rises by a ramp, and passes the limiter.
