# User Interface

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2027-01-01 |
| Applies to | The screens of the firmware, and what the keys, buttons, and knobs do on them |

## Abstract

The interface is a hierarchy of screens. EDIT opens whatever is selected or held, HOME goes back up one level, and GLO with HOME leads to the overview. The owner has decided on these rules, on screens without help text or names under icons, on the colour palette and rounded shapes, on black keys that switch the screen except in the step editors, and on the main content of five screens: the overview that launches and stops clips, the step editors of a drum clip and of a melody, the grid of the sampler, and the editor of one chop. The owner has also decided how the user reaches the modulators and assigns them to parameters, what the first page of a hi-hat shows, that a roll looks and works the same in every step editor, and that the speed, pitch, level, and pan of the sampler share one page. The list of projects shows small pictures of the clips of each project. The mascot Tetra has a prominent role, and its looks stand in place of names for presets. As a principle for all screens, the user sees what they hear. The names of the buttons say what they open, and each state of a light has one meaning on every screen. On one screen, a button is either pressed or held with another control, and its light tells which. A key may be both. How the user chooses a synthesizer engine is decided provisionally. Most other controls are proposals or open questions, and one table lists what each control does on each screen.

## 1. Introduction

The planning of the screens and controls (OD-48) records its results here. OD and PROP numbers refer to Sections 3 and 5 of `docs/design/architecture.md`.

Section 3 describes what the owner decided. Section 4 holds wishes and ideas of the owner, which are not decisions. Section 5 holds proposals of the project, which the owner has not confirmed, except where it cites an owner decision. A clickable prototype for trying out the flow between the screens runs in the web emulator fm1-emu, as the owner suggested (Section 4 of `docs/design/interface-code.md`). Its image is only for the emulator, and nobody flashes it.

The owner tried the published page of the interface on a phone, but judges the interface on the unit (OD-133). Section 3 of `docs/design/roadmap.md` proposes when the firmware for that is built. The sampler of the page has to show filled chops (OD-134), and the page may hold the real recordings of the breaks (OD-137). The conditions in Section 5.3 of `docs/design/interface-code.md` say what such a page has to hold before it is published.

Section 6 of `docs/research/hardware.md` lists the keys, buttons, knobs, and screen of the FM-1. Three of its facts shape this design: the unit has no back button, the knobs cannot be pressed, and sending a full frame to the screen takes about 77 ms.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines the musical terms.

- sampler: The instrument that plays breaks (OD-10, OD-90).
- chop: One of the 16 parts of recordings that a sampler track holds ready to play. Each has its own recording, start, and end.
- level: The position of a screen in the hierarchy. An editor is one level below the screen that opened it.
- overview: The main screen of one project, one level above its tracks. The owner calls it the overview page or the home screen.
- step editor: The screen that shows the steps of one clip.
- first screen of a track: The screen that opens when the user opens the track. For a sampler, it is the grid.
- hit: One of the 8 drums of a drum kit.
- picker: The screen on which the user chooses a synthesizer engine.
- screen for performing: A screen that is used while the music plays, such as the overview or the mixer.
- screen key: One of the first six black keys from the left, which switch between the screens for performing.
- melody: The notes of a clip on a synthesizer track.
- roll: A note with repeats, on any kind of track. The owner uses this word, and `docs/design/sequencer.md` calls it a note with repeats.
- shot mode: The way of playing a chop to its end without an envelope (OD-153).
- EDIT alone: EDIT pressed while nothing else is held.
- knob: One of the 7 encoders. SELECT is a knob, and SEL is a button.

## 3. Owner Decisions

### 3.1. Levels

EDIT goes down one level, and HOME goes up:

- EDIT alone opens whatever is selected or highlighted (OD-109).
- Holding a thing and pressing EDIT opens the editor of exactly that thing, on the whole device (OD-66).
- Holding a thing and pressing another button opens the function of that button for that thing (OD-157). For example, a clip and GLO open the settings of the clip, and a drum hit and ENV open its decay. OD-217 allows this for keys. GLO is only held (OD-218), so Section 5.17 proposes another order for the settings of a clip: first GLO, then the key.
- A tap on HOME goes up one level. In the overview, it opens the list of projects (OD-110), unless a track is armed (Section 3.25).
- Holding HOME led straight to the overview by OD-110. By OD-217, HOME cannot have both functions, so GLO with HOME does this instead (proposal, Section 5.17).

EDIT opens something and is only pressed. It acts when it goes down.

The owner said about OD-109: "I need to think more about the details". The details can therefore change.

| Screen | Action | Result |
| --- | --- | --- |
| Overview | EDIT alone, with a sampler track selected | Grid of the sampler |
| Grid of the sampler | Hold a key and press EDIT, or EDIT alone with a chop highlighted | Editor of that chop |
| Editor of a chop | Tap HOME | Grid of the sampler |
| Grid of the sampler | Tap HOME | Overview |
| Overview without an armed track | Tap HOME | List of projects |
| Any screen below the overview | Hold GLO and press HOME (proposal) | Overview |

### 3.2. Text on the Screen

No screen shows help text. The help is in the documentation on the web (OD-67). Icons have no names under them, even if they are hard to guess (OD-114).

### 3.3. Grid of the Sampler

The screen shows a grid of 4 x 4 cells and nothing else. Each cell holds the number of a chop, from 1 to 16, its waveform (OD-68), and a sign for its mode (OD-165). Pressing a key highlights the chop on that key and plays it.

The sign of a chop in shot mode is arrow A of the sketches. That of a chop with an envelope is the full curve of an envelope (OD-165).

OCT+ opens a page with the speed, pitch, level, and pan of one chop. The page shows the number and the waveform of that chop (OD-163).

The small waveforms shrink with the fade-out as in the editor of a chop (Section 3.4), so that a chop has the same outline in both places. The grid does not show the dim original height, because the small waveforms have no room for it. Both points are proposals, because the owner said "for the chops" in OD-154 and named no screen.

### 3.4. Editor of a Chop

This screen shows only the waveform, the start, and the end of one chop (OD-69). If the chop has a fade-out in shot mode, its waveform gets smaller towards the end, and no line shows the fade. The original height stays visible behind it, very dim, so the user sees where the fade begins and what it takes away (OD-154).

Each chop has its own shot mode and fade-out (OD-153) and its own attack and release (OD-164). ENV opens the page with these values (OD-157), which Section 5.13 describes. The values that the mode of the chop does not use are dim, so each knob keeps its function (OD-169).

The table in Section 5.4 lists the functions of its knobs. How the user switches between the start and the end is a proposal.

When the view is zoomed in closely, the values of the start and the end have decimals. Question 8 in Section 6 asks for the details.

### 3.5. Projects and Unsaved Changes

A tap on HOME in the overview only shows the list of projects (OD-110), unless a track is armed (Section 3.25). Looking at the list saves nothing, and the music goes on.

The list shows the 4 projects, each with small pictures of its clips and its number (OD-170). A project has no Tetra, and by the project's reading of that decision no typed name either.

SELECT and the first four white keys choose a project (OD-171):

| Action | Result |
| --- | --- |
| Turn SELECT | Selects another project |
| Press SEL | Opens the selected project |
| Press one of the first four white keys | Selects the project of that key |
| Press the key of the selected project | Opens the project |

The light of the selected project's key pulses, and the lights of the other three keys are solid, also for empty places (OD-171). The slow pulse of Section 3.20 is the project's reading of "pulse". On a button it has another meaning (OD-217).

