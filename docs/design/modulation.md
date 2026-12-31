# Modulation

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-31 |
| Applies to | The portable crate `vave-mod`: parameters, modulators, connections, and automation curves |

## Abstract

Engines and effects declare their parameters in constant tables. The base value, the automation of a clip, the values of a note, and the modulators combine in one normalized range, and a curve then turns the result into hertz, decibels, or seconds. A track has 4 modulator slots, 32 connections, and 4 macros. Their cost is a count of instructions in the emulator with an estimate of the cycles, and a benchmark has to measure it.

## 1. Introduction

The owner decided on a fixed number of modulator slots per track (OD-14), a value per step with configurable interpolation (OD-15), three values per note (OD-16), and sound design depth before tracks and voices (OD-5). These decisions also shape the design:

- The value of a step replaces the base value (OD-42).
- A track has 4 modulators (OD-55), 32 connections, and 4 macros (OD-43).
- LFO, envelope, steps, and random come first. The envelope follower comes later, and it has to accept the signal of another track (OD-44).
- Each lane has a phantom step at the end of the clip (OD-41, Section 7).
- A project has one seed for all random values, which is frozen by default (OD-40).
- The LFO has no fade-in (OD-205), and the random modulator offers a jumpy and a smooth kind (OD-210).
- Each modulator runs once for its track (OD-230).
- Knobs 1 to 4 turn the macros of the armed track, and the user can assign key tracking without a modulator slot (OD-233).

Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines block, control tick, modulator, and automation.

- module: An instrument engine, an insert, a note effect, a modulator, or the channel of a track. It declares parameters.
- normalized value: A parameter value from 0 to 1, before its curve is applied. The base value is the one that the user sets.
- slot: A place in a track that holds one modulator.
- source: What a connection reads: a slot, a macro, or a value of a note. It is unipolar (0 to 1) or bipolar (-1 to 1).
- connection: A source, a target parameter, an amount, and an optional second source that scales the amount.
- scope: Whether a value exists once per track or once per voice. A modulator always belongs to the track (OD-230).
- lane: The automation of one parameter in one clip. A keyframe is a step of a lane that holds a value, and a segment lies between two keyframes.
- phantom step: The end of a lane, which has a setting and is never played (Section 7).

## 3. Parameters

A project names a parameter by its place in the track (instrument, insert, note effect, channel, or slot), the kind of the module there, and its number in that kind. Loading turns this identity into an index into the table of the track, which exists only in RAM.

Kinds and numbers are never reused. Projects store normalized values, so a new range or curve would change how they sound. Such a change takes a new parameter number, and `vave-project` converts the old value.

Each module kind has one constant table of descriptors in flash (Section 8), so a parameter costs RAM only for its values. A name has at most 12 ASCII characters. Names are for the tests and the programs on a computer. The firmware does not hold them, because the screens show icons, and `Descriptor::name` does not exist in a build for the device. The table of a channel starts with the macros. The parameters of a modulator exist once per track.

The field `access` is `Modulated` by default. It is `AutomatedOnly` for macros and for choices such as a filter type, which a modulator would switch many times per second, and `Fixed` for settings that rebuild state.

A parameter that joins a module after projects with the module exist gets the mark `added_later`. A save then leaves its default out, so an older firmware still opens the project (Section 8 of `docs/design/project-format.md`).

| Curve of the normalized value x | Value | Use |
| --- | --- | --- |
| `Linear` | min + (max - min) x | Pan, pitch offset in semitones |
| `Exponential` | min 2^(octaves x) | Frequency, rate |
| `Decibels` | 2^(d / 6.0206) with d = min + (max - min) x, and 0 at x = 0 | Gain |
| `Square` | max x^2 | Times that start at 0 |
| `Choices` | Entry floor(x n) of n names, at most the last | Types, note divisions |

With `Exponential`, a modulator moves a cutoff by the same musical interval at every base value. The function `exp2` of `vave-dsp` computes the powers of two for this curve and for `Decibels`.

## 4. Combining Values

Evaluation uses `f32` (PROP-7). Stored values are integers, which are smaller and have no NaN. `Norm` is a `u16` from 0 to 32,768 for 0 to 1, or 0.37 cents per step over 10 octaves, and `Amount` is an `i16` from -16,384 to 16,384 for -1 to 1.

At each control tick, `vave-mod` computes each active target in this order:

1. Start with the base value b.
2. If a lane is active, take its value v in place of b.
3. For each connection that runs once per track, in the order of the table, add amount x source, or amount x source x scaling source.
4. For a voice, add the note value, if the note has one for this parameter. Then add the connections that run per voice, in the order of the table.
5. Limit the sum to the range from 0 to 1, then apply the curve.

Only step 5 limits, so one modulator can bring back a value that another has pushed out of the range. The fixed order gives the same rounding on every run. All voices share the result of step 3, so a connection that no voice changes is computed once.

The limit in step 5 gives 0 for a NaN. It compares the sum with 0 and 1, because `f32::clamp` returns a NaN for a NaN. The stored types cannot hold a NaN, but the pitch of a note is an `f32`. Key tracking therefore counts a NaN as 0.

The three note values of OD-16 enter in step 4 without a connection. An instrument marks at most one parameter for each of them in its descriptor table. A value that it does not mark stays out of the sum.

| Note value | Term |
| --- | --- |
| Level, from 0 to 1 | level - 1, so a full level leaves the parameter as it is, and a level of 0 brings it to 0 |
| Pan, from -1 to 1 | pan |
| Engine parameter, from -1 to 1 | The value |

A drum kit marks one parameter for all hits, because an entry for each of 8 hits would multiply the targets. Its engine applies the value to the hit that the voice plays.

A connection runs per voice if one of its sources is a value of the note and its target exists per voice. A modulator that is scaled by such a value therefore also moves each voice on its own. A voice source may also drive a track target, such as an insert, because OD-14 allows any target. The target then follows the voice that started last and keeps its last value when that voice ends.

`vave-mod` computes sources for the end of the tick, and the engine moves audio-rate parameters there with a `Ramp` of `vave-dsp` over one control tick (PROP-2). A new voice sets its ramps with a length of 0. `Choices` are not ramped.

## 5. Modulators

| Source in the first version | Scope and range | Parameters or meaning |
| --- | --- | --- |
| LFO | Slot, bipolar or unipolar | Shape (sine, triangle, saw, square), rate or note division, phase, skew, restart, polarity |
| Envelope | Slot, unipolar or bipolar | Attack, hold, decay, sustain, release, bend, polarity |
| Steps | Slot, bipolar or unipolar | Up to 16 values, length, rate or note division, slew, restart, polarity |
| Random | Slot, bipolar or unipolar | Rate or note division, smoothness, range, step, restart, polarity, repeat length |
| Macros 1 to 4 | Track, unipolar | Parameters of the channel |
| Note level, or velocity | Voice, unipolar | The per-note level |
| Key tracking | Voice, bipolar | (pitch - 60) / 60 in semitones after tuning, limited |
| Note random | Voice, bipolar | One value per note |

Only the first four take a slot. Each of them runs once for the track, and nobody can choose one for each voice (OD-230). All voices therefore get the same output of a modulator, and a new note moves the older ones along. The note level, key tracking, and the random value of a note take no slot. They stay sources of each voice, with their connections per voice. The interface makes no other modulator, and a stored project cannot hold one (Section 5.5 of `docs/design/project-format.md`). Earlier versions of `vave-mod` could also run a slot per voice. Section 6 gives what the removal saved.

The interface offers the macros and key tracking beside the four modulators (Section 5.10.4 of `docs/design/interface.md`). That the user assigns a macro in this way is a proposal:

- A macro is a source of the track. Its connections run once per track, and one macro can move several values, each with an amount of its own.
- Key tracking is a source of the note. For a target that exists per voice, each note of a chord gives its own value, and the connection counts towards the 16 per voice (Section 6). For a target of the track, such as an insert, the note that started last gives the value (Section 4).
- Both use the 32 connections of the track. A connection with a second source, which scales the amount, stays possible in the crate, and no screen offers it.
- Key tracking needs a pitch. The note of a drum kit or a sampler names its hit or its chop, and the pitch that the user gives such a note is its instrument value. The source reads the number of the hit or the chop there, which has no musical meaning. The interface therefore offers key tracking only for a synthesizer (proposal, question 6 in Section 11).

The envelope bends each stage with w(t) = t / (t + k (1 - t)), where k > 0 and k = 1 is a straight line. The amplitude envelope belongs to `vave-engine`, because it follows the frame offset of a note.

- A free modulator has a rate from 0.01 to 40 Hz. At 40 Hz, a cycle still has 34 control ticks.
- A synchronized modulator takes its phase from the song position, so it cannot drift. It also goes on while playback is stopped.
- An LFO, steps, and random restart with each note, with the clip, or never.
- An envelope always starts with a note and is released at the end of one, because its stages need both events. Each new note on the track starts it again from its current level, so its output does not jump (proposal).
- The release begins when the last held note ends (proposal). A note counts as held until its end or until its voice is silent. The rejected alternative was to follow the voice that started last. The end of a short note would then release the envelope while an older note is still held.
- The slew is the part of a step in which the value moves from the previous step to the new one, so it follows the rate.