EDIT opens the project actions of the selected project: copying it, and deleting it after a question (OD-242). HOME leads back to the list (the project's reading of OD-173). Section 5.12 proposes the details.

When the user opens another project, the unit first saves the changes of the open one over the version saved before. If a setting of the unit is on, it asks instead (OD-59). Section 4.1 describes the question.

### 3.6. Overview

The overview shows the four tracks as large squares, each with four smaller squares for its clips. It is also the clip launcher. While a clip plays, a line runs clockwise along the border of its square and shows the progress through the clip (OD-71).

If the processor that renders a track fails, the icon and the level of this track turn red on the overview, and the track stays silent until the next start (proposal, Section 6.1 of `docs/design/instrument.md`).

The light of each clip's white key shows the state of the clip:

- The light of a playing clip flashes (OD-130).
- The light of a clip that has content and does not play is lit without flashing (OD-132).
- The light of a clip that waits for its launch flashes twice as fast as that of a playing clip (OD-180).

What a press of a key does depends on the state of its slot:

- The key of a playing clip stops the clip at the start of the next bar (OD-131).
- If another clip of the track waits, the key of the playing clip drops the waiting one instead, and the playing clip stays (the project's reading of OD-181).
- The key of a waiting clip takes its launch back. Pressing GLO while the key is held does not (OD-180).
- The key of an empty slot selects the slot, which a yellow plus marks (OD-182).

A clip can be copied into a free slot of its own track, or to another track with the same instrument (OD-183). Section 5.4 proposes the details of the lights and the stop.

### 3.7. Colours

The four main colours stand for the four tracks on every screen, and for nothing else. The sampler tells the breaks apart by shades of the colour of its track (OD-72).

The step editor of a melody is an exception. Its notes do not have the colour of their track. Their hue shows the pan, with one scale for all tracks (OD-81), and their brightness shows the level (OD-79).

The palette combines two published ones (OD-83). Tokyo Night [TOKYO] gives the dark surfaces, the four tracks, and the pan. The palette of Radix, `radix-ui/colors` [RADIX], gives the yellow of the selection and the white tones. Section 5.5 proposes the values for each use. The look is not final (Section 4.5).

### 3.8. Start Without a Saved Project

If no project is saved, the list of projects does not appear after switch-on, and the unit starts with an empty project. Its tracks 1 to 4 have the drum kit, the sampler, the synthesizer, and the synthesizer again (OD-119).

The demo song is to be an ordinary project in one of the four slots, and a deleted demo does not come back (OD-241). If the last project is deleted, the unit starts with the empty project, even if the deleted one was the demo (the project's reading of OD-241). The owner will make a demo project later (OD-60).

### 3.9. Step Editor

The step editor of a drum clip shows all 8 hits of the kit, each as a row. SELECT chooses a hit, and the 16 white keys insert it at the steps in view (OD-74). Eight of the black keys choose a hit too, and the other three do nothing (OD-184).

The step editor of a sampler clip has a row for each of the 16 chops, in two sets of 8. The screen shows one set at a time, and there are two ways to change it:

- Two of the black keys jump to the first and the second set (OD-185).
- OCT- and OCT+ move between the sets (OD-202).

By OD-185, holding SEQ and pressing OCT- or OCT+ did the same. The interface does not have this any more, because the two buttons do it alone (proposal, Section 5.17).

Eight other black keys choose a chop of the set in view, and the last one does nothing (the project's reading of OD-185).

In the step editors of drums and chops, a step can lie under a longer note of the selected row. One press of its key then ends the longer note there and enters a new note (OD-187). Turning SELECT while a step is held changes the length of its note (OD-188).

In the step editor of a melody, all 27 keys are piano keys. Pressing keys enters notes at the selected step. A key that is held while the step advances makes its note last through these steps. The owner suggested a knob for advancing the step (OD-76). OCT- and OCT+ move the keys by an octave (OD-201). By OD-186 they also did this while SEQ was held, which the interface does not have any more (proposal, Section 5.17).

Values such as the level and the pan belong to each note and not to the step. To change them, the user holds the note, which can be new or already at the selected step, and turns a knob (OD-78). In every step editor, knobs 1 to 4 change the level, the pan, the instrument value, and the chance. Holding the note and pressing EDIT opens full pages for it (OD-190).

Section 3.7 describes the colours of the notes in a melody. If a note began at an earlier step and still lasts at the selected one, its key means that note (OD-80). A double tap on this key splits the note (OD-189).

To set an automation value at a step, the user first holds SEQ and turns the knob of the value on any page of the sound. This opens the curve of the value. There, holding the white key of a step and turning the knob sets the value at that step (OD-191).

In every step editor, PRESETS moves the view by 16 steps for each click, and a turn to the right moves it to the right (OD-201, OD-202). While a note is held, PRESETS turns the pages of its values instead (Section 5.8). In the step editor of a drum clip, OCT- and OCT+ do nothing (OD-202).

A roll has the same meaning, look, and controls in the step editors of drums, chops, and melodies (OD-160):

- The roll covers the whole length of its note, so a drum hit or a chop can last several steps.
- All repeats have the same height, and their brightness shows their levels.

The brightness, and not the height of the bar, also shows the level of a single drum hit or chop, as in a melody (OD-160).

The length of a drum hit without a roll changes nothing in its sound (OD-168).

The bar of a note that plays early or late stays on its step. A dot on a thin line, which is one step long and lies below the bar, shows the shift (OD-159). For drum hits and chops, the form of the mark is the project's reading of that decision.

While the user holds a step and turns its timing or its repeats, a large view of that step appears, in every step editor (OD-161).

The bar of a hit with a chance below 100% has a cut corner at the top right. The amount shows only while the step is held (OD-162).

### 3.10. Screen Keys

The first six black keys switch between the screens for performing. A tap on a key switches to its screen. Holding the key shows the screen only until the key is released (OD-77).

Two of the screens are the overview and the mixer, and the others are open. The step editors are exceptions:

- In that of a melody, the black keys play notes (OD-76).
- In those of drums and of the sampler, they choose hits and chops (OD-184, OD-185).

Section 5.6 lists what the black keys do on every screen.

### 3.11. Shapes

Larger shapes have rounded corners, such as the squares of the overview. The notes in the step editor of a melody stay rectangles (OD-82).

### 3.12. Modulators

A view shows the four modulators of one track, and no view shows all 16 of the project (OD-206). On the overview, the LFO button opens the view for the selected track (proposal). The view shows information about each modulator without clutter (OD-104).

| Action on the overview | Result |
| --- | --- |
| Hold LFO | The view shows as long as the button is held. Releasing it after a hold does nothing more (OD-104). |
| Tap LFO | The view stays, with a yellow outline on one modulator. SELECT moves the outline, and SEL or EDIT opens the modulator (OD-106). |

OD-105 gave each of the 16 modulators a white key, which opened it while LFO was held. Which keys open the four modulators of one track is open (question 21 in Section 6).

On the screen of a modulator, EDIT opens a page with all its connections (OD-111).

On its own screen, a modulator can be switched between two ways of moving a parameter (OD-107):

- Unipolar: It moves the parameter from the set value by the chosen amount in one direction, which is positive or negative.
- Bipolar: The set value is the midpoint, and the parameter moves in both directions.

A modulator is assigned on the screen that shows the parameter. The user holds LFO and turns the knob of the parameter, which is one of knobs 1 to 4. While LFO is held, ALGORITHM chooses which of the four modulators of the track is assigned (OD-108). Key tracking is a further choice there, in which each note uses its own pitch and which takes none of the four modulators (OD-233).

By OD-217, LFO cannot have both the tap and the hold on one screen, and a hold alone shows nothing. The project assumes that LFO is only held, and that EDIT opens the view then (Section 5.17). The interface works this way, so the table above no longer describes it.

### 3.13. Pages

If a screen has several pages, OCT+ moves forward to the next one, and OCT- moves back (OD-112). The step editors are an exception. A page there is 16 steps (OD-75), and PRESETS turns the pages (OD-201, OD-202).

### 3.14. Sends

The two effects that all tracks share are called sends. Each send gets one free effect, with delay and reverb at the start (OD-113). Section 6 of `docs/design/roadmap.md` holds the work that this needs.

### 3.15. Undo

On every screen, holding GLO and pressing OCT- undoes one step, and holding GLO and pressing OCT+ redoes it (OD-218).

### 3.16. First Page of a Hi-Hat

The page shows two pictures side by side, each above the two knobs that change it (OD-139):

| Picture | Knobs | What the knobs do |
| --- | --- | --- |
| Left: the wave that dies away | 1 and 2 | `Bite` and `Decay` |
| Right: a filter curve | 3 and 4 | `Tone` moves the peak, and `Low cut` moves the edge. What the low cut removes turns grey. |

### 3.17. Choice of a Synthesizer Engine

This way is provisional, because the owner wants to come back to it (OD-140):

1. Turning ALGORITHM on the first screen of a synthesizer track opens the picker. It shows one picture for each engine, the virtual analogue and the wavetable one (OD-224). An engine that does not exist yet is dim (OD-174).
2. SEL confirms the choice, and HOME cancels it.

The settings that the engines share stay, such as the envelope of the loudness and the glide. The settings of the new engine start with a good basic sound. A preset brings its engine with it.

Undo should bring the old engine back. Section 5.11.2 lists what the present design lacks for this choice.

### 3.18. Tetra and Looks

The mascot Tetra, a tetrapod, has a prominent role in the interface (OD-145). The user dresses it by turning through wardrobe slots, and the result, called a look, stands in place of a typed name for presets (OD-146). The random seed of a project (OD-148) and samples such as the breaks (OD-149) have looks of their own. The project itself has none (OD-170). No screen asks the user to type a name.

The basic Tetra is concrete grey, without hair, and wears headphones in the blue of the water of the breakwater (OD-196).

Presets are saved separately from projects, in 4 preset slots for each of the three instruments (OD-150). The firmware also has factory presets, each with a grey, dressed Tetra (OD-152).

Three controls lead to the presets (OD-211). "The screens of an instrument" are the first screen of a track and the pages of its instrument, which is the project's reading of "instrument edit screen":

| Where | Control | Result |
| --- | --- | --- |
| Overview | Press SEL | The list of the presets for the selected track opens |
| The screens of an instrument | Press SAVE | The list opens to save the sound. It jumps to the first free preset slot, or the user chooses a preset slot to overwrite and confirms this in a dialog. |
| The overview, for the selected track, and the screens of an instrument, except those of a drum track (OD-220) | Turn PRESETS | The list shows, and each click loads another preset without a confirmation. The list disappears after one second. |

The second counts from the last click of the knob (the project's reading). If a turn of PRESETS replaces a sound that was changed and not saved, undo brings it back (OD-211).

`docs/design/tetra.md` lists the wardrobe and proposes how looks and presets are stored. Section 5.12 proposes the screens.

### 3.19. Pictures of the Sound

The user sees what they hear. The owner named this as a design principle for the interface in general (OD-155).

What it means in practice is a proposal. The firmware computes a picture from the same curve or value as the sound. A picture that changes with the sound is preferred to a line, a number, or a symbol laid over it.

The first example is the fade-out of a chop (OD-154). The waveform itself gets smaller, and no line shows the fade (Section 3.4).

The principle guides new screens and proposals. It does not change a screen that the owner has already decided on (the project's reading of OD-155).

### 3.20. Lights of the Buttons

The light of each of the 14 buttons has one of five states, and each state has the same meaning on every screen (OD-158, OD-217):

| Light | Meaning |
| --- | --- |
| Off | It does nothing here |
| Solid | A press does something. While another control is held, a press together with it does something. |
| Slow pulse | It is held together with another button, key, or knob, and does nothing alone |
| Flashes with the beat | Something plays or records, or a track is armed (OD-219) |
| Flashes fast | The unit waits for the user or for the next bar |

The first three states are the owner's words of 2026-12-29 (OD-217). The last two date from OD-158. The owner did not mention them on that day, and the project keeps them for buttons with a press. The owner confirmed the flash with the beat for REC while a track is armed (OD-219). Before OD-217, the slow pulse meant that the screen of a button was open or its function was on. Section 5.17 says what replaces it.

- SAVE is lit only while the project has unsaved changes. The screens of an instrument are an exception, because SAVE saves the preset there (the project's reading of OD-211).
- OCT- and OCT+ are dark where there is no further page, octave, or set of chops, and in the step editor of a drum clip (OD-202).
- The lights of the piano keys are an exception. They show what is there, such as clips, steps, and notes (OD-130, OD-132). Only in the list of projects are the keys of empty places lit too (OD-171).

fm1-rust, the board support code, only switches a light on or off [BSP-PANEL]. A test build therefore dimmed lights by switching them quickly, and the owner saw it on the unit (OD-166):

- The slow pulse is right at its present speed. It has a period of 2,048 ms, in which the light rises from a quarter to full brightness and falls back.
- The lights are to flicker less. A light dimmed at about 65 times a second flickered a lot, and the flicker of one at about 114 was less noticeable.

These rates are calculated. The build scans the 11 columns of the panel with about 5,000 interrupts a second, which gives about 455 sweeps a second. It dimmed a light by leaving it dark in some sweeps, so one that was lit in every seventh sweep flashed about 65 times a second, and one that was lit in every fourth about 114 times.

The project plans to dim a light within the time that the panel gives each column, in every sweep (proposal). The light then flashes at the rate of the sweeps, which the owner has not seen yet.

Section 5.4 proposes the details that this table leaves open.

### 3.21. Pages of the Synthesizer

- The page with the envelope of the loudness comes before that of the filter. It has an icon that says what the envelope does (OD-176).
- No page of the synthesizer shows an envelope of the filter or its amount. Such an envelope is one of the four modulators of the track, and presets bring it with them (OD-175).
- The filter gets a parameter for key tracking, by which the cutoff follows the pitch of the note. It goes from 0 to 250%, with C2 as the note at which it changes nothing (OD-177).
- `Retrigger` is called legato and stands beside the glide (OD-178). The glide that slides only between connected notes is called `Connected`, so that legato names the loudness only (the project's choice).
- The synthesizer gets a sub oscillator with a page of its own, which holds the waveform, the octave, the semitones, and the level (OD-179). Semitones on the third knob are the project's proposal.

Section 4.4 of `docs/design/engine.md` proposes the details of these parameters, and Section 5.11.1 the order of all pages and the place of each value.

### 3.22. Battery

The interface shows the state of the battery, and the global values, which EDIT opens while GLO is held, are the place that can be reached from every screen (OD-194, OD-218). Section 5.14 proposes the details, the other places, and the form.

### 3.23. Breakwater

A strip of tetrapods with waves lies at the lower edge of the overview. The waves are to show the parts of the sound: bass makes large waves, mids make ripples, and treble makes spray (OD-222). A large breakwater is part of an animation at the start of the unit (OD-54). The animation has this flow (OD-212):

1. The breakwater shows as a darkened outline, as in the calm sketch. The clouds and the storm are on the screen from the start.
2. It storms and rains.
3. Flashes of lightning from the thunder clouds briefly light up the breakwater with Tetra.
4. A large wave crashes onto the breakwater from left to right.
5. The storm clears. The clouds blow off the screen to the sides and give way to a clear sky with a low sun. The sky brightens, and the breakwater with Tetra fades to full light.
6. The title "tetra pod" fades in over the scene, with its words on two lines. It is styled like the concrete of the tetrapods, with bright top faces.

Tetra is one of the blocks of the breakwater and blends in with the other tetrapods. Sounds during the animation are a wish for later (OD-216).

Section 5.15 proposes the details.

### 3.24. Switch of an Effect

The screen with the effects of a track switches each insert on and off, and the page of an insert has no switch (OD-215). Knobs 1 to 3 were the switches at first. After a trial on the unit, the owner wished for a knob for the mix of each slot there, so knobs 1 to 3 turn the mixes now, and knob 4 switches the insert in the selected slot (proposal, Section 5.10.1).

### 3.25. Armed Track

The user can arm one track on the overview, to try sounds and to play live. It does not record a clip (OD-204):

- REC arms the highlighted track.
- While a track is armed, the keys only play the notes, chops, or hits of that track.
- REC with the armed track highlighted ends this. With another track highlighted, REC arms that one instead.
- HOME on the overview ends it too.
- Knobs 1 to 4 turn the four macros of the armed track (OD-233). Without an armed track, they set the levels of the tracks as before.

Section 5.16 proposes the rest.

## 4. Wishes and Ideas of the Owner

The owner named the content of Sections 4.1 and 4.2 on 2026-12-24, called it "some ideas", and asked for suggestions. The parts of Section 4.1 that cite OD-172 were decided on 2026-12-27.

### 4.1. Question Before Another Project Opens

With the setting of Section 3.5 on, the unit offers three choices. The SELECT knob moves between those with a button on the screen, and the SEL button confirms. The screen shows icons and no words.

| Choice | On the screen | Direct button |
| --- | --- | --- |
| Save, then open the other project | A green button with a floppy disk | SAVE, which is lit solid (OD-172) |
| Open the other project without saving | A red button with a floppy disk under a circle with a diagonal line | None. The user turns SELECT and presses SEL, which is lit. |
| Cancel, which stays in the project and saves nothing | Nothing, because HOME is enough (OD-172) | HOME, which is lit solid (OD-172) |

The owner agreed to the green and the red of the buttons, although the red is close to the colour of track 1 (OD-172). These two buttons are therefore an exception to OD-72 (the project's reading).

### 4.2. Use of the Controls

"Ideally, we make full use of the various buttons on MVAVE and as well as the knobs." On 2026-12-26, the owner decided what most of the buttons do (OD-157). Section 5.4 lists these functions and proposes the rest.

### 4.3. Earlier Ideas

The owner said about these ideas on 2026-12-24: "At this point, I'm just brainstorming. This isn't hard ideas."

- Projects, clips, and arranging need levels too: "we have to think about the hierarchical flow of the UI".
- The keys should make sound on the first screen: "ideally, when the device first switches on, a new user could immediately start playing sounds". The first screen should be "one that allows a new user to immediately start pressing keys and have the device make sounds".
- Without a saved project, the unit might "go directly into some other screen" than the list of projects. The owner did not name that screen.
- A tutorial in the browser could run beside the unit. Section 6 of `docs/design/roadmap.md` describes it.

### 4.4. Performing

The owner named these wishes on 2026-12-24 and called the functions of the mixer "to be determined". Section 5.7 proposes them.

- The mixer is there "so that we could mix, and change levels of tracks".
- On the mixer, the white keys mute and solo tracks: "from the mixer screen, I would think we want to use the white keys to mute and solo tracks."
- The square of a clip on the overview could show the notes of the clip.

### 4.5. Refining the Look

The owner said on 2026-12-24 that the aesthetics need "a lot of refinement". The palette and the shapes of Sections 3.7 and 3.11 are therefore a direction, and their details can change.

### 4.6. Splitting a Note

For the step editor of a melody, the owner said on 2026-12-24 that "maybe" there should be a quick double tap: "a double tap can split the note at the current step, so that it's the one ends and one begins at the step". On 2026-12-27, they decided on it (OD-189). It applies to melodies only, because one press is enough in the step editors of drums and chops (OD-187). Section 5.8 proposes the details.

### 4.7. Use of Spare Computing Power

If computing power is left, the owner wants to consider a fourth effect slot for each track, or animations and other decoration of the screens. Section 6 of `docs/design/roadmap.md` holds both wishes. Two animations are already decided: the strip of the breakwater and the animation at the start (OD-54).

## 5. Proposals

### 5.1. Hierarchy

The levels are proposals. A way that cites an owner decision (OD) is decided.

| Level | Screen | Reached from |
| --- | --- | --- |
| 1 | List of projects | The overview, with a tap on HOME (OD-110) |
| 2 | The project actions | The list of projects, with EDIT for the selected project (OD-242) |
| 2 | Overview of one project | The list of projects, any level below with GLO held and HOME (proposal), or switch-on with the empty project (Section 5.2) |
| 2 | The other screens for performing, such as the mixer | Their screen keys (OD-77) |
| 3 | A track | The overview, with EDIT alone, which opens the selected track |
| 3 | The step editor of a clip | The overview, with the key of the clip held and EDIT |
| 3 | The view of the four modulators of a track (OD-206) | The overview or a track, with LFO held and EDIT (assumption, Section 5.17) |
| 3 | The settings of a clip | The overview, with GLO held and the key of the clip (proposal, Section 5.17) |
| 3 | The scenes | The overview, with SEQ held and EDIT (assumption, Section 5.17) |
| 3 | The choice of the instrument of a track | The overview, with a turn of ALGORITHM (OD-157) |
| 3 | The two sends | The mixer, with FX (OD-157) |
| 3 | The settings of the project with the battery, then those of the device | Any screen, with GLO held and EDIT (OD-218) |
| 4 | A part of a track, such as a chop | Its track |
| 4 | The three pages of a note | The step editor, with the key of the note held and EDIT (Section 5.8) |
| 4 | The pages of a synthesizer | The first screen of the track, where EDIT opens the selected card (OD-109 and Section 5.11.1). ENV opens the page of the envelope (OD-157). |
| 4 | The picker | The first screen of a synthesizer track, with a turn of ALGORITHM (OD-140) |
| 4 | The pages of a hit | The first screen of a drum track, with EDIT alone for the selected hit (OD-109), or with the key of a hit held and EDIT (OD-66). ENV opens the page with the decay (OD-157). |
| 4 | The sound page of the sampler | The grid of the sampler, with OCT+ (OD-163) |
| 4 | The page with the time-stretch of a chop | The sound page of the sampler, with OCT+ (proposal) |
| 4 | The page with the choke group of a chop | The page with the time-stretch, with OCT+ (proposal) |
| 4 | The shot mode, the fade-out, the attack, and the release of a chop | The sampler, with ENV (OD-157, OD-164) |
| 4 | The effects of a track | The track, with FX (OD-157) |
| 4 | The note effects of a track | The track, with ARP (OD-157) |
| 4 | The seed | The settings of the project (OD-157) |
| 4 | The presets of an instrument | The overview, with SEL for the selected track. A turn of PRESETS on the overview or on the screens of an instrument shows them for one second (OD-211). |
| 4 | The pages of a note | A step editor, with the note held and EDIT (OD-190) |
| 4 | The curve of an automated value | The page that shows the value, with SEQ held and a turn of its knob (OD-191) |
| 4 | The page of one modulator | The view of the four modulators, with SEL or EDIT (OD-106) |
| 5 | Saving a preset | The screens of an instrument, with SAVE (OD-211) |
| 5 | The page of one insert | The effects of the track, where SELECT chooses a card and EDIT opens it (OD-109 and Section 5.10) |
| 5 | The connections of one modulator | Its page, with EDIT (OD-111) |

A tap on HOME leads from each screen to the one above it (OD-110). What it does on the screens for performing is open (question 12 in Section 6). Where it leads from a screen that a button opens from several places is open too (question 41 in Section 6).

### 5.2. Start of the Unit

After switch-on, the animation with the large breakwater plays first (OD-54). Section 5.15 proposes how it ends.

With saved projects, the list of projects appears after switch-on, and the unit does not remember which project was used last (OD-60). In the present version, the first place that is not empty is selected, even if its project cannot be opened. The owner has not decided this. One press of SEL or of its white key opens it.

Without a saved project, the unit opens the empty project (Section 3.8) on the overview. The keys are silent there as long as the clips are empty and no track is armed (Section 3.25). Every track of that project has an instrument, so the keys play after EDIT has opened the selected track or REC has armed it. The present version therefore does not meet the wish that the keys sound at once after switch-on (Section 4.3). A start inside the first track would meet it (proposal, not built).

### 5.3. Saving and Loading

Saving and loading need playback to be stopped. Opening another project therefore stops playback first, before the unit saves or loads. Switching without a stop comes later (OD-118). Saving a preset needs playback to be stopped too, and whether loading one does is open (question 6 in Section 10 of `docs/design/tetra.md`).

### 5.4. Controls

This table gives the functions that change with the screen. A cell or a part of one that cites an owner decision (OD) is decided, provisionally in the case of OD-140, and the rest is proposed. A hyphen means that nothing is proposed yet.

| Screen | White keys | Black keys | SELECT | Knobs 1 to 4 | PRESETS and ALGORITHM |
| --- | --- | --- | --- | --- | --- |
| Overview | Launch the 16 clips or stop a playing one (OD-131), take a launch back (OD-180, OD-181), and select an empty slot (OD-182), four keys for each track. The lights show the state of each clip (OD-130, OD-132, OD-180). While a track is armed, they play it instead (OD-204, Section 5.16). | Section 5.6 | Selects the track (OD-73) | Set the mixer levels of tracks 1 to 4. While a track is armed, they turn its macros (OD-233). | ALGORITHM chooses the instrument of the selected track (OD-157). PRESETS loads another preset for the selected track (OD-211). |
| Mixer | Four keys for each track (Section 5.7) | Section 5.6 | Chooses the row | Change the value of the row for tracks 1 to 4 | General function |
| First screen of a synthesizer track | Play the instrument | Play notes (Section 5.6) | Chooses the card, and EDIT opens it (OD-109) | Change the main values of the four cards (Section 5.11.1) | ALGORITHM opens the picker (OD-140). PRESETS has its general function. |
| Pages of a synthesizer | Play the instrument | Play notes (Section 5.6) | - | Change the values of the page (Section 5.11.1) | General function of PRESETS. ALGORITHM: - |
| Picker | - | - | - | - | ALGORITHM moves through the engines. SEL confirms, and HOME cancels (OD-140). |
| Choice of the instrument of a track | - | - | - | - | ALGORITHM moves through the instruments. SEL confirms, and HOME cancels, as in the picker (OD-157). |
| First screen of a drum track | The first 8 play and select the 8 hits (OD-220, Section 5.11.3). The others do nothing (OD-192). | Section 5.6 | Chooses the hit (OD-220), and EDIT opens it (OD-109) | Change the pitch of the kit, and the pan, the choke, and the level of the selected hit (OD-192) | PRESETS chooses the type of the selected hit, and ALGORITHM its engine (OD-220, Section 5.11.5). |
| Pages of a hit | Play the 8 hits, as on the first screen | Section 5.6 | - | Change the values of the page (Section 5.11.4). Those of the first page of a hi-hat are decided (OD-139). | ALGORITHM chooses the engine of the hit (OD-220). PRESETS: - |
| Grid of the sampler | Highlight and play the 16 chops (OD-68) | Section 5.6 | - | - | General function |
| Sound page of the sampler | Highlight and play the 16 chops | Section 5.6 | - | Change the speed, the pitch, the level, and the pan (Section 5.13). That they share the page is decided (OD-163). | General function |
| Stretch page of a chop | Highlight and play the 16 chops | Section 5.6 | - | Change the speed, the pitch, the cycle, and the length (Section 5.13) | General function |
| Envelope page of a chop | Highlight and play the 16 chops | Section 5.6 | - | Change the values of the page (Section 5.13) | General function |
| Editor of a chop | - | - | Chooses the start or the end | 1 moves it in coarse steps, and 2 in fine steps. 3 zooms the waveform. 4 scrolls it, and changes neither the zoom nor the start or the end (OD-69). | PRESETS changes the break (OD-69) |
| Step editor of a drum clip | The 16 steps in view (OD-74) | 1 to 8 choose the hit (OD-184, Section 5.8) | Chooses the hit (OD-74). While a step is held, changes the length of its note (OD-188). | Change the values of the held note (OD-190) | PRESETS turns the pages of 16 steps (OD-202), or the pages of values while a step is held (Section 5.8). ALGORITHM has its general function. |
| Step editor of a sampler clip | The 16 steps in view | 1 to 8 choose the chop, and 9 and 10 the set of 8 (OD-185, Section 5.8) | Chooses the chop. While a step is held, changes the length of its note (OD-188). | Change the values of the held note (OD-190) | PRESETS turns the pages of 16 steps (OD-202), or the pages of values while a step is held (Section 5.8). ALGORITHM has its general function. |
| Step editor of a melody | Enter notes at the selected step (OD-76) | Enter notes, as the white keys do (OD-76) | Moves the selected step. OD-76 suggests a knob, and SELECT is the proposed one. | Change the values of the held note (OD-190) | PRESETS turns the pages of 16 steps (OD-201), or the pages of values while a note is held (Section 5.8). ALGORITHM scrolls the view up and down. |
| Curve of an automated value | The steps. While one is held, the knob of the value sets it there (OD-191). | - | - | The knob of the value sets it at the held step (OD-191) | - |
| Effects of a track | Play the instrument | Section 5.6 | Chooses the slot, and EDIT opens it (OD-109) | 1 to 3 turn the mix of their slot, and 4 switches the selected one (Section 5.10.1) | General function |
| Page of an insert | Play the instrument | Section 5.6 | Chooses the type of a distortion (Section 5.10.1). For the other inserts: - | Change the values of the insert (Section 5.10.1) | General function |
| View of the four modulators of a track | Question 21 in Section 6 | - | Moves through the four modulators (OD-106, OD-206) | - | General function |
| Page of a modulator | Play the instrument, or select one of the 16 steps on the page of the steps | Section 5.6 | - | Change the values of the modulator (Section 5.10.2) | General function |
| Connections of a modulator | Play the instrument | Section 5.6 | Chooses the connection | 1 changes the amount | - |
| Pages of a note | - | - | - | Change the values of the page (Section 5.8) | - |
| List of projects | The first four select a project, and a second press opens it (OD-171) | - | Chooses a project, and SEL opens it (OD-171) | - | - |
| Project actions | - | - | Chooses a card, and SEL confirms it (proposal) | - | - |
| Dressing Tetra | - | - | - | Turn through the four wardrobe slots of the page. OCT- and OCT+ turn its 2 pages (Section 5.12). | - |
| Presets of an instrument, saving a preset, and the seed | - | - | Question 38 in Section 6 | - | - |
| Sends | - | - | - | - | ALGORITHM changes the effect (Section 5.7). PRESETS: - |
| Settings of the project | - | - | - | Change the tempo, the key, the mode, and the seed (Section 5.18) | - |
| Settings of a recording | - | - | - | Knobs 1 to 3 change the snap of the notes, the count-in, and the clicks (Section 5.19) | - |
| Scenes, settings of a clip, and settings of the device | - | - | - | - | - |

The general function of PRESETS is to change the content: a preset, a break, a sample, or the type of a drum hit (OD-220). For a preset, it shows the presets of the instrument for one second and loads another one with each click. This is decided on the overview and on the screens of an instrument other than the drum kit (OD-211, OD-220), and proposed on the other screens with this function. In the step editors, PRESETS turns the pages instead (OD-201, OD-202). The general function of ALGORITHM is to change the kind: the instrument of a track, the engine of a synthesizer or of a drum hit (OD-220), or the type of an effect. While LFO is held on a screen with parameters, ALGORITHM chooses the modulator instead (OD-108).

The name of a button says what it opens, on every screen (OD-157). What this is in detail depends on the screen for SEQ, ENV, FX, LFO, SEL, OCT-, and OCT+. Each button is either pressed or held with another control, as the next table shows (OD-217).

| Button | Function |
| --- | --- |
| HOME | A tap goes up one level, and in the overview it opens the list of projects, or only ends the arming of a track (OD-204). With GLO held, it leads to the overview (proposal). In the picker (OD-140) and in the question about unsaved changes (OD-172), it cancels. |
| EDIT | Opens whatever is selected (OD-109) or held (OD-66). While GLO is held, it opens the global values (OD-218). In the list of projects, it opens the project actions and not the project (OD-242). |
| SEQ | Is only held (assumption, Section 5.17). With EDIT, it opens the steps of the clip, and on the overview the scenes. While a knob turns, it opens the curve of the knob's value on every page of the sound (OD-157, OD-191). |
| ENV | Opens how a sound changes over time (OD-157): the envelope of the synthesizer, the decay of a drum hit, or the shot mode, the fade-out, the attack, and the release of a chop (OD-164) |
| LFO | Is only held (assumption, Section 5.17). With EDIT, it opens the view of the four modulators of a track (OD-157, OD-206), from the overview or from inside a track (Section 5.10.2). On a screen with parameters, it assigns a modulator with a knob (OD-108). |
| FX | Opens the effects of the track (Section 5.10.1). In the mixer, it opens the two sends (OD-157). |
| ARP | Opens the note effects of the track (OD-157) |
| GLO | Is only held, on every screen, and does nothing alone. With OCT- it undoes, with OCT+ it redoes, and with EDIT it opens the global values: the tempo, the key, the mode, the seed, and the battery (Section 5.18), then the settings of the device (OD-218). |
| SAVE | Saves the project (OD-157). On the screens of an instrument, it saves the preset instead (the project's reading of OD-211). It has no second function that only a hold reaches, because the owner objected to that (OD-193). |
| SEL | Confirms, also in the picker (OD-140). On the overview, it opens the list of presets for the selected track (OD-211). In the list of projects, it opens the selected one (OD-171). In the view of the modulators, it opens the selected one (OD-106). |
| OCT-, OCT+ | Turn the pages on every screen that has pages (OD-112), except in the step editors. In that of a melody, they change the octave (OD-201). In that of a sampler clip, they change the set of 8 chops, and in that of a drum clip they do nothing (OD-202). In the grid of the sampler, OCT+ opens the sound page (OD-163). On the other screens, they change the octave. While GLO is held, they undo and redo (OD-218). |
| REC | On the overview, arms the highlighted track or ends this (OD-204). On the screens of a track, it begins a take, and it ends a running or waiting one on every screen (Section 6.4 of `docs/design/sequencer.md`). With GLO, it opens the settings of a recording (Section 5.19). |
| PLAY/STOP | Starts and stops the song. Section 6.4 of `docs/design/sequencer.md` proposes what it does during a count-in. |

Before OD-217, SEQ, LFO, and HOME had a function for a press and others for a hold (OD-104, OD-106, OD-110, OD-157). Section 5.17 says how the project resolves that.

On the other screens where OCT- and OCT+ turn the pages and the keys play the instrument, holding SEQ and pressing one of them also changes the octave (proposal, question 1 in Section 6, not built).

A button that opens a screen together with a held one ends the hold. The lights then show what the new screen offers, also if the held button goes up later (proposal).

These proposals complete the functions of OD-157:

- A press of SAVE saves the project or, on the screens of an instrument, the preset (OD-211). Holding it does nothing more.
- GLO opens the settings of a clip together with its key: first GLO, then the key.
- A press of a screen key counts as held after 350 ms in the present interface.
- If the held thing has no function for a button, the button acts as if nothing were held. This matters on screens where the keys play notes.
- On the overview and the mixer, holding SEQ automates nothing, because no lane reaches the values of the mixer (OD-14).
- On the overview, ENV, FX, and ARP act on the selected track.
- ENV opens page 4 of a synthesizer (Section 5.11.1) and the first page of a hit (Section 5.11.4), because these pages hold the envelope and the decay. The shot mode, the fade-out, the attack, and the release of a chop get a page of their own, because the editor of a chop shows only the start, the end, and the waveform (OD-69).

These proposals complete the lights of Section 3.20:

- SAVE is also dark while the song plays, because a press does nothing then. This applies as long as the unit can save only while playback is stopped (OD-18).
- SAVE is also dark while the battery is too low for a save (Section 5.14), because a press does nothing then. This includes the question about unsaved changes, where SAVE is otherwise solid (OD-172).
- A button whose screen is not built yet is dark, because it does nothing yet.
- If several meanings apply at the same time, the one furthest down in the table of Section 3.20 wins.
- The button of the open screen is off (Section 5.17).
- PLAY/STOP is solid while the song is stopped and flashes with the beat while it plays. REC flashes with the beat on the overview while a track is armed (OD-219, Section 5.16), and Section 6.4 of `docs/design/sequencer.md` gives its light on the other screens.
- OCT- and OCT+ are solid where they change the octave or the set of chops, and dark at the end of the range. While GLO is held, they are solid if there is a step to undo or to redo.
- SEL is solid where it confirms a choice, and on the overview, where it opens the presets (OD-211).
- In the question about unsaved changes, SAVE and HOME are solid (OD-172), and so is SEL.
- A fast flash is twice as fast as the beat, for the buttons as for the keys of the clips.

On the overview, the light and the key of a clip depend on its state, as long as no track is armed. The parts without an OD number are proposals:

| State of the clip | Light of its key | A press of its key |
| --- | --- | --- |
| Empty slot | Dark | Selects the slot and its track (OD-182). If the clip in the slot plays or waits without notes, the key acts as for a clip with content. |
| Has content and does not play | Lit without flashing (OD-132) | Launches the clip |
| Waits for its launch | Flashes twice as fast as that of a playing clip (OD-180) | Takes the launch back (OD-180) |
| Plays | Flashes (OD-130) with the beat | Stops the clip at the start of the next bar (OD-131) |
| Plays, and another clip of its track waits | Flashes (OD-130) with the beat | Drops the waiting clip (OD-181). The playing clip goes on without a new start. |
| Plays and waits for its stop | Flashes twice as fast as that of a playing clip | Takes the stop back, so the clip plays on |

A yellow frame with a plus marks the selected slot while it is empty, as in the sketch of OD-182. SEQ with EDIT opens the step editor of the slot, until the screen of the scenes exists. EDIT alone still opens the track (proposal).

A fast flash therefore means waiting on the buttons (OD-158) and on the keys of the clips. For a clip that waits for its launch, OD-180 decides this, so OD-132 covers only clips that neither play nor wait. For a clip that waits for its stop, the fast flash is a proposal.

These lights cannot show the colour of a track. fm1-rust, the board support code, only switches the LED of a key on or off. PLAY/STOP alone has two LEDs, a green one and a warm one, which the code calls both red and amber [BSP-PANEL]. The owner asked on 2026-12-25 to use colour if the LEDs can show it.

Even when the launch quantization is finer than a bar, the stop waits for the next bar (proposal). Section 5 of `docs/design/sequencer.md` gives a stop no such rule of its own, so that section has to change if the owner agrees.

On a stopped unit, the key of a clip also starts playback. By Section 5 of `docs/design/sequencer.md`, a launch on a stopped unit waits until playback starts, so that section has to change once the owner confirms this proposal.

On the overview, holding the key of a clip and pressing EDIT opens the clip (OD-66), but pressing the key also launches the clip or, if it plays, asks for its stop. The interface treats this side effect as follows, and Section 5.17 proposes how GLO opens the settings of a clip (OD-157):

- EDIT takes back the launch or the stop that this press asked for (proposal, built). This works as long as it still waits, which by default lasts until the next bar. If the clip has started in the meantime, it plays on. If the key had started a stopped unit, EDIT stops it again.
- GLO does not take a launch back (OD-180). If GLO is held first, the key asks for no launch and no stop (proposal). If the key goes down first, GLO changes nothing.

The command `CancelLaunch` of `vave-seq` takes back a waiting launch or stop (Section 5 of `docs/design/sequencer.md`). Question 11 in Section 6 asks about EDIT.

A change applies at once, and leaving an editor with HOME never asks for a confirmation. The user can undo it (OD-218). Applying a change does not save the project (OD-59).

### 5.5. Colours

Yellow always means selected or active, so it is none of the four main colours of Section 3.7.

In the step editor of a melody, a louder note is brighter. OD-79 does not say which way the brightness goes. A selected note gets a yellow outline and no yellow fill, so that its own colour still shows its level.

These are the proposed uses of the palette of OD-83. The Radix colours come from its dark set, and using its greys as well is part of the proposal.

| Use | Source | Value |
| --- | --- | --- |
| Behind everything, empty clips, and dark marks on bright shapes | Tokyo Night `bg_dark1` | `#0C0E14` |
| Cards, columns, and step cells | Tokyo Night `bg` | `#1A1B26` |
| Selected cards, buttons, tracks of sliders, and black piano keys | Tokyo Night `bg_highlight` | `#292E42` |
| Text, white piano keys, the line around a playing clip, active mute and solo, the square behind the icon of the armed track, and the end marker | Radix `slate12` | `#EDEEF0` |
| Muted text, such as units and the numbers of chops and hits, and the small waveform of the whole break | Radix `slate10` | `#777B84` |
| Whatever is selected or being edited | Radix `amber9` | `#FFC53D` |
| Track 1 | Tokyo Night `red1` | `#DB4B4B` |
| Track 2, and the shades of the sampler | Tokyo Night `green2` | `#41A6B5` |
| Track 3 | Tokyo Night `green1` | `#73DACA` |
| Track 4 | Tokyo Night `magenta` | `#BB9AF7` |
| Notes panned to the left | Tokyo Night `blue` | `#7AA2F7` |
| Notes in the centre | Radix `slate12` | `#EDEEF0` |
| Notes panned to the right | Tokyo Night `red` | `#F7768E` |
| Cells at the playing step | Radix `slate9` | `#696E77` |
| The waveform outside the chop | Radix `slate7` | `#43484E` |

The white for centred notes is the project's reading of "white of piano roll" in OD-83. The owner has seen it beside the grey `slate11` and can still object.

The white is proposed because people with weak green vision can hardly tell that grey from the red of notes panned to the right (colour distance 6). They can tell the white from the red clearly (22). The cost is that a centred note looks a little louder than a panned one of the same level.

Quiet notes that are panned only slightly stay hard to tell apart for colour-blind people. The number at the bottom of the screen, such as R50, is therefore the safe way to read the pan.

No meaning rests on colour alone where a shape or an icon can carry it too. The dark tones in the table are provisional until they are judged on the screen of the unit, whose colours have not been measured.

### 5.6. Black Keys

The unit has 11 black keys. This table lists what they do on every screen. A cell without an OD number is a proposal:

| Screen | Black keys |
| --- | --- |
| Overview, mixer, and the other screens for performing | The general functions below |
| Overview while a track is armed | Play notes of an armed synthesizer. For drums and the sampler, they do nothing, because all keys belong to the armed track (OD-204, Section 5.16). |
| First screen of a drum track, and the pages of a hit | The general functions |
| Grid, sound page, and envelope page of the sampler | The general functions (question 4 in Section 6) |
| First screen and pages of a synthesizer track | Play notes (question 60 in Section 6) |
| Effects of a track, page of an insert, page of a modulator, and its connections | Play notes on a synthesizer track (question 60 in Section 6). On the other tracks, the general functions. |
| Step editor of a drum clip | 8 keys choose the hits, and 3 do nothing (OD-184). Keys 1 to 8 from the left stand for hits 1 to 8. |
| Step editor of a sampler clip | 8 keys choose a chop of the set in view (the project's reading of OD-185), 2 choose the set (OD-185), and 1 does nothing. Keys 1 to 8 from the left stand for the chops, 9 for the first set, and 10 for the second. |
| Step editor of a melody | Play and enter notes (OD-76) |
| Editor of a chop, pages of a note, and curve of an automated value | Nothing proposed yet |
| Picker, choice of the instrument, and view of the four modulators | Nothing proposed yet |
| List of projects, project actions, presets, saving a preset, dressing Tetra, and the seed | Nothing proposed yet |
| Sends, scenes, settings of a clip, and settings of the project and the device | Nothing proposed yet |

Keys that do nothing are dark, because the lights of the keys show what is there (OD-158).

The general functions are the same on every screen that has them:

| Black keys, from the left | Function |
| --- | --- |
| 1 to 6 | The screen keys (OD-77): the overview with its clips, the mixer, the performance effects, and three that are free. Only the first two screens are decided. Each of the other four keys is dark and opens an empty screen. |
| 7 to 10 | Start scenes 1 to 4 |
| 11 | Fill, while the key is held |

A launch or a stop that comes from a scene and still waits makes the light of its clip flash fast on the overview, as in Section 5.4. A scene stops a track by the launch quantization, because OD-131 covers only the key of a clip.

Inside a synthesizer track, including the step editor of its clips, the black keys play notes. In the step editors of drums and chops, they choose the row (Section 5.8). They start no scene and play no fill there. To switch the screen from any of these screens, the user holds GLO and presses HOME, which leads to the overview, and then presses a screen key.

### 5.7. Mixer

The mixer has a column for each track and a row for each of four values: level, pan, and the levels of the two sends.

FX opens the effects of the two sends (OD-157), because all tracks share them. On that screen, OCT- and OCT+ switch between the sends, and ALGORITHM changes the effect (proposal).

Each track has four white keys: mute, solo, and a throw for each of the two sends. A throw feeds the track to the send while its key is held. Section 8.2.1 of `docs/design/engine.md` specifies these functions as proposals.

### 5.8. Steps

In every step editor, the screen shows the values of a note while its key is held, and knobs 1 to 4 change its level, pan, instrument value, and chance (OD-190). PRESETS turns to a second page of values with the timing, the repeats, the condition, and the course of the level of the repeats, and then to a third one with the passes in which the note plays (OD-203). All four knobs work from the first playable version, because chance moves into it (Section 9 of `docs/design/sequencer.md`).

Holding the note and pressing EDIT opens its full pages (OD-190). The owner approved sketches of the first two pages:

| Page | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- |
| 1 | Level | Pan | Instrument value | Chance |
| 2 | Earlier or later | Number of repeats | Condition (proposal) | Level of the repeats: falls, rises, or stays |
| 3 (OD-203) | Pass 1 on or off | Pass 2 on or off | Pass 3 on or off | Pass 4 on or off |

- OCT- and OCT+ turn these pages (OD-112), and HOME leads back to the step editor (OD-110).
- The instrument value of a note on a chop or a drum hit is its pitch in semitones (OD-229 for chops, a proposal for drum hits). A detent moves it by a semitone, up to 32 to each side, and the page shows it with its sign, and with lines at the octaves (proposal).
- Each knob has the same value on these pages as in the step editor while the key is held (proposal). The sketch had the level of the repeats on knob 3 of page 2, and knob 4 was free, because the spacing stays even (OD-190).
- The sketches have no place for the condition and the fine offset of a note, which Section 4 of `docs/design/sequencer.md` lists. The condition has the free place, and no control changes the fine offset (question 57 in Section 6).

A note can play in only some of the passes of its clip. The owner approved sketches of the third page and of its knobs for a first try, and wanted the mark in the grid revised or omitted (OD-203). The other details are proposals. Except for the last item, all of this is the same in all three step editors:

- On the third page, knobs 1 to 4 stand for the passes 1 to 4 of every 4. A turn to the right switches a pass on, and one to the left switches it off, also the last one. The passes count from the start of the clip (Section 4 of `docs/design/sequencer.md`).
- The page shows four squares, each above its knob. A filled one is on, and an empty one is off. While the clip plays, a white line lies below the present pass. In the step editor, the squares and the line take the place of the values while the note is held.
- Knob 3 of the second page steps through always, fill, not fill, first pass, and not first pass. If a note plays only in some passes, its card there shows their numbers, such as `-2-4`, also for a stored group of 2 or 4 passes. The first detent to the left then sets always, and the first one to the right fill.
- A note has one condition. The squares are filled and dim while it is one that they cannot show, such as fill, and switching a pass off then replaces it.
- In the grid, a note that plays in no pass is darker than the quietest one. The grid has no other mark for the passes (question 63 in Section 6). The large view of a held note shows four dots at the lower left if the note plays only in some passes. They stand for the passes 1 to 4 in reading order, and a white dot is a pass in which the note plays.
- In the step editors of drums and chops, a note on the played step turns white only if it plays in this pass, by its condition and its chance. The fill switch counts as it is at the moment, also for a note that has already started.

Section 3.9 describes how the user opens the curve of a value and sets its steps (OD-191). These details are proposals:

- The turn that opens the curve changes no value.
- On the curve, the white keys are the steps on every kind of track, also in a clip with a melody.
- HOME leads back to the page of the sound.

Pressing a key enters a note if there is none. If the note already existed, a short press removes it when the key is released, unless a knob, including SELECT, was turned in the meantime. For a melody note that began at an earlier step, the removal waits for a possible second tap, as described below.

In the step editor of a drum or sampler clip, the key of a step stands for the note of the selected row that begins at that step.

The step editor of a sampler clip works like that of a drum clip, with 8 of its 16 rows in view (OD-185). When SELECT moves past the last chop in view, the other set appears (proposal).

If a longer note of the selected row covers the step, one press ends it there and enters a new note (OD-187). The light of such a key is off, because no note begins there. These details are proposals:

- The new note has the length of one step and the usual values of a new note. The rest of the longer note is lost.
- One undo takes back both changes.
- The repeats of a roll that lie before the cut keep their times, and the later ones go. If the shorter length cannot hold these times exactly, the roll gets the number of repeats that comes nearest, and at least one. Repeats that get quieter or louder spread over the smaller number.

The black keys choose the row in these two editors (OD-184, OD-185):

- Keys 1 to 8 from the left choose a row: the hit of that number, or the chop at that place in the set of 8 in view.
- In a sampler clip, keys 9 and 10 choose the first and the second set of 8 chops. The place in the set stays (proposal).
- The other keys do nothing and are dark.
- The light of each key that works is solid, and that of the selected row pulses slowly. The key of the set in view pulses too (proposal).
- OCT- and OCT+ also show the first and the second set of chops (OD-202), at the same place in the set.
- If a step is held while another row is chosen, its note stays, and the knobs no longer change it (proposal).

These proposals complete the rolls and lengths of OD-160, in the step editors of drums and chops unless they say otherwise:

- While the key of a step is held, turning SELECT forward lengthens its note, and turning it back shortens it. That SELECT changes the length is decided (OD-188). The row does not change then.
- In every step editor, a held note grows at most to the end of the clip and to the next held note of its row. It never makes the clip longer, and no held note is lost. A note that is not held gives way to the growing one, as before.
- A new note after the end of the clip makes the clip longer, up to the page that the note needs. In a clip with drums, only the steps on which notes start count. Shortening or cutting a note does not make the clip shorter, and removing one does.
- Knob 4 of the second page of values has three positions: the repeats get quieter on the left, stay even in the middle, and get louder on the right. The icon shows the course, and it is dim while the note has a single repeat.
- The course takes the place of the fine offset, which is used the least of these values. Notes still store a fine offset, and no control changes it.
- A bar shows as many repeats as have room, each with a gap. On a note of one step, these are at most 5 in the editors of drums and chops, and at most 6 in that of a melody. A roll with more repeats looks like one with that number there, and the large view and the second page of the note show them all.
- The bar of a chop with an envelope covers the length of its note, because the end of the note releases the chop.
- The bar of a single drum hit or of a chop in shot mode, without repeats, keeps the width of one step, because the length does not end the sound (OD-168 for drum hits). If the note is longer, a dim outline shows the rest of the length.
- The pages of a note stay open when the key goes up. SELECT, PRESETS, ALGORITHM, and the keys do nothing there, and all keys are dark. If several keys are held, the pages show the note of the rightmost one.
- A strip at the top shows the 16 steps of the row around the note, and the note is yellow. On the first page, a picture above each knob shows its value. On the second one, a bar for each repeat shows when it plays and how loud it is, between two lines for the start and the end of the note, and an arrow shows how much earlier or later the note plays.
- The large view of OD-161 appears when the timing, the repeats, or the course of the held note changes, in every step editor. It shows the note with its repeats, their brightness, and its shift, and the notes next to it in the same row, all at the times at which they play. A white line marks the step, and a yellow dot marks where the note begins.
- The large view lies below or above the row of the note, where there is more room, so the row stays visible. It goes away when the key is released, when PRESETS turns to another page of values, and when another key is pressed. If several notes are held, it shows the one of the rightmost key.

These proposals complete the step editor of a melody (OD-76):

- Turning SELECT forward advances the selected step and lengthens the notes of held keys, whether they are new or already existed. Turning it back shortens them.
- On the key of a note that began at an earlier step (OD-80), a single tap removes the note, and a double tap splits it at the selected step. The double tap is decided (OD-189). After the first tap, the unit waits about 250 ms for a second one before it removes the note.
- Both parts of a split note keep its values. If there is no room for another note, nothing changes.
- A note that starts at the selected step cannot be split, so a tap removes it at once.
- OCT- and OCT+ move the keys by an octave (OD-201), and the rows in view move with them. The range ends three octaves above and three below the middle position of the keys. Each track keeps its octave when the user leaves the editor.
- A note whose key is down while the octave changes keeps its pitch, and it ends when the key goes up.
- The view follows the selected step. When PRESETS moves the view by 16 steps (OD-201), the selected step therefore moves with it.

Live recording is another way to enter a melody, and it comes later. Section 6 of `docs/design/sequencer.md` describes both ways, and Sections 5 and 6 of `docs/design/roadmap.md` give their order.

### 5.9. Drawing

The edges of shapes, icons, and text are smoothed. The font is Rubik in two sizes, and in a third one for a name that is too wide for its card.

- Flash: The font and the icons take about 15 KB with their index and the tables that unpack them (Section 3.2.1 of `docs/design/interface-code.md`). The large size holds 90 characters. They count towards the 640 KiB for code and tables in Section 7.2 of `docs/design/architecture.md`. So do the outlines of Tetra, with an estimated 6.9 KB (Section 9 of `docs/design/tetra.md`), and the pictures of the breakwater (Section 5.15).
- RAM: The firmware builds a smoothed tile completely in RAM before it sends the tile to the screen. A tile of 60 x 60 pixels takes 7,200 bytes at 2 bytes for each pixel (calculated). It counts towards the 40 KiB for audio, USB, and screen buffers in Section 7.1 of the same document.
- Processor: The time for drawing is not measured.

The licence notices ship with the firmware: that of Tokyo Night (Apache-2.0), that of Radix (MIT), and the text of the SIL Open Font License 1.1 for Rubik. Section 2 of `docs/research/prior-art.md` does not list the font licence, so the owner has to approve it before the font is used (question 15 in Section 6).

### 5.10. Effects and Modulators

On 2026-12-24, the owner saw a first sketch of these screens and said: "I'm liking the sketches, and the sounds are good. I will review modulator assignment later". The direction of the screens is therefore welcome. Later that day, the owner decided how to reach and assign the modulators (Section 3.12), how to move between levels (Section 3.1), and how to turn pages (Section 3.13). On 2026-12-26, the owner decided that FX opens the effects (OD-157). On 2026-12-29, they said that "the sketches look like a decent start" (OD-214) and named what is off (OD-205 to OD-210). They also moved the switch of an insert to the screen of the effects (OD-215). The other controls on these screens are proposals, and the tables in Section 5.4 list them all.

On the screen of the effects, SELECT chooses a card, and EDIT opens it (OD-109).

The owner has been told of two more changes to the sketch, which are proposals:

- The white keys play the instrument for every kind of track, and SELECT replaces them for choosing a card. The page of the steps is an exception (Section 5.10.2), and the view of the four modulators can become one (question 21 in Section 6).
- The filter page shows when a modulator moves a value.

#### 5.10.1. Effects of a Track

On 2026-12-29, the owner tried the effects on the unit and wished for two changes to the screen of the slots: a knob for the mix of dry and wet for each active slot, and an icon that shows which kind of effect is loaded in each slot. Both exist. On the same day, the owner saw pictures of the new screen and said that they look good. The screen shows the three insert slots (OD-6) side by side, each above its knob. A line shows the way of the sound. It runs through a slot that is on, and past one that is off or empty. At a mix below 100%, it splits, and each part is as bright as its share.

- Each of the six kinds has one icon without a name. It stands in its slot, on the page of the effect, and at the mix of the slot while LFO is held. The icons differ in their shapes, so nobody needs the colour to tell them apart. An effect that is off keeps its icon, but dim.
- An empty slot has only an outline and a plus, as an empty track has on the overview (OD-182).
- Knob 4 switches the effect in the selected slot (proposal). Knobs 1 to 3 do nothing for an empty slot and for an effect that is off (proposal). A modulator can move the mix of an effect that is on, so LFO works on this screen too.

The page of an insert has no switch (Section 3.24). It shows a curve and up to four values, so an insert with more values has several pages (OD-112). The project proposes these pages, as the sketches show them:

| Page | Curve | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- | --- |
| Filter, page 1 | The frequencies that pass, with a dot at the cutoff | Type | Cutoff | Resonance | Slope |
| Filter, page 2 | As on page 1 | - | - | - | Mix |
| Distortion, page 1 | How the input is bent, and a wave before and after | Drive | Bias | Tone | Mix |
| Distortion, page 2 | Not drawn | Level | - | - | - |
| EQ, page 1 | The gain at each frequency, with a dot for each band, and the spectrum of the sound behind it (issue 58) | Gain of the low shelf | Gain of peak 1 | Gain of peak 2 | Gain of the high shelf |
| EQ, page 2 | As on page 1 | Frequency of the low shelf | Frequency of peak 1 | Frequency of peak 2 | Frequency of the high shelf |
| EQ, page 3 | As on page 1 | - | Width of peak 1 | Width of peak 2 | Mix |
| EQ, page 4 | As on page 1 | Type of the low band | Type of the first middle band | Type of the second middle band | Type of the high band |

- Filter: The slope is 6, 12, or 24 dB (OD-208, and Section 8.1 of `docs/design/engine.md`).
- Distortion: The owner wants more options (OD-207), and the project proposes 8 types. A row at the top of the page shows them, and SELECT chooses one. Section 7.3 of `docs/design/engine.md` lists them and says what the engine lacks.
- EQ: The owner misses an equalizer (OD-209). The engine has one with a low shelf, two bells, and a high shelf. Each knob stands for the same band on every page. The shelves have no width. Each band has a choice of types, and all types except the shelves have a choice of slopes, as issue 59 of 2026-12-29 asks. One knob chooses the type and the slope together (proposal), as on the page of the filter of a synthesizer. Only one band of an EQ sounds with the steepest slope of its type, because each one costs time (proposal). Section 3.10 of `docs/design/interface-code.md` describes the dots and the spectrum.

Section 3.6 of `docs/design/interface-code.md` lists the pages that exist.

If a modulator moves a value of the filter, the page shows it. ALGORITHM changes the kind of the effect. PRESETS loads another preset of the instrument, each of which includes all inserts of the track (OD-150), and a single insert has no presets. The effects of the sends open from the mixer (Section 5.7). This screen has no card for them.

#### 5.10.2. Modulators

The view shows the four modulators of one track (OD-206), as the sketch with four cards does. The project proposes these details (question 21 in Section 6):

- LFO with EDIT opens the view, on the overview for the selected track and inside a track for that track (assumption, Section 5.17). That LFO leads to the modulators is decided (OD-157).
- HOME leaves the view.
- On the page of a modulator, a tap on HOME goes up to the view.

Each card shows the shape, a dot at the present position, and the number of connections. ALGORITHM changes the kind of the selected modulator.

The switch between unipolar and bipolar (OD-107) is the knob `Polarity` on the second page of each modulator (Section 3.7 of `docs/design/interface-code.md`).

Badges with the numbers 1 to 4 mark the modulators on every screen. They have no colour of their own, because the main colours stand for the tracks (OD-72). A badge is white, and yellow when its modulator is selected.

Section 3.7 of `docs/design/interface-code.md` lists what each knob does on the pages that exist. The LFO has no fade-in (OD-205).

On the page of the steps, the white keys select one of the 16 steps and do not play the instrument. The selected step is yellow, and the playing one is white.

#### 5.10.3. Assigning a Modulator

Section 3.12 describes the decided way: hold LFO, choose the modulator with ALGORITHM, and turn the knob of the parameter. These proposals complete it:

- Turning the knob sets the amount. Turning the amount back to 0 removes the connection.
- Turning the knob of a parameter that cannot be modulated does nothing. Such parameters are choices, on and off, and the macros (Section 3 of `docs/design/modulation.md`).
- LFO with EDIT opens the view of the four modulators (assumption, Section 5.17).

On the mixer, and on the overview without an armed track, knobs 1 to 4 belong to different tracks. Section 5.10.4 describes the overview with an armed track. Each knob assigns a modulator of its own track there, as OD-108 names no exception. The selected number stands for the modulator with this number in each track (proposal).

While LFO is held, each parameter shows its set value, its present position, and an arrow for each modulator that moves it, with the badge below. More than two modulators on one parameter do not fit yet.

The page with the connections of one modulator (OD-111) is a list, with the target and the amount of each. SELECT chooses a row, and knob 1 changes the amount. All modulators and macros of a track share at most 32 connections (OD-43), so the list has to scroll.

#### 5.10.4. Macros and Key Tracking

OD-233 decides that knobs 1 to 4 turn the macros of the armed track, and that key tracking is a choice when the user assigns. The rest of this section is a proposal, the look of the macros included. It is built except for what another instrument on the track does, because no screen can change the instrument yet.

The user assigns a macro as a modulator, on the same screens:

- While LFO is held, ALGORITHM goes through modulators 1 to 4, macros 1 to 4, and key tracking, in this order, and stops at both ends. Further choices, such as the level or a random value of a note, would follow at the end (question 5 in Section 11 of `docs/design/modulation.md`).
- The knob of a value sets the amount, and an amount of 0 removes the connection.
- A macro has a badge with its number, as a modulator has. The badge of a modulator is round, and that of a macro is square. Key tracking has a badge with a piano key. The shapes differ, so nobody needs a colour to tell them apart.
- Key tracking is a choice only for a synthesizer (Section 5 of `docs/design/modulation.md`). On the other tracks, ALGORITHM stops at macro 4. If key tracking is selected and the knob belongs to a drum track or a sampler, as on the mixer, the knob does nothing, and the selected track stays.
- A track has at most 32 connections. If the last turn found no room, the badges of the sources that use up the connections are red, as for the modulators, and a red sign over the curve reads "32/32" (proposal). Both stay until the next turn or press. The sign says what is full without the colour.
- LFO with EDIT opens the four modulators, as before. If a macro is selected, or key tracking on a synthesizer, it opens the list of what this source moves, because such a source has no page. HOME leads from there to the four modulators, and the modulator in the frame is then the selected source again. EDIT stays a press and LFO a hold, so the rule of OD-217 holds.

While a track is armed, the overview shows its macros:

- Four bars take the place of the strip of tetrapods, one above each knob. They show the value of each macro all the time, because the knobs no longer set the levels (rule 7 in Section 5.17).
- One detent changes a macro by 1%, from 0 to 100%.
- While a macro turns, and for 1 s after that, the bars give way to its badge, its value, and an icon for each value that it moves, with an arrow up or down for the sign of the amount. Up to four icons fit. With more values, three icons and the number of the others appear.
- A macro that moves nothing is free. Its place has only an outline and a plus, as an empty slot has, and its knob does nothing. It keeps its value, so a macro whose last connection is removed and made again stands where it was.
- LFO with one of knobs 1 to 4 does nothing there, because no source can move a macro. ALGORITHM and EDIT work while LFO is held. The levels of the tracks can be assigned on the mixer, or after the arming has ended.
- No button changes its function or its light. The knobs have no lights, so the bars are the sign that they now turn macros.

A turn of a macro makes the project unsaved, and the undo takes it back. The project stores the values and the connections (Section 3.5 of `docs/design/project-format.md`), but not which track is armed. Another instrument on the track is to remove the connections to the old one and to keep the values of the macros.

The strip is 21 rows high, and the badge, the value, and the icons of a turning macro fit into it, so they cover no clip. The project also drew a panel of about 60 rows that rises over the lower clips while a macro turns. It has larger icons and also shows the bar, but it hides clips for that time, so the project did not build it.

The overview has no screen of its own for the macros, because it shows them already. The fourth screen key is free.

### 5.11. Synthesizer and Drum Kit

The owner saw sketches of these screens and welcomed their direction (OD-138). These parts are decided:

- The first page of a hi-hat (Section 3.16).
- The button ENV for the envelope and the decay (OD-157).
- What Section 3.21 says about the pages of the synthesizer.
- The knobs and the white keys 9 to 16 on the first screen of the drum kit (OD-192).
- The choice of an engine, provisionally (Section 3.17).

The rest of this section is a proposal that the owner has not answered.

The tables use the names of the parameters in Section 7.2 of `docs/design/engine.md`. A knob that is "Free" has no function.

#### 5.11.1. Synthesizer

The first screen has four cards: the waves, the loudness, the filter, and the voices. They follow the order of the pages, so the loudness comes before the filter as in OD-176 (proposal). Knobs 1 to 4 change one main value of each card, in this order. Question 30 in Section 6 asks which values these are, and whether one picture of the whole sound is better.

EDIT opens the first page of the selected card. OCT+ and OCT- then turn through all 8 pages. That page 4 comes before page 5 is decided (OD-176), and so are the place of `Legato` beside the glide (OD-178) and the page of the sub oscillator (OD-179). The rest of the order is a proposal:

| Page | Card | Content | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Waves | The two waves | `Osc 1 shape` | `Osc 1 width` | `Osc 2 shape` | `Osc 2 width` |
| 2 | Waves | Both waves together | `Pitch` | `Interval` | `Mix` | Free |
| 3 | Waves | The sub oscillator | `Sub shape` | `Sub octave` | `Sub semi` | `Sub level` |
| 4 | Loudness | The envelope of the loudness, with its icon | `Attack` | `Decay` | `Sustain` | `Release` |
| 5 | Filter | The filter | `Filter`, which is its type | `Cutoff` | `Resonance` | `Key track` |
| 6 | Loudness | The output | `Level` | `Pan` | Free | Free |
| 7 | Voices | The notes and the voices of each | `Mode` | `Unison` | `Detune` | `Spread` |
| 8 | Voices | The glide | `Glide time` | `Glide curve` | `Glide when` | `Legato`, at present `Retrigger` |

The present code changes `Mix`, `Release`, `Cutoff`, and `Detune` with knobs 1 to 4 on the first screen. A value that has no effect at present is dim, such as `Detune` while `Unison` is 1. The value `Connected` of `Glide when` is too wide for its card in the small characters, so the card shows it in narrower ones.

- `Mode` and `Unison` are decided (OD-239). The left half of page 7 draws a line for each voice. The lines of one note begin together and drift apart, and the notes that can sound at once lie above each other. With `Poly`, a note symbol with a number says how many these are: 4, 2, 1, and 1 for a `Unison` from 1 to 4. The user thus sees why a chord gets thinner. The right half shows where the voices of one note stand between left and right. The card of the voices has the same lines without the number (proposal).
- The filter also has a choice of its slope (OD-208). Knob 1 of the page of the filter chooses the type and the slope together, as in "Low 6, Low 12, Low 24, Band...".
- The four values of the sub oscillator do not exist yet. Their names and details, and those of `Key track`, are proposals in Section 4.4 of `docs/design/engine.md`.
- The picture of the filter shows the cutoff that is set, which a note at C2 has. It does not move with `Key track`, because the notes of a chord have different cutoffs (proposal).
- While `Sub level` is 0, the other three values of page 3 have no effect and are dim (proposal).
- `Glide when` has the entries `Always` and `Connected`. With `Connected`, only connected notes glide.
- `Legato` depends on connected notes too. With `On`, the envelope of the loudness goes on through connected notes.
- The icon on page 4 could show a loudspeaker or a volume sign beside the envelope (proposal). No drawing exists yet.

To move the cutoff with an envelope, the user assigns a modulator to `Cutoff` on page 5 (Section 3.12) and sets its times on the page of the modulator (Section 5.10.2). Presets bring such a connection with them (OD-175).

#### 5.11.2. Change of the Engine

The present code works as follows, which is a proposal:

- The first turn of ALGORITHM only opens the picker, with the frame on the engine in use. An accidental turn therefore changes nothing. Each further turn moves the frame.
- An engine that does not exist is dim, and SEL does nothing on it (question 32 in Section 6).
- The picker still shows the four engines of OD-57. It has to change to the two of OD-224.

Two parts of OD-140 do not work with the present design, and a third is only proposed:

- Undo: A change of the engine is a change of a module. The present undo cannot take it back, and such a change can even empty the history (Section 6.3 of `docs/design/sequencer.md`). Undo first needs a way to keep the old module, its connections, and its lanes.
- Shared settings: Each engine is a module with a parameter table of its own, so the firmware has to copy these settings into the new module. Changing a module also removes the connections and lanes to its parameters (Section 8 of `docs/design/modulation.md`), including those to the shared settings.
- Presets: A preset holds the whole instrument, so it brings its engine with it. Section 8 of `docs/design/tetra.md` proposes the design, and the exact format is open.

#### 5.11.3. First Screen of the Drum Kit

The screen shows the 8 hits. Hits 1 to 8 are on the first 8 white keys (proposal). A press of the key or a turn of SELECT selects the hit, PRESETS chooses its type, and ALGORITHM its engine (OD-220, Section 5.11.5). The other 8 white keys do nothing and are dark (OD-192). By the project's reading, this also holds on the pages of a hit.

Knob 1 changes `Pitch`, which all hits share. Knobs 2 to 4 change `Pan`, `Choke`, and `Level` of the selected hit (OD-192), as on its last page (Section 5.11.4).

#### 5.11.4. Pages of a Hit

PRESETS on the first screen chooses the type of a hit, and ALGORITHM there and on the pages its engine. Together they are one entry of `Sample`. The pages depend on it. It can also be a recording, plain noise, or `Off`, which no control chooses yet.

| Kind of hit | Page | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- | --- |
| Kick | 1 | `Tone freq` | `Decay` | `Drive` | `Tone level` |
| Kick | 2 | `Sweep` | `Sweep time` | `Hold` | Free |
| Kick | 3 | `Clk tone` | `Clk decay` | `Clk noise` | `Clk level` |
| Snare | 1 | `Tone freq` | `Decay` | `Drive` | `Tone level` |
| Snare | 2 | `Sweep` | `Sweep time` | `Ratio` | `Balance` |
| Snare | 3 | `Nse tone` | `Nse decay` | Free | `Nse level` |
| Hi-hats | 1 (OD-139) | `Bite` | `Decay` | `Tone` | `Low cut` |
| Cymbal and cowbell | 1 | `Bite` | `Decay` | `Tone` | `Low cut` |
| Cymbal and cowbell | 2 | Free | `Tail decay` | `Main level` | `Tail level` |
| Clap | 1 | `Spacing` | `Bst decay` | `Tone` | `Low cut` |
| Clap | 2 | Free | `Tail decay` | `Bst level` | `Tail level` |
| FM | 1 | `Tone freq` | `Decay` | `Feedback` | `Tone level` |
| FM | 2 | `Sweep` | `Sweep time` | `FM ratio` | `FM index` |
| FM | 3 | `Nse tone` | `Nse decay` | Free | `Nse level` |
| Noise | 1 | `Nse tone` | `Nse decay` | Free | `Nse level` |
| Recording | 1 | `Smp pitch`, which is the brightness of noise | `Smp decay` | Free | `Smp level` |
| Every kind | Last | None. The card shows the type and the engine. | `Pan` | `Choke` | `Level` |

- "Kick" and "Snare" stand for all entries of these two kernels. The toms, the rim shots, and the claves therefore have these pages too.
- A hit with a recording also has an FM tone, so the first two pages of FM follow its first page.
- With `Sample` at `Off`, a hit has only the first two pages of FM and the last page.
- The tone of the engine Noise is at 0, and no page shows it.
- Playing another hit on a page keeps the number of the page. If the other hit has fewer pages, its last page shows. A hit with enough pages then shows the kept number again.
- Choking works in both directions, as Section 4.3 of `docs/design/engine.md` specifies. A closed hi-hat ends an open one, and an open one ends a closed one (question 62 in Section 6).

The hi-hats have no page for `Main level`. They have no tail, so it changes their loudness exactly as `Level` does. Choosing a hi-hat by hand sets `Main level` to its default of 0 dB (Section 4.3.2 of `docs/design/engine.md`), but a stored project can hold another value:

- The engine goes on applying the stored value, and opening the pages changes nothing.
- The first turn of `Level`, here or on the first screen, takes the value over. The interface adds it in decibels to `Level`, within the range of `Level`, and sets `Main level` to 0 dB. The loudness therefore does not jump, unless the sum lies below the range.
- If a connection or a lane moves `Main level`, `Level`, or `Sample` of the hit, `Main level` stays as it is, because taking it over could change the sound.

As long as the value is not taken over, no page shows it.

#### 5.11.5. Type and Engine of a Hit

The owner decided on the controls (OD-220):

| Screen | Control | Result |
| --- | --- | --- |
| First screen of a drum track | A key or SELECT | Selects the hit |
| First screen of a drum track | PRESETS | Chooses the type of the hit, such as kick, snare, or clap |
| First screen of a drum track | ALGORITHM | Chooses the engine of the hit, such as 808, 909, or FM |
| Pages of a hit | ALGORITHM | Chooses the engine of the hit |
| Pages of a hit | PRESETS | Nothing |

These details are proposals:

- If the type changes, the engine stays if it has a sound for the new type. Otherwise the hit gets the first engine in the table below that has one.
- ALGORITHM stops only at engines that have a sound for the type. If there is only one, it does nothing.
- The new sound starts with its default values. `Level`, `Pan`, and `Choke` stay.
- While the song is stopped, the hit plays once with each change. While it plays, the clip lets the user hear the change. OD-237 leaves this as it is (proposal).
- Undo takes back a whole turn in one step, with all values that the change replaced. A turn ends one second after its last click, or when the user uses another control.

The next table shows which engine has a sound for which type. The names of the types and their order are proposals:

- "Yes" means that the engine plays the sound today. For the 808 and the 909, the number counts the fitted presets in `vave_dsp::drums::presets`. The 27 presets are those of the 808 (17) and of the 909 (10).
- "Recording" means that the plan for the flash holds a recording (Section 7.2 of `docs/design/architecture.md`). No recording of a hit exists in the firmware yet.
- "No entry" means that the engine has the FM tone or the noise, but the kit has no entry for this type.
- A dash means that nothing exists or is planned.

| Type | 808 | 909 | FM | Noise |
| --- | --- | --- | --- | --- |
| Kick | Yes, 2 | Yes, 3 | Yes | - |
| Snare | Yes, 2 | Yes, 3 | Yes | Yes |
| Clap | Yes, 1 | Yes, 1 | - | Yes |
| Closed hi-hat | Yes, 1 | Recording | Yes | Yes |
| Open hi-hat | Yes, 1 | Recording | Yes | Yes |
| Tom | Yes, 3 | Yes, 2 | Yes | - |
| Conga | Fitted, 3, without an entry | - | No entry | - |
| Rim shot | Yes, 1 | Yes, 1 | Yes | - |
| Claves | Yes, 1 | - | Yes | - |
| Cowbell | Yes, 1 | - | Yes | - |
| Cymbal | Yes, 1 | Recording | Yes | Yes |
| Ride | - | Recording | No entry | - |
| Maracas | Recording | - | - | No entry |

The LinnDrum is not among the engines, because OD-226 drops it. Which types FM and noise suit is the project's guess, and so are their default values.

These are the gaps:

- Without recordings, the two hi-hats and the cymbal have no sound of the 909, and the ride and the maracas do not exist as types.
- The congas are fitted and have no entry of their own. They use the model of the 808 toms.
- The other fitted presets are variants, such as the short kick, the bright snare, and the high tom. The knobs reach them, and no control chooses them.

Section 3.8 of `docs/design/interface-code.md` describes what is built.

#### 5.11.6. Budget of the Unison Voices

This section applies only if the measurement of a voice leads to a cap for the wavetable engine (OD-224). For that case, the owner decided on these points:

- Unison is one shared budget of the synthesizer. Each of the two oscillators takes a part of it.
- The screen shows how much of the budget is used and how much is left.
- When the budget is full, turning a value up stops there, and no other value changes.

The number of notes that can sound at once draws on the same budget (proposal). The screen then shows the used part as notes x (unison of oscillator 1 + unison of oscillator 2). With 4 notes, a unison of 2 on oscillator 1, and 1 on oscillator 2, that is 4 x (2 + 1) = 12 (calculated).

The size of the budget and the form of the display are open until the measurement.

### 5.12. Tetra, Projects, and Presets

The content and the controls of the list of projects are decided (Section 3.5), and so are the two project actions with the question before a deletion (OD-242), the way to the seed with GLO (OD-157), and the ways to the presets (OD-211, Section 3.18). The rest is a proposal. The screens with a Tetra use the signs and sizes of Section 7 of `docs/design/tetra.md`, by which a preset is a head inside a round knob.

| Screen | Content |
| --- | --- |
| Dressing | Tetra, and the four wardrobe slots of the present page. Knobs 1 to 4 each turn through the items of one of them, and OCT- and OCT+ turn the 2 pages. |
| List of projects | The 4 projects as cards. Each shows the 16 clips in small, a row for each track, and the number of the project (OD-170). Section 7.8 of `docs/design/project-format.md` lists what an entry shows in each state. |
| Project actions | Two cards, to copy the selected project into the first empty place and to delete it. SELECT chooses one and SEL confirms it. Deleting asks for a confirmation first. Section 3.3 of `docs/design/interface-code.md` describes what was built. |
| Presets of an instrument | The factory presets with a grey, dressed Tetra (OD-152) and a grey ring, and the 4 user presets with a ring in the colour of the instrument and a white pointer |
| Saving a preset | Tetra with a random look, and three icons: dice for another random look, a hanger to dress it, and a tick to save |
| Break of a chop | The Tetra of the break above its waveform, while the user changes the break of a chop in the sampler (OD-69) |
| Seed | The Tetra of the seed on a white die. Dice draw a new seed. This Tetra cannot be dressed, because its look follows from the seed. |

Only presets can be dressed, so the screen for dressing opens only from the screen for saving a preset.

The list of presets shows only heads, without the extra. A random look always differs from the others there (Section 5.2 of `docs/design/tetra.md`), but a user who dresses Tetra can still make two presets that look alike.

The project reads OD-211 as follows: if a preset slot is free, SAVE jumps to the first free one. If none is free, the user chooses the one to overwrite, and a dialog asks for a confirmation.

That undo takes back a loaded preset is decided (OD-211), and it has to be built. The history takes single values of the instruments today, and no modules, connections, or other values of a patch (Section 6.3 of `docs/design/sequencer.md`). A new module can even empty the history (Section 5.11.2). These details are proposals:

- Turning PRESETS through several presets counts as one step. Undo then brings back the sound from before the first turn.
- The sound from before gets a place of its own outside the history. A `Patch` takes 944 bytes (Section 6 of `docs/design/modulation.md`), and a sampler also needs its chops. The patch would fit into the 4 KiB of the history, but at 12 bytes of old values for each entry it would take 79 of the 256 entries (calculated) and push out older steps.

### 5.13. Pages of the Sampler

OD-163, OD-164, and OD-169 decide which values these pages hold, and that the values belong to one chop. Section 3.3 says what else the sound page shows. The order of the knobs is a proposal on the sound page, and on the envelope page it follows OD-169:

| Page | Reached with | Knob 1 | Knob 2 | Knob 3 | Knob 4 |
| --- | --- | --- | --- | --- | --- |
| Sound | OCT+ from the grid (OD-163) | Speed | Pitch | Level | Pan |
| Stretch | OCT+ from the sound page (proposal) | Speed | Pitch | Cycle | Length |
| Choke | OCT+ from the stretch page (proposal) | | | Choke group | |
| Envelope | ENV (OD-157) | Shot mode or envelope | Fade-out | Attack | Release |

- All pages act on the highlighted chop. A white key highlights and plays another one (proposal).
- OCT- leads from the sound page back to the grid (proposal).
- The envelope page shows the waveform of the chop, shaped by the values in use (proposal). In shot mode, attack and release are dim. With an envelope, the fade-out is dim (OD-169).
- A turn on these pages does not start the chop, and a chop that sounds already follows it (OD-237).
- The stretch page has the values of the time-stretch (OD-229). The cycle and the length are dim if the speed does not use them. The cycle is also dim with `Free` while the length is 100%, the pitch is 0, and no modulator moves either, because a turn then changes nothing (Section 3.1 of `docs/design/interface-code.md`).
- The choke page holds one value, `Off` or 1 to 4. It has the knob and the sign of the choke group of a drum hit (Section 5.11.4). The other three knobs are free for a later direction and loop (proposal).
- All chops start in group 1 and end each other. A chop in another group or with `Off` sounds over the break (Section 4.2.10 of `docs/design/engine.md`).

Section 3.1 of `docs/design/interface-code.md` describes the code, and Section 4.2.9 of `docs/design/engine.md` the values.

### 5.14. Battery Indicator

The global values show the battery, and holding GLO and pressing EDIT opens them from every screen (OD-194, OD-218). The rest of this section is a proposal, apart from the statements that cite the owner.

The global values show the indicator in small, in the upper right corner. A page with a large battery is not planned any more, because the small one shows the same bars.

The list of projects also always shows the battery indicator, in small where the four cards meet. The overview shows it in the same place between the tracks, but only when the battery is low. Whether it always shows there is open (question 59 in Section 6). The other screens do not show it, because their shapes leave no free place that is common to all.

Section 3.5 of `docs/design/interface-code.md` describes the code.

The owner wants to follow other custom firmware here and not to measure first (OD-194). Section 8 of `docs/research/hardware.md` says what those projects do and cites them. The form is a proposal that uses their values:

- Three bars, from counts of 531, 561, and 591 on. A bar changes only when the count is 4 past its threshold.
- The median of the last three readings is smoothed first, so that single readings do not move the bars, however wrong they are.
- A low battery is shown at one bar, with the values of fm1-rust: after three readings below 557, and until three are at or above 565.
- One bar is orange. When the last bar goes, below 527, the indicator is empty and red.
- Before the first readings, the page shows a grey battery without bars, and the other two places show nothing.
- No percentage, because the count does not say how much charge is left.
- A bolt beside the bars while a USB host is connected.

The bolt shows a computer and not the charging, because the chip cannot see the charger. This has three consequences:

- With a plain charger, no bolt appears.
- The bolt also appears with a host whose 5 V is off, as during the tests of this project, although the unit then runs on its battery.
- While the unit charges, the count reads up to about 8 counts too high, so the indicator can show one bar too many.

The firmware refuses to save below a count that it gives to the interface, and this is the only limit for a save. `vave-firmware-store` uses 565, the limit of the gate for a flash, until a measurement gives another one (Section 5.6 of `docs/design/flash-storage.md`). Below it:

- No save, no copy, and no deletion starts, and SAVE is dark (Section 5.4). They work again after three readings from 565 on. A save that has already started goes on.
- If the open project has unsaved changes and the user opens another one, the question about them always appears, with the red card selected. SEL then discards the changes. SEL on the green card and SAVE are dark.
- Two bars still show at this limit, and no warning comes before it. The unit therefore stops saving earlier than the plan below wants it to.

A save must not be refused without a warning. The plan for a finished firmware is therefore that the falling count passes three limits in this order, each after three readings below it. Only the first one is built:

| Below | What happens |
| --- | --- |
| 557 | The warning of a low battery appears |
| 541 | If the project has unsaved changes, the unit asks once whether to save now. SAVE saves, which stops playback, and HOME closes the question. The music goes on until the user saves. |
| 527 | The limit for a save, in place of 565. No bar is left. |

- The limits 541 and 527 are this project's choice, and no measurement shows that a save is safe at 527. On the unit of fm1-base, the reading stopped falling below 522, so a limit under that count might never take effect.
- At the 5 counts per hour of Section 8 of `docs/research/hardware.md`, each step takes about 3 hours (calculated). That figure was measured between 597 and 578, so the time can be shorter at low counts.
- The limit of 565 for a flash comes from the rules for updates by an agent (Section 8.1 of `docs/design/device-access.md`). The limit for a save has the same value only until it is measured.

The project takes over only the numbers of other projects, as facts, and copies no code from them.

### 5.15. Breakwater

The strip and the large breakwater at the start are decided (OD-54), and so are the flow of the animation (OD-212, Section 3.23) and the look of the waves in the strip (OD-222). The rest of this section is a proposal, except where it cites a decision.

The strip on the overview, as it is built:

- The waves follow only the loudness of the sound, and spray rises on loud hits, by the principle of Section 3.19. The sound enters at the left edge and crosses the strip in 0.6 s.
- From a quarter of full scale on, the waves have a crest of white foam in place of a blue one, and a hit throws up spray if it is at least a quarter louder than the sound before it. The limit is the same for both, so white water always means a loud sound.
- The waves are highest when the loudest track reaches half of full scale, because a track of the demo seldom gets louder.
- Without sound, the water moves calmly and only every 160 ms.
- The eight tetrapods stand still. They are five fixed pictures of 28 x 17 pixels in seven greys, and four of the eight are mirrored.
- Each square of a track gives up 10 of its 114 rows for the strip, and each square of a clip gives up 5 of its 36.

The waves that show the spectrum are not built. The owner chose a sketch of them (OD-222), which works as follows. Its look is decided, and its values and its method are proposals.

| Part of the sound | In the water |
| --- | --- |
| Bass, below about 140 Hz | Large waves enter at the left edge and cross the strip in 1.2 s. A kick starts a new wave at once. If treble sounds with it, its crest carries foam. |
| Mids, about 350 Hz to 2.5 kHz | Ripples on the whole surface, which get higher with the mids |
| Treble, above about 6 kHz | Fine spray at random places and flecks of foam. A hit, such as that of a hi-hat, throws up more of it. |
| Mids and treble that rise together, as in a snare | Rings run away from a gap between the tetrapods, and thick drops fly up there |

The ripples are irregular, as the owner asked:

- The surface has turning points at random distances of 3 to 13 columns, each with a height of its own. The points drift slowly to the left, and each takes a new height after 1.2 s on average.
- A second line of finer ripples drifts to the right, so the pattern does not repeat.
- Patches of 18 to 52 columns between their turning points make the ripples calmer or rougher, from half to twice the usual height. They drift too. This is the moderate version.
- Each large wave has a slightly different length, height, and steepness.

The range follows the loudness, so that a quiet song and a loud one move the water alike:

- It follows the loudest moment of the last 2 s, for the three parts together. The balance between bass, mids, and treble therefore stays visible.
- It adapts to louder sound with a time constant of about 0.4 s, and to quieter sound with one of about 2.5 s.
- It gets more sensitive only while there were two hits within the last 2.4 s. A fading pad therefore does not turn into large waves.
- It moves by at most 24 dB in both directions.

The sketch has two known limits:

- A kick of the Amen probably shows as a snare, because the recording has mids and treble in it.
- After a loud song, a much quieter one needs about 6 s until its waves have their full height.

The cost is an estimate from counting operations, and nothing has been measured:

- The filters for the three parts need about 0.6% of one core.
- Each move of the water, every 40 ms, needs 50,000 to 80,000 cycles, against about 25,000 today.

The waves are built after the real breaks and the real sound engine are in the firmware.

The animation at the start:

- It lasts 6.7 s in both sketches of the flow of OD-212. The owner did not object to the length and did not answer the question about it (question 61 in Section 6). A press of any key or button ends it and also does what it does on the screen that follows.
- The sound and the keys work from the beginning.
- The earlier sketches show a calm and a lively variant, and the flow of OD-212 replaces both. The second sketch of this flow is the model for the animation, because the owner said that it "looks great" (OD-212).
- The firmware computes the scene for each picture. Only the breakwater with Tetra, about 4 KB, and the title, about 6 KB, are stored as pictures (calculated from the sketch, nothing measured).
- A test of the drawing speed comes first, in the emulator and then on the unit. It shows whether the scene can be computed fast enough.
- Tetra is part of the breakwater with its basic look (OD-196) and has the same size as the other tetrapods (OD-54). In the earlier sketches, each of them is 64 pixels wide. The drawing of Tetra is 64 x 69 pixels, so the whole figure fits, which needs at least 48 pixels (Section 7 of `docs/design/tetra.md`).

If the time for drawing is short, the water stops first, because the sound and the rest of the screen matter more. Section 3.4 of `docs/design/interface-code.md` says how the strip keeps this order.

These figures are calculated from the earlier sketches, for 25 pictures per second and a screen bus of 12 MHz. They do not hold for the flow of OD-212:

| Animation | Changed pixels for each picture, on average | Longest transfer of a picture |
| --- | --- | --- |
| Start, calm | 4,577 | 28.5 ms |
| Start, lively | 4,670 | 34.9 ms |
| Strip alone, during playback | 384 | 5.4 ms |

A picture may take 40 ms at this rate, so the longest transfer of the lively start leaves about 5 ms. The figures leave out the time for drawing.

A flash of lightning, the moving clouds, the brightening sky, and the fade to full light can change most of the picture at once. A full frame takes about 77 ms to send (Section 1), so at most about 13 such pictures fit into a second (calculated). The animation has to respect this limit.

The display of a test build reached only 0 to 2 pictures per second there during playback (measured by this project on 2026-12-27, Section 2.4 of `docs/research/hardware.md`). As long as this is so, the water has few steps there and moves in jumps.

The slowest step of drawing the overview with the strip stays below the proposed limit of 20% of a block on CPU0, also with the loudest hits. `just device-drawing-cost` checks this and prints the estimates (Section 3.2 of `docs/design/interface-code.md`).

The animation at the start does not depend on playback. It waits for the test of the drawing speed and for space in flash.

The pictures of the start take about 10 KB of flash (calculated from the sketch), without the code that computes the scene. Those of the strip take 1,222 bytes, because the rows that the water always covers are left out. Together, this is about 11 KB (calculated). They count towards the 640 KiB for code and tables in Section 7.2 of `docs/design/architecture.md`, which have 88 KiB free. The strip alone needs only 1.2 KiB for its pictures. With its pictures, its code, and its measurement, the image `vave-drawing-cost` grew by 4,940 bytes.

The sound of the animation is a wish (OD-216). The animation runs on the unit first, and then a measurement shows whether there is budget for sound. The project proposes:

- Rain, thunder, and the wave come from the noise generators that exist, without recordings.
- The level is moderate.
- When a key skips the animation, the sound fades out.
- A setting turns the sound off. Where the unit stores its settings is question 10 in Section 6.

### 5.16. Armed Track

Section 3.25 gives what the owner decided. The rest is proposed:

- All 27 keys play the armed track as on the first screen of its instrument. The first 8 white keys play the hits of the drum kit, the 16 white keys play the chops, and all keys play notes of a synthesizer. No key launches a clip or a scene, plays a fill, or opens a screen.
- A key also selects its hit or its chop on the armed track, as on the first screen.
- OCT- and OCT+ change the octave of an armed synthesizer. For drums and the sampler, they are dark.
- Clips that play go on, and PLAY/STOP works, so the user can play over a running song.
- SELECT moves only the highlight. Knobs 1 to 4 turn the macros of the armed track, also while another track is highlighted (OD-233, Section 5.10.4). The other buttons work as without an armed track, and EDIT, SEQ with EDIT, and ENV open the highlighted track. EDIT opens it also while a key is held, because a held note has no function for EDIT.
- A tap on HOME only ends the arming and opens nothing. The next one opens the list of projects. GLO with HOME does nothing there, because the overview shows already.
- The track stays armed while another screen is open, but its keys have their usual functions there. The screen keys do not work on the overview while a track is armed, so the way to the mixer is to end the arming first. There is one exception: if the user holds the screen key of the overview on the mixer and arms a track meanwhile, letting go of the key leads back to the mixer.
- A held note ends at once when the user arms a track, ends this, or opens another screen from the overview. A note that was held on another screen ends when the overview with an armed track opens.
- The project does not store the armed track, and the undo does not know it. No track is armed in a project that has just opened.

The icon of the armed track is dark on a white square with round corners, as the letters of an active mute or solo are on the mixer. The highlighted track has the yellow frame. The two marks differ in shape and place and in how bright they are, so they do not depend on seeing colours. The white square lies beside the level and covers no clip.

The light of REC is solid on the overview while no track is armed, and flashes with the beat while one is (OD-219). While the song is stopped, the beat comes from its tempo. HOME is solid while a track is armed. The lights of the keys show the keys that sound, as on the first screen of an instrument, and not the clips.

### 5.17. Rules and Map of the Controls

On 2026-12-29, the owner asked for rules by which a user can discover every function "through exploration and following the button illumination conventions", without a manual. They also asked for "a structured format that encodes the map", to which the rules can be "deterministically applied". On the same day they explained the rules (OD-217, OD-218):

> Keys will be allowed the dual hold/press function in appropriate contexts, buttons never

> Solid illumination should indicate a press function. Slow pulse illumination should indicate a hold function.
>
> When a button with a hold function is held, the other buttons or keys that can be pressed in combination with the held button should be illuminated solid.

The map is `docs/design/interface-map.toml`. For each screen and each state that changes the controls, it holds what each control does, what its light shows, where it leads, its source, and whether it is built. The head of the file describes its fields. `just check-interface-map` applies these rules:

| Rule | Status | Statement |
| --- | --- | --- |
| 1 | Decided (OD-217) | On a screen, a button has a function for a press or functions for a hold, never both. This includes a press while a key is held. A key may have both. The map marks each such group of keys as `dual` and gives the reason, and the check reports one without the mark. |
| 2 | Decided (OD-217) | The light of a button is solid for a press, pulses slowly for a hold, and is off if the button does nothing. A flash with the beat or a fast one also stands for a press. While a control is held, the buttons and keys that work with it are solid. The lights of the keys show what is there. |
| 3 | Decided as a principle | No function is hidden. That each step from the overview needs a visible sign, which is a light or something on the screen, is the project's reading. |
| 4 | Decided for buttons (OD-217) | A button that is held alone does nothing except light its partners. |
| 5 | Proposed, from OD-109 and OD-110 | HOME goes up one level everywhere. |
| 6 | Proposed, from OD-157 | The press of a button and the turn of a named knob mean the same everywhere. While another control is held, they can mean something else. |
| 7 | Proposed | The screen shows the value of every knob that does something. |
| 8 | Proposed | Every screen can be reached and left, looks like no other, and has a use. |
| 9 | Proposed | Whatever deletes or replaces something can be undone or asks first. |
| 10 | Proposed | Each function is at most 5 gestures away from the overview. A held control and its partner count as two, and a choice with a knob and another page do not count. |

A control with a press may show a preview of what the press opens until it is released (OD-217). The map calls this a preview, and it breaks no rule.

These keys are dual:

| Keys | A press | Held |
| --- | --- | --- |
| Clips on the overview | Launches or stops the clip, or selects an empty slot | With EDIT, opens the steps of the clip (OD-66) |
| Steps, and the piano keys in a melody | A tap adds or removes a note (OD-74, OD-76, OD-187). In a melody, a double tap splits it (OD-189). | With knobs 1 to 4, SELECT, or PRESETS, changes the note, and with EDIT opens its pages (OD-78, OD-188, OD-190) |
| Hits and chops on the first screen of a track | Plays and selects | With EDIT, opens the hit or the chop (OD-66). With ENV, opens its decay or its envelope (OD-157). |

A light cannot tell that a key can also be held, because it shows what is there. The proposed sign appears when the key goes down: the buttons that work with it are solid. Whether that is enough depends on the keys:

- Steps: It is enough for EDIT, which is dark before. The knobs have no lights, so the strip with the values of the note has to show SELECT with the length and PRESETS with its pages too. The double tap has no sign, so SEL on the pages of a note splits it as well.
- Clips: It is not enough by itself, because EDIT is solid before too. While the key of a clip is held, all other buttons therefore go off and do nothing (proposal, built).
- Hits and chops: It needs no further sign, because the press selects the hit or the chop, and EDIT and ENV open the selected one without the hold too.

In the same way, the screen has to mark the values whose knobs work while a button is held.

What the owner decided earlier collides with these rules in several places. The entries `known` of the map list each collision with the decisions that it touches and one proposed solution. The check passes with them, and it fails for a new violation and for an entry that no longer fits. The entries `exception` hold deviations from the proposed rules 5 and 6 that the project wants to keep, and none from a decided rule. With all solutions, only these exceptions remain. The solutions for SEQ, LFO, GLO with a clip, and HOME are in the map as its entries, and no longer known problems.

The solutions follow one pattern, which the interface has: GLO, SEQ, and LFO are held on every screen where they do something, and all other buttons are pressed. The table also names partners that are not built yet.

| Held | Partners |
| --- | --- |
| GLO | OCT- and OCT+ undo and redo, and EDIT opens the global values (OD-218). HOME leads straight to the overview, REC opens the settings of the recording, and on the overview the key of a clip opens the settings of the clip without a launch (proposals). |
| SEQ | EDIT opens the steps (assumption). On the overview, it is to open the scenes, and it opens the steps of the last clip until that screen exists. Knobs 1 to 4 are to open the curve of a value (OD-191), and OCT- and OCT+ to move the keys on screens with pages (proposal). |
| LFO | Knobs 1 to 4 assign, and ALGORITHM chooses the modulator (OD-108), or a macro or key tracking (OD-233). EDIT opens the four modulators (assumption), or what the chosen macro moves (proposal, Section 5.10.4). |

These points are assumptions of the project. The owner was asked about them on 2026-12-29 and did not answer:

- SEQ and LFO are only held, and EDIT opens their screens. LFO with EDIT opens the modulators.
- The keys of empty steps and empty slots stay dark, although a press does something there.

These rules complete the pattern (proposals, built):

- The button of the open screen is off, because HOME leaves it. In the step editors, SEQ is therefore off, and HOME and then EDIT lead from the steps to the track.
- The held button keeps its slow pulse.
- While a button is held, the keys that do not work with it are dark. They still play the instrument on a screen where they play it, and do nothing else.
- FX, ENV, and LFO work on the overview, on the screens of an instrument, and in the step editors. LFO also works on the mixer and with the insert effects.

`just interface-map-violations` prints each violation. `just interface-map DIRECTORY` writes the map as a Mermaid flowchart.

`just check-interface-controls` compares the map with the code. A program follows the way to each built screen, and the check compares its answers with the map: the lights of the 14 buttons at rest and while a control is held, where each control leads, and that a control without a function changes nothing, which it sees from the picture and the lights. The keys are also pressed while a button is held. The check does not see the sound, the lights of the keys, or whether a knob changes what the map says. The field `unseen` of the map names the one function that neither the picture nor the lights show. A function with a condition may be on or off, but its light has to agree. What the interface does until a planned function exists is marked `interim`.

### 5.18. Global Values

EDIT opens the global values of the project while GLO is held (OD-218). The rest is a proposal, and it is built:

| Knob | Value | Steps | Picture |
| --- | --- | --- | --- |
| 1 | Tempo | Whole beats per minute, from 20 to 300 | The number |
| 2 | Key | The 12 semitones | The name, and a yellow dot on the piano key |
| 3 | Mode | All modes of `vave-seq` | The name, bars as wide as its steps, and a dot on each of its notes in the octave |
| 4 | Seed | From 0 to 9999 | The number, and a die that changes with it |

- The undo takes back each value, and it does so on every other screen too.
- HOME leads back to the screen before.
- The bass and the pads play the key and the mode, and the drums and the breaks do not. In the chromatic mode, which each project starts with, a change of the key changes nothing that is heard.
- A turn of knob 4 is a new seed. A screen on which Tetra draws one (Section 5.12) would replace this knob.
- The settings of the device are to follow with OCT+, and do not exist.

### 5.19. Settings of a Recording

REC opens them while GLO is held, on every screen where REC begins a take (proposal, built). The picture is the bar of the count-in and the first bar of the take after it, as they will be:

| Knob | Value | Picture |
| --- | --- | --- |
| 1 | The notes stay as played, or snap to the steps | The notes lie beside the lines of the beats, or on them |
| 2 | The count-in, on or off | A dot on each beat before the take, or small marks |
| 3 | The clicks during the take, on or off | The same above the take |

A turn to the right switches a value on, and one to the left switches it off. The undo takes each change back, and HOME leads back to the screen before.

## 6. Open Questions

The owner answers these questions, unless one names another way.

1. Does holding SEQ and pressing OCT- or OCT+ also change the octave on the other screens with pages where the keys play the instrument, as Section 5.4 proposes? OD-186 and OD-201 answer this for the step editor of a melody.
2. Answered by OD-54 (Section 3.23). Question 61 asks about the animation at the start.
3. Which screens do the screen keys open besides the overview and the mixer? Section 5.6 proposes one more and leaves three free.
4. Do the black keys have their general functions in the grid of the sampler and on its four pages, as Section 5.6 proposes? OD-184 and OD-185 answer this for the step editors.
5. How many changes does the undo take back (OD-218)? Today `vave-seq` holds up to 256 entries in 4 KiB of RAM (Section 6.3 of `docs/design/sequencer.md`), and the oldest ones make room for new ones.
6. Which controls edit a scene? SEQ on the overview opens the scenes (OD-157), and Section 5.6 proposes how to start one.
7. Which modes of OD-34 remain once the levels are fixed, which performance effects are there, and do they get one of the six screens of Section 5.6? The first two parts are question 14 in Section 10 of `docs/design/architecture.md`. The owner has put off the performance effects.
8. Which unit do the values in the editor of a chop have, how large are the coarse and fine steps, and from which zoom on do the values have decimals? A trial on the unit can settle the steps and the zoom.
9. Answered by OD-119 (Section 3.8).
10. Where does the unit store its settings, such as the one of OD-59? They belong to no project and need a place in flash. A design for the storage answers this.
11. Does EDIT take back the launch of the held clip, as Section 5.4 proposes and the interface does? GLO is held first by the proposal of Section 5.17, so its key launches nothing. These cases are open for EDIT:
    - Does it take back the stop of a playing clip, as Section 5.4 proposes? If the bar begins before the button is pressed, the clip has already stopped.
    - On a stopped unit, the key starts playback at once. The interface stops it again when EDIT is pressed. Does this suit the owner?
    - If the clip was already waiting, pressing its key has taken the launch back. Does the button ask for it again?
12. What do EDIT alone and a tap on HOME do on the mixer and the other screens for performing? SELECT chooses a row on the mixer, which has no screen of its own to open. The mixer is on the same level as the overview, so one level up would be the list of projects.
13. Answered by OD-172 (Section 4.1).
14. Answered by OD-188 (Section 3.9).
15. May the firmware contain the font Rubik under the SIL Open Font License 1.1 (Section 5.9)?
16. How does the screen show more than two modulators on one parameter, and what does it show when a connection is refused, for example because all 32 are in use?
17. Do the white keys play the instrument on the screens of the effects and on the page of a modulator, as Section 5.10 proposes, or do they select the cards of the effects, as in the sketch?
18. Answered by OD-114 (Section 3.2).
19. Answered by OD-112 (Section 3.13).
20. Answered by OD-109 and OD-111. EDIT opens a card of the effects and the connections of a modulator.
21. Does LFO on the overview open the four modulators of the selected track (OD-206), and does the owner agree with the other details of this view (Section 5.10.2)? Which white keys, if any, open a modulator, now that OD-105 with its 16 keys no longer fits? If the view was opened inside a track, does a tap on HOME lead back to that track or to the overview?
22. Answered by OD-190 (Section 5.8). Question 57 asks about two values without a place.
23. No longer open. It asked about a card of the sends among the effects of a track, and that screen has none (Section 5.10.1). The effects of the sends open with FX in the mixer (OD-157).
24. How does the user select a clip on the overview, so that EDIT alone opens it (OD-109)? SELECT selects a track there (OD-73), so for now only holding the key of a clip and pressing EDIT opens a clip that has notes. An empty slot is selected by its key (OD-182), and SEQ opens it until the screen of the scenes exists. How does the user leave that selection, so that EDIT opens the track again?
25. Answered by OD-218: EDIT is no longer held for the undo, so it acts on every press.
26. Does the light of a clip's key also flash fast while the clip waits for its stop (Section 5.4)? OD-180 answers this for the launch.
27. Answered by OD-182 (Section 3.6).
28. Answered by OD-137 (Section 1).
29. When the key of a playing clip drops the waiting one (OD-181), does the playing clip go on without a new start, as Section 5.4 proposes, or does it start again at the bar? The words "queued for launch" allow both.
30. Does the first screen of a synthesizer show four cards or one picture of the whole sound (Section 5.11.1)? With the cards, which value of each card do knobs 1 to 4 change, and does the loudness come before the filter there too?
31. Answered by OD-175 (Section 3.21).
32. How does the choice of an engine work in detail (OD-140)? Open are the basic sound of each engine, and what happens to connections and lanes. OD-174 answers what the picker shows for the engines that do not exist yet.
33. Answered by OD-220: pressing the key of a hit also selects it.
34. Answered by OD-192 (Section 5.11.3).
35. Does the owner agree with the order of the 8 pages of the synthesizer and with the pages of the hits, apart from the parts that Sections 3.16 and 3.21 decide (Sections 5.11.1 and 5.11.4)?
36. Does the user have to confirm a new type or engine of a hit? At present, it takes effect at once, and the undo brings the old settings back (proposal, Section 3.8 of `docs/design/interface-code.md`).
37. How does the user swing the notes of a clip (OD-120)? They choose a grid size and an amount, and all notes of the clip move at once (Section 3.2 of `docs/design/sequencer.md`). The form of the screen and its place are open, and the owner wants to think about them later. The settings of a clip (OD-157) are one possible place.
38. Which controls choose an entry or an icon on the screens of Section 5.12, apart from the list of projects (OD-171)? That list and Section 4.1 use SELECT and SEL. In the global values, knob 4 turns the seed (Section 5.18). Is a screen of its own for the seed still needed, and how does the user get there?
39. How long does the screen with the break of a chop stay (Section 5.12)? By OD-69, the editor of a chop itself shows only the start, the end, and the waveform.
40. Answered by OD-163, OD-164, and OD-169 (Section 5.13).
41. Where does a tap on HOME lead from a screen that a button opens from several places, such as the settings of the project or the screen for saving a preset? It could lead back to the screen before, or to one fixed screen. Question 21 asks the same for the view of the four modulators.
42. What does the user hear while they set an automation value, and does the clip get a list of all its lanes? OD-191 answers the rest.
43. What happens to the clips, connections, and lanes of a track when the user chooses another instrument for it on the overview (OD-157)?
44. Do the lights still flicker when they are dimmed in every sweep, and how fast is the fast flash (Section 3.20)? A trial on the unit answers this. The slow pulse is settled (OD-166).
45. Answered by OD-162 (Section 3.9).
46. Answered by OD-165 (Section 3.3).
47. Answered by OD-160 (Section 3.9).
48. Answered by OD-159 (Section 3.9).
49. Answered by OD-187 (Section 3.9).
50. Answered by OD-178 (Section 3.21).
51. Answered by OD-179 (Section 3.21). Question 21 in Section 16 of `docs/design/engine.md` asks about its details.
52. Is it right that EDIT does nothing on an empty place in the list of projects, as in the present version? OD-242 answers which actions EDIT opens (Section 3.5).
53. Answered by OD-171 (Section 3.5).
54. Answered by OD-211 (Section 3.18). Question 64 asks about the readings of that decision.
55. Do the black keys in the step editors of drums and chops also play the hit or the chop that they choose? Does their order from the left suit the owner (Section 5.6)?
56. When one press cuts a longer note (OD-187), does a roll keep its speed and lose the later repeats, as Section 5.8 proposes, or keep its number of repeats and play faster, as after a split?
57. Does the owner agree that the condition of a note is on knob 3 of its second page, and that no control changes its fine offset (Section 5.8)?
58. What happens to the lanes of a clip that is copied to another track (OD-183)? The other track can have other inserts or another synthesizer engine, so a lane may have no parameter to move there. `vave-seq` has no edit that copies a clip.
59. Does the owner agree with the other places and the form of the battery indicator in Section 5.14 (OD-194)? Does the overview always show it, or only when the battery is low, as it does now? Do the step editors and the other screens need it, too? Is a bolt useful that shows a connected computer and not the charging? Do the question to save and the limit under which no save starts suit the owner?
60. Do the black keys play notes on the first screen, the pages, the effects, and the modulators of a synthesizer track, as Section 5.6 proposes? They then give up the screen keys, the scenes, and the fill there. OD-76 decides this only for the step editor of a melody.
61. May the animation at the start last 6.7 s, as in the sketches? Do the other details of Section 5.15 suit the owner, such as the proposed sounds? OD-212 decides the flow, the sun, and the title.
62. Does an open hi-hat also end a closed one, or does only a closed one end an open one (Section 5.11.4)?
63. How does the grid show that a note plays only in some passes, or does it show nothing more than it does now (OD-203)? Four dots on the note looked cluttered to the owner, who wants to come back to this later.
64. Are the readings of OD-211 right (Sections 3.18 and 5.12)? They are that SAVE saves the preset on the first screen of a track and on the pages of its instrument, and that it asks for a preset slot to overwrite only if none is free. Is SAVE lit there without unsaved changes of the project? Does one undo take back all presets that PRESETS has passed?
65. Do the proposed pages and knobs of the filter, the distortion, the EQ, the LFO, and random suit the owner (Sections 5.10.1 and 5.10.2)? Question 4 in Section 11 of `docs/design/modulation.md` asks about the values of the LFO and of random.
66. Answered by OD-208 (Section 5.11.1).
67. Do the details of the armed track suit the owner (Section 5.16)? Should the keys that play something be lit while nobody presses them? Should the user reach the mixer without ending the arming?
68. Are SEQ and LFO only held, with EDIT to open their screens, and do the keys of empty steps and slots stay dark? The project assumes both (Section 5.17). Does the owner accept the other solutions in `docs/design/interface-map.toml` and the proposed rules of Section 5.17? The solutions would change OD-104, OD-106, OD-110, OD-157, OD-185, and OD-186.
69. Do the types of a drum hit, their order, and the other proposals of Section 5.11.5 suit the owner? What does knob 1 on the last page of a hit do, now that it is free?
70. Do the details of the macros and of key tracking suit the owner (Section 5.10.4)? Is it right that the bars of the macros cover the strip of tetrapods while a track is armed, and that macros have no names? Should holding SEQ and turning a macro automate it in the playing clip?
71. Should one action give the present value of a knob to all chops of the track (Section 5.13)? The project recommends this, because a turn changes one chop only, which is hard to hear while the song plays. The action needs a control that has no other function on these pages (OD-217 to OD-219).
72. What should a turn of the cycle do on a chop that is not stretched (Section 5.13)? It could change the speed to `Stretch`, or the screen could say why the turn changes nothing. At present, the value moves and stays dim.
73. Should the waveform on the stretch page show the cycles? At present, the picture does not change with the speed or the cycle, apart from an envelope.

## 7. Security Considerations

The screens show data from stored projects, which are untrusted, such as the notes of a clip or the start of a chop, and later from stored presets, such as their looks. `vave-project` checks this data before use (Section 11 of `docs/design/architecture.md`), so the interface receives only checked values. The look is the exception, because any 32-bit value is valid. The code that draws it must bound each index (Section 11 of `docs/design/tetra.md`).

A tutorial in the browser would need reports from the firmware over USB (Section 6 of `docs/design/roadmap.md`), and any program on the connected computer could read them. This document does not cover that risk, because no such message is designed.

## 8. References

- [BSP-PANEL] fm1-rust, `fm1/src/panel.rs` and `fm1/src/panel/state.rs`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [RADIX] Radix, the palette `radix-ui/colors`, MIT, `https://github.com/radix-ui/colors`.
- [TOKYO] Tokyo Night for Neovim, Apache-2.0, <https://github.com/folke/tokyonight.nvim>.