An envelope follower, which follows the loudness of a signal, comes in a later version. Its input can be another track, for sidechaining (OD-44). It is at least one tick late, because it needs rendered audio, and one block late if it follows its own track after the inserts, and a follower of another track also depends on the order in which the tracks are rendered.

Later versions can also add these modulators of Bitwig Studio [BITWIG-MOD]: Segments, Curves, ParSeq-8, the attack-hold-decay envelope on release, 4-Stage, Note Counter, Sample and Hold, Quantize, Math, and Expressions for key pressure. An LFO with a scaling source covers Vibrato, and Audio Rate is left out, because control ticks give only 1,379 values per second.

The modulators have these parameters. Projects store the place of a value in its range or list, so after the first release a range can never change (Section 3), and a list can only get new entries at its end. All of them are proposals, and questions 3 and 4 in Section 11 ask the owner about them.

| Parameter | Range or list | Default |
| --- | --- | --- |
| Rate | `Exponential`, 0.01 to 40 Hz | 1 Hz |
| Division | Free, 1/32, 1/16T, 1/16, 1/8T, 1/8, 1/4T, 1/4, 1/2T, 1/2, 1/1, 2/1, 4/1. T is a triplet, and Free uses the rate. | Free |
| Restart | Note, Clip, Never | Note |
| Polarity | Bipolar from -1 to 1, or Unipolar from 0 to 1 | Unipolar for the envelope, Bipolar for the others |
| Shape of the LFO | Sine, Triangle, Saw, Square | Sine |
| Phase of the LFO | 0 to 100% of a cycle | 0% |
| Skew of the LFO | 1 to 99% of a cycle for the first half of the wave | 50% |
| Attack, hold | `Square`, 0 to 10 s | 10 ms, 0 s |
| Decay, release | `Square`, 0 to 10 s | 0.4 s |
| Sustain | 0 to 100% | 50% |
| Bend | `Exponential`, k from 1/16 to 16 | 1 |
| Length of the steps | 1 to 16 | 16 |
| Repeat length of random | Off, 1 to 16 | Off |
| Slew of the steps, smoothness of random | 0 to 100% of a step | 0% |
| Range of random | 0 to 100% of the way from the centre to the end | 100% |
| Step of random | 1 to 100% of the range | 100% |

The two tables above describe the present code. The LFO has no fade-in (OD-205). After a review of the modulators of Bitwig Studio [BITWIG-MOD], the project proposed these parameters for the LFO and for random:

| Modulator | Parameters |
| --- | --- |
| LFO | Shape, rate, phase, skew, restart, polarity |
| Random | Rate, smoothness, range, step, restart, polarity, repeat length |

The rate includes the note division, which is a parameter of its own. With it, random fills all 8 places of a slot, and the LFO takes 7.

Polarity is the switch between unipolar and bipolar (OD-107), which every kind has. It moves the same shape: a unipolar output is (x + r) / 2 for a bipolar output x, where r is the `Range` of a random modulator, and 1 for the other kinds. These details are proposals:

- A bipolar envelope rests at -1, so without a note it holds its values the whole amount below the set ones. The set value lies in the middle of the rise.
- A step keeps its stored value when the polarity changes. A step at 0 is therefore the middle of a unipolar pattern, and the lowest step is 0. The rejected alternative was to cut off the steps below 0, which would lose the lower half of a pattern.
- In the envelope and the steps, the parameter carries the mark `added_later`. Its default leaves a project without it as it is (rule 6 in Section 3.4 of `docs/design/project-format.md`).

The owner wants two kinds of random modulator to choose from (OD-210). By the project's reading, they differ as follows:

- Jumpy: Each random value is drawn anew.
- Smooth: The value varies smoothly, because each random value is a change from the one before.

Three parameters cover both kinds without a separate choice:

- Smoothness: The part of a step in which the value moves to the new one. At 0, it jumps.
- Range: The largest distance of a value from the centre, which limits the magnitude. With a unipolar random modulator, it is the largest value.
- Step: The largest change from one random value to the next, as a share of the whole range. A small step gives the smooth kind, and the full step draws each value anew.

With a limited step, a value still depends on nothing but its index and the hash described below, so it is the same after a jump of the song position:

1. The span is the smallest power of two that makes at least 100% with the step, up to 128 for a step of 1%.
2. Each index that is a multiple of the span has a random value of its own. With the full step, the span is 1, so this holds for every index.
3. The index in the middle between two known ones gets a random value among those that are near enough to both. This is repeated for one half until the wanted index is reached, which takes at most 7 rounds.
4. With a repeat length, the pattern starts and ends at the same random value, so its end also joins its start.

The modulator keeps the values of its present step, so only the first tick of a step computes them. A new step size or repeat length therefore counts from the next random value on, and a new range at once.

A modulator can modulate another one, as in Bitwig Studio [BITWIG-UMS]. Slots run in ascending order, and a slot can drive or scale a connection to a parameter of another slot only if that slot has a higher number. No loop can exist then, and one pass per tick is enough. A connection against this rule returns an error.

Each random value is a 32-bit integer hash of the project's stored seed, the number of the track, the slot, the count of the note, and the index of the random step. While the seed is frozen, each start of playback therefore gives the same values (OD-40), and the tracks and slots differ from each other. `vave-mod` does not choose the seed. It receives the seed with the number of the track.

- `vave-seq` gives each note its count. For a note of a clip, it makes the count from the clip, the pass, the step, the pitch, and the number of the repeat, so live notes never change the random values of a clip. Live notes have a counter of their own.
- The count of the note is 0 for a slot that does not restart with each note, because its values would otherwise jump with every note.
- Each start of playback starts a random modulator from its first value, unless it restarts with a note. A free one that never restarts would otherwise go on from its last step and play other values after each start. `BlockOutput::starts_song` names the tick for this (Section 3.5 of `docs/design/sequencer.md`), which comes after a count-in. A take and its playback therefore get the same values. A new seed alone changes the values but not the place in their order. The phase of a free LFO goes on, because it is not random.
- A repeat length r replaces the index i by i mod r, which gives a looping pattern.

The function `hash` is public, because `vave-seq` uses it for its own repeatable values. It never changes after its first release, because a change would alter stored projects.

While playback is stopped, synchronized modulators get a free-running position, which starts from the song position and goes on at the current tempo. A stop is therefore no jump. A start, a continuation, or any other change of the position is one.

A jump takes no time. These rules keep the phases of synchronized modulators defined:

- A jump keeps the phase of the modulators that restart with a note, and a note that starts at the jump starts them at 0.
- The start of a clip carries the position of its first step. After a jump into the middle of a clip, a modulator that restarts with the clip has the phase that it would have if the clip had played from there. A free one starts its cycle at the jump.
- A new pass of a clip is not a start, so a modulator that restarts with the clip goes on.
- A modulator that never restarts follows the song position and jumps with it.

## 6. Counts and Cost

| Item per track | Count | Basis |
| --- | --- | --- |
| Slots | 4 | OD-55. Each of them runs once per track (OD-230). |
| Connections | 32, of which 16 per voice | OD-43. The part per voice is a proposal. |
| Parameters | 252 | Instrument 128 (16 for each of 8 drum hits), inserts 3 x 16, note effects 36, channel 8, slots 4 x 8 |
| Active targets | 35, of which 19 per voice | One for each connection and each of the 3 note values. Per voice, the 16 connections and the 3 note values. A parameter that only a lane moves is no target. |
| Active lanes | At most 8 | Assumption |
| Voices | At most 4 | A drum track uses 4 (OD-50) and a sampler track 2 (OD-234), because a chop that fades out reads no parameters. A synthesizer uses at most 4 by the proposal in Section 4.4 of `docs/design/engine.md`. Question 4 in Section 10 of `docs/design/architecture.md` asks the owner about it. |

The module `counts` of `vave-mod` holds every count as a constant. The length of a control tick is the constant `TICK_FRAMES` of `vave-dsp`, because the ramps of that crate also last one tick. Another number of macros or steps also needs their names in the tables of the channel and of the modulators, and the build fails until they match.

The sizes in this table are those that the pinned compiler gives for the device:

| Memory per track | Arithmetic | Bytes |
| --- | --- | --- |
| Base values, values after the curve, map to targets | 252 x (2 + 4 + 1) | 1,764 |
| Values per voice | 19 x 4 x 4 | 304 |
| Step values, slots, connections, lanes, segments | 4 x (32 + 1) + 32 x 8 + 8 x (4 + 16) | 548 |
| Active targets with their curves, starts, and first connections, the sources of each, targets per voice, other connections, prepared lanes | 35 x 32 + 35 x 2 + 19 x 32 + 32 x 8 + 8 x 20 | 2,214 |
| Prepared slots with the state of each modulator | 4 x 76 | 304 |
| Source values of the track, source and note values of 4 voices | 16 x 4 + 19 x 4 x 4 | 368 |
| Modules, the start of the last note, lists of targets, places of the voices, times, the seed, and what has changed | 40 + 82 | 122 |
| `TrackModulation` | 17% of the 32 KiB of a track | 5,624 |
| Ramps of the engine for the values per voice | 19 x 4 x 12 | 912 |
| Total | 20% of the 32 KiB of a track | 6,536 |

The ramps belong to `vave-engine` and are not part of `TrackModulation`, but they use the same 32 KiB. The table leaves out the ramps for the parameters of the inserts and the channel, because their number is known only with those effects.

The `Patch` of CPU0 takes 964 more bytes per track, in the memory of the open project. A `TrackModulation` belongs in a static. A function that creates one at run time also puts temporary copies of its parts on the stack, and a single copy already exceeds the largest frame that Section 11.1 of `docs/design/engine.md` allows.

The figures below are counted instructions and not measured cycles. They come from the image `vave-dsp-check` with the sound engine at `opt-level = 3`, as in the firmware (2026-12-30), which `just device-cost` runs in the emulator of `docs/design/device-toolchain.md` one instruction at a time.

Each figure is a quarter of the slowest block, which has 4 ticks. The differences between the kernels with different numbers of an item give its count.

When the patch changes, the next tick prepares the targets and connections, so an ordinary tick looks up nothing. A change of lanes prepares only the lanes, because a scene can change them on all tracks at once. A target that differs between voices also has a value for the track, which the screen shows.

The voices that sound have the first places in every table. A tick therefore chooses a connection or a curve once for all voices and not once for each.

A tick leaves out work whose inputs have not changed:

- The settings of a modulator, such as its step per tick, are computed again only after one of its parameters has moved.
- A target is computed again only after one of its sources, its base value, or its lane has a new value. A target per voice is also computed again after a note has started, and after what moves it for the whole track has changed. An envelope that holds its sustain and a step that lasts several ticks therefore cost nothing further on. A target that an LFO moves is computed in each tick, unless the output stays the same, as that of a square LFO does between its edges.
- Without a lane, the tick skips the lanes.
- The macros are read again only after one of them has moved.

This saves nothing in a tick in which all of these inputs move.

| Item, per tick | Instructions, once per track | Instructions, per voice |
| --- | --- | --- |
| Connection without a scaling source | 14 | None |
| Connection that key tracking scales | None | 13 |
| Target with the curve `Linear`, computed again | 34 | 19 |
| Target with the curve `Exponential`, computed again | 70 | 56 |
| `Smooth` lane to a parameter that only it moves | 73 | None |
| Track without any of these | 115 | None |

The figures per voice are averages over 4 voices. `just device-cost` prints what a modulator of each kind takes, in the kernels `mod-lfo-track`, `mod-envelope-track`, `mod-steps-track`, and `mod-random-track`, whose parameters do not move. Each kernel fills all 4 slots with one kind, so what it has above the kernel `mod-empty` is 4 modulators in the 4 ticks of a block.

A full track uses all 4 slots with one of each modulator, all 32 connections, of which 16 run per voice, 35 targets, and 8 `Smooth` lanes to other parameters, with four curves in turn:

| Work | Instructions |
| --- | --- |
| Full track without voices, per tick | 1,419 |
| Each voice of it, per tick, as an average over 4 voices | 502 |
| 4 full tracks with 13 voices (2 x 4 drum, 1 break, 4 synthesizer), as in the full load, per tick | 12,764 |
| The same for the 4 ticks of a block | 51,055 |
| First tick of a full track with 4 voices after a change to modules, slots, or connections | 18,899 |
| `load` of a full patch and the start of 4 notes, with the first tick after them | 28,159 |
| New clip with 8 other lanes and segments on one track, in addition to the tick | 4,541 |

A track with fewer than 4 voices takes more than 502 instructions for each of them, because the voices share the start of each loop (inferred). In the full load it is 545 (calculated).

Until 2026-12-30, `vave-mod` could also run a modulator for each voice, and the kernels of the benchmark did so. Nothing that a user can set used it (OD-230), so it was removed. A setting of a modulator could then also be a target per voice. The removal took this away too, because no voice has settings of its own. The kernels now play modulators of the track, and key tracking scales the connections that have to run per voice. The estimates before and after differ by this change alone:

| What | Before | After | Difference |
| --- | --- | --- | --- |
| `TrackModulation` | 6,080 bytes | 5,540 bytes | -540, or -2,160 for 4 tracks |
| Modulation of the full load, 4 tracks with 13 voices | 132,573 cycles | 106,097 cycles | -20.0% |

Section 5.6 of `docs/design/benchmark.md` gives the figures of the songs before and after. Before the removal, a trial changed only the songs to modulators of the track. By this trial, the removal itself saves about 14,500 cycles of `song-busy` and 28,300 of `song-slowest` (calculated).

Room for more voices would cost memory and almost no time. A trial with room for 8 took the same time as one with room for 4 in a track on which 4 sound, because a silent voice costs nothing.

An instruction takes 2.1 cycles on average, because calls, branches, and loads are expensive. The calibrated estimate, whose error and limits are in Section 5.5 of `docs/design/benchmark.md`, gives 106,000 cycles per block for the full load. That is 11% of a block at 320 MHz and 14% of the budget of PROP-5. Cache misses add to it.

In a trial that left out no work, the same load with one more voice and with modulators for each voice took 227,000 to 262,000 cycles at `"s"` and 184,000 to 213,000 at 3 by the low and the high value. Nobody has repeated it with modulators of the track. These figures are the ones to plan with until then, because connections and lanes may move the parameters of every slot.

The M4 benchmark must measure the cost of each modulator type, a connection, an exponential target, and the first tick after a change on CPU1. It must also measure the slowest block at full load with all notes starting in one tick, with the code in RAM and in flash, because one cache miss takes about 413 cycles (calculated from 1.29 us in Section 4.2 of `docs/research/hardware.md`).

The estimate says that the load does not fit. If a measurement on the unit confirms it, a tick of 64 frames comes first (OD-51), which should halve the cost. One drum track instead of two comes second (OD-52), fewer voices come third, and fewer slots last (OD-5).

## 7. Automation Curves

A lane has one interpolation (PROP-10), and a step may have no value. Between keyframe a and the next keyframe b, t runs from 0 to 1. Hold gives a, Linear gives a + (b - a) t, and Smooth gives a + (b - a) t^2 (3 - 2t), which never leaves the range between a and b. `Choices` allow only Hold.

A keyframe lies at the start of its step, so a held value changes together with a note without micro-timing. `vave-seq` sends a segment in the tick that contains its first keyframe, before the events of that tick. The phase of the segment belongs to the end of the tick, so that tick already gives the new value, and a note that starts in it hears it.

Each lane has one phantom step at the end of the clip (OD-41), which is never played. The user chooses what it does. In a clip of L steps, p is the last keyframe and q the first:

| Phantom step | From p to the end of the clip | From the start of the next pass to q |
| --- | --- | --- |
| Wrap (default) | The first L - p steps of a segment from p to q, which lasts L - p + q steps | The rest of that segment |
| Hold | The value of p | The value of q |
| Own value | A segment from p to the own value, which ends exactly at the end of the clip | The value of q |

With Hold and an own value, the lane jumps at the end of the clip. The tick that contains the end already gives the value of the next pass, and the ramp of one tick is the only transition.

The steps before q in the first pass play as in every other pass, so all passes sound the same. A lane with one keyframe is constant, unless the phantom step has an own value.

`vave-seq` builds the segments, because the tempo moves the times of its keyframes. It uses `Segment::new`, which takes any two values and any phase, and so expresses all three phantom steps. The function `Segment::in_clip` covers only Wrap in a clip whose steps have equal lengths.

A segment knows the tempo only as its increment. After a change of tempo, `vave-seq` therefore sends each active segment again, with the same two keyframes, the phase at the end of the tick, and the new increment. The value then goes on without a step and reaches the second keyframe on time.

A `Linear` segment may instead start again from the present value, but a `Smooth` one would change its shape.

At a change of clip, the new lanes start at their own position. A parameter without a lane in the new clip returns to its base value, as all do when playback stops. The ramp of one tick is the only transition, except for the level and the pan of the channel, which take 128 frames (Section 8.2 of `docs/design/engine.md`). An edit of the base value under a lane is stored and heard when the lane ends.

## 8. Interfaces

No function allocates or panics, the crate forbids unsafe code, and each index is a newtype with a checked constructor. The API documentation describes every item. These are the main ones:

```rust
impl Descriptor {
    pub const fn new(number: u8, name: &'static str, unit: Unit, curve: Curve, default: Norm) -> Self;
    pub const fn per_voice(self) -> Self;
    pub const fn with_note_value(self, value: NoteValue) -> Self;
    pub const fn with_access(self, access: Access) -> Self;
}
impl ModuleDescriptor {
    pub const fn new(kind: ModuleKind, parameters: &'static [Descriptor]) -> Result<Self, DescriptorError>;
    pub const fn declare(kind: ModuleKind, parameters: &'static [Descriptor]) -> Self;
}
impl Patch {
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError>;
    pub fn parameter(&self, place: Place, number: u8) -> Option<ParameterIndex>;
    pub fn parameters(&self, place: Place) -> impl Iterator<Item = (&'static Descriptor, ParameterIndex)> + use<>;
}
impl TrackModulation {
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError>;
    pub fn load(&mut self, patch: &Patch);
    pub fn prepare(&mut self);
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues);
    pub fn note_off(&mut self, voice: VoiceIndex);
    pub fn end_voice(&mut self, voice: VoiceIndex);
    pub fn set_position(&mut self, position: SongPosition);
    pub fn start_song(&mut self);
    pub fn start_clip(&mut self, origin: SongPosition);
    pub fn set_segment(&mut self, lane: LaneIndex, segment: Option<Segment>);
    pub fn tick(&mut self, position: SongPosition);
    pub fn track_value(&self, parameter: ParameterIndex) -> f32;
    pub fn track_values<const COUNT: usize>(&self, first: ParameterIndex) -> Option<&[f32; COUNT]>;
    pub fn modulation(&self, parameter: ParameterIndex) -> f32;
    pub fn voice_value(&self, parameter: ParameterIndex, voice: VoiceIndex) -> f32;
    pub fn voice_row(&self, parameter: ParameterIndex) -> Option<VoiceRow<'_'>>;
    pub fn next_choice(&self, parameter: ParameterIndex) -> Option<u8>;
    pub fn modulator_position(&self, index: SlotIndex) -> Option<ModulatorPosition>;
}
impl ModulatorCurve {
    pub fn output(&self, position: ModulatorPosition) -> f32;
}
pub fn hash(seed: u32, words: &[u32]) -> u32;
```

- `vave-seq` holds the lanes. It sends a `Segment` (both values, interpolation, phase, and increment, in 16 bytes) at each keyframe, and the song position for each tick, which goes on while playback is stopped (Section 5).
- It reports each start of a clip with the position of its first step, and it announces each jump with `set_position` before the events of the tick. Start, Continue, and the first position of a new track are jumps too.
- `declare` is for constants and statics, where an invalid table is a compile error. `vave-engine` declares descriptors that way, chooses voices, calls `tick`, reads the values, and sets its ramps. It ends a voice that has become silent, because only the engine knows when that is.
- `vave-project` stores identities, `Norm`, `Amount`, slots, connections, and the seed, and builds a `Patch` only through checked functions.
- The screen reads units and values as text, and the names of the entries of a list. CPU1 returns the effective values of the shown parameters in each block, of which there are at most `SHOWN_PARAMETERS`. A parameter that differs between voices has the value of the voice that started last, while it sounds. The track also returns the position of each modulator, and `ModulatorCurve` gives the output there with the functions of the sound, for the picture of its curve. The position of an envelope carries its level from 0 to 1, to which `ModulatorCurve` applies the polarity, because a stage that starts on the way does not follow the picture, which rises from 0.

CPU0 owns the `Patch`, and changing a module removes the connections and lanes to its parameters. Emptying a slot also removes the connections that read it. CPU1 runs `TrackModulation`, which holds a copy of the `Patch` and applies the same changes in the same order, so both reach the same state. CPU1 receives them as events in the job of a block (Section 6.1 of `docs/design/architecture.md`).

`load` replaces the whole copy, for a new project or another sound. The track then goes on as a new one that got the same patch through single changes. Only the song position and the start of the clip stay, because the clip plays on. The segments are gone, so the firmware also calls `Sequencer::resend_lanes`, as Section 10 of `docs/design/sequencer.md` describes.

The first tick after a `load` lists the targets anew and connects the lanes. `prepare` does this ahead of the tick and changes no later value, so a track can spread the work of a load over two blocks (Section 9 of `docs/design/engine.md`).

Note effects run on CPU0, which knows their base values and lanes. CPU1 therefore returns only the sum of their modulation (`modulation`) with the finished block, and `vave-seq` combines it with its own values. This sum is at least one block old. That is a proposed answer to question 11 in Section 10 of `docs/design/architecture.md`.

## 9. Host Tests

- Descriptor tables have unique numbers and valid names. Curves are monotonic, and their ends are exact to a relative error of 0.00001, or 0.02 cents.
- For random patches, the sum before the limit differs from an `f64` reference by at most 0.0001, and all values are finite and in range. A NaN or an infinity at any input of the sum gives a value from 0 to 1.
- `connect` accepts exactly the ascending pairs of slots, and no sequence of random edits creates a loop.
- A free LFO keeps its rate to 0.01%. The test runs for 100,000 ticks, about 73 s, because the step per tick is constant and a longer run has the same relative error. A synchronized one matches the song position.
- A lane meets each keyframe to 1/32,768. For random keyframes, it stays between its neighbours, and the end of a pass joins the next one.
- A keyframe inside a tick takes effect in that tick. A change of tempo in the middle of a segment gives no step, and the segment ends on time.
- A lane can wrap around, hold its last value, or reach a value of its own at the end of the clip, also with keyframes inside ticks.
- After `load`, a track that has played gives the same bits as a new one with the same patch, position, and start of the clip, with and without a call of `prepare`.
- A value is the limited sum of the base value and `modulation`.
- An envelope of the track moves all voices alike. New notes start it again without a jump, and it is released with the last held note, in whatever order the notes end.
- Notes and clips that start at a jump, and modulators that run during one, have the phases that Section 5 states.
- Random values with a limited step stay within it, also from the end of a pattern to its start, and are the same after a jump.
- The same patch, seed, and events give the same bits in two runs and for any voice allocation in which each note takes an idle voice. `vave-dsp-check` compares the host with target code.

## 10. Modules of the Crate

| Modules | Content |
| --- | --- |
| `counts`, `number`, `place`, `descriptor` | Counts, number types, indices, the places of a track, and descriptors |
| `curve`, `sum` | The curves, and the sum with its limit |
| `cycles`, `hash`, `modulator` | Phases, random values, and the four modulators with their tables and settings |
| `segment` | Interpolation and keyframes |
| `patch` | The `Patch`, its changes, and the rules for connections |
| `source`, `targets`, `voice`, `track` | The values of all sources, the prepared targets and connections, the voices, and `TrackModulation` |

`cycles` and `hash` multiply 32-bit words only, because of the fault of 64-bit multiplies (Section 9 of `docs/design/device-toolchain.md`).

## 11. Open Questions

1. Is a ramp of 32 frames free of clicks for a level (listening test), and how many active lanes does a clip need (design of `vave-seq`)?
2. Does the per-note level suit every engine as a term of the sum, or does an engine apply it as a gain factor and leave it unmarked? Section 4.5 of `docs/design/engine.md` proposes that every instrument applies it as a gain factor and leaves it unmarked.
3. Do the ranges, lists, and defaults of the modulators in Section 5 suit the owner? After the first release, ranges are fixed, and lists can only grow at the end. (Owner)
4. Do the parameters that Section 5 proposes for the LFO (OD-205) and for random (OD-210) suit the owner, and is a separate choice between the jumpy and the smooth kind needed? (Owner)
5. Do the note level and the random value of a note become choices beside key tracking? Both exist as sources in this crate and in the stored project, so only the interface would change. (Owner)
6. Is key tracking also to work for chops and drum hits, with the pitch that the user gives their notes? The source would then read another value on these tracks. (Owner)

## 12. Security Considerations

The attacker supplies a crafted project. It must not cause a panic, a non-finite value, or unbounded work. The update path and the hardware are out of scope.

- `vave-project` checks lengths, versions, and checksums. The constructors of `vave-mod` check every value, index, identity, and the slot order, and an unknown identity is an error.
- The counts of Section 6 bound every loop. The sum in Section 4 has at most 33 terms after the base value or the lane, each from -1 to 1, and the limit turns a NaN into 0.
- The crate has no unsafe code and no build script, and depends only on `vave-dsp`.

A valid project can still set extreme values. RT-9 of `docs/rust-coding-standards.md` and the limiter of the master chain cover this residual risk.

## 13. Operational Considerations

The crate has no Cargo features and supports the host and the device. A refused connection leaves the patch unchanged, and the screen shows the reason. A project with an unknown parameter is not loaded. Under overload, the engine drops voices.

## 14. References

- [BITWIG-MOD] Bitwig Studio User Guide, "Modulators", read 2026-12-22 and 2026-12-29, <https://www.bitwig.com/userguide/latest/modulator>.
- [BITWIG-UMS] Bitwig Studio User Guide, "The Unified Modulation System", read 2026-12-22, <https://www.bitwig.com/userguide/latest/the_unified_modulation_system>.
