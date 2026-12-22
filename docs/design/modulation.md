# Modulation

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-22 |
| Applies to | The portable crate `vave-mod`: parameters, modulators, connections, and automation curves |

## Abstract

Engines and effects declare their parameters in constant tables. The base value, the automation of a clip, the values of a note, and the modulators combine in one normalized range, and a curve then turns the result into hertz, decibels, or seconds. The document proposes 8 modulator slots and 32 connections per track. Their cost is an estimate that a benchmark has to confirm.

## 1. Introduction

The owner decided on a fixed number of modulator slots per track (OD-14), a value per step with configurable interpolation (OD-15), three values per note (OD-16), and sound design depth before tracks and voices (OD-5). Everything else here is a proposal. Section 3 of `docs/design/architecture.md` holds the decisions, and its Section 5 the proposals cited as PROP.

## 2. Terminology

Section 2 of `docs/design/architecture.md` defines block, control tick, modulator, and automation.

- module: An instrument engine, an insert, a note effect, a modulator, or the channel of a track. It declares parameters.
- normalized value: A parameter value from 0 to 1, before its curve is applied. The base value is the one that the user sets.
- slot: A place in a track that holds one modulator.
- source: What a connection reads: a slot, a macro, or a value of a note. It is unipolar (0 to 1) or bipolar (-1 to 1).
- connection: A source, a target parameter, an amount, and an optional second source that scales the amount.
- scope: Whether a value exists once per track or once per voice.
- lane: The automation of one parameter in one clip. A keyframe is a step of a lane that holds a value, and a segment lies between two keyframes.

## 3. Parameters

A project names a parameter by its place in the track (instrument, insert, note effect, channel, or slot), the kind of the module there, and its number in that kind. Loading turns this identity into an index into the table of the track, which exists only in RAM.

Kinds and numbers are never reused. Projects store normalized values, so a new range or curve would change how they sound. Such a change takes a new parameter number, and `vave-project` converts the old value.

Each module kind has one constant table of descriptors in flash (Section 8), so a parameter costs RAM only for its values. A name has at most 12 ASCII characters. The table of a channel starts with the macros. The scope of a modulator's parameters is that of its slot.

The field `access` is `Modulated` by default. It is `AutomatedOnly` for macros and for choices such as a filter type, which a modulator would switch many times per second, and `Fixed` for settings that rebuild state.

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
2. Apply an active lane with its value v. The mode `Replace` gives v, and the mode `Add` gives b + 2v - 1.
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

A connection runs per voice if its source and its target both do. A voice source may also drive a track target, such as an insert, because OD-14 allows any target. The target then follows the voice that started last and keeps its last value when that voice ends.

`vave-mod` computes sources for the end of the tick, and the engine moves audio-rate parameters there with a `Ramp` of `vave-dsp` over 32 frames (PROP-2). A new voice sets its ramps with a length of 0. `Choices` are not ramped.

## 5. Modulators

| Source in the first version | Scope and range | Parameters or meaning |
| --- | --- | --- |
| LFO | Slot, bipolar | Shape (sine, triangle, saw, square), rate or note division, phase, skew, fade-in, restart |
| Envelope | Slot, unipolar | Attack, hold, decay, sustain, release, bend |
| Steps | Slot, bipolar | Up to 16 values, length, rate or note division, slew, restart |
| Random | Slot, bipolar | Rate or note division, slew, repeat length, restart |
| Macros 1 to 4 | Track, unipolar | Parameters of the channel |
| Note level, or velocity | Voice, unipolar | The per-note level |
| Key tracking | Voice, bipolar | (pitch - 60) / 60 in semitones after tuning, limited |
| Note random | Voice, bipolar | One value per note |

Only the first four take a slot, and the user sets the scope of each slot to track or voice. The envelope bends each stage with w(t) = t / (t + k (1 - t)), where k > 0 and k = 1 is a straight line. The amplitude envelope belongs to `vave-engine`, because it follows the frame offset of a note.

- A free modulator has a rate from 0.01 to 40 Hz. At 40 Hz, a cycle still has 34 control ticks.
- A synchronized modulator takes its phase from the song position, so it cannot drift. While the sequencer is stopped, it goes on at the current tempo.
- An LFO, steps, and random restart with each note, with the clip, or never. A slot per voice that restarts with the clip or never gives every voice the phase of the track, so a new note joins the others.
- An envelope always starts with a note and is released with it, because its stages need both events. In a voice that still sounds, it starts from its current level, and otherwise from 0. An envelope of the track follows the voice that started last.
- The slew is the part of a step in which the value moves from the previous step to the new one, so it follows the rate.

Later versions can add these modulators of Bitwig Studio [BITWIG-MOD]: Envelope Follower, Audio Sidechain, Segments, Curves, ParSeq-8, the attack-hold-decay envelope on release, 4-Stage, Note Counter, Sample and Hold, Quantize, Math, and Expressions for key pressure. The first two are one tick late, because they need rendered audio. An LFO with a scaling source covers Vibrato, and Audio Rate is left out, because control ticks give only 1,379 values per second.

A modulator can modulate another one, as in Bitwig Studio [BITWIG-UMS]. Slots run in ascending order, and a slot can drive or scale a connection to a parameter of another slot only if that slot has a higher number. No loop can exist then, and one pass per tick is enough. A connection against this rule returns an error.

Each random value is a 32-bit integer hash of the track's stored seed, the slot, the note count since the start of playback, and the index of the random step, so each start of playback gives the same values. The note count is 0 for a slot that does not restart with each note, because its values would otherwise jump with every note. A free slot that never restarts goes on from its last step instead of repeating its values. A repeat length r replaces the index i by i mod r, which gives a looping pattern. The hash never changes after its first release, because a change would alter stored projects.

## 6. Counts and Cost

| Item per track | Count | Basis |
| --- | --- | --- |
| Slots | 8, of which 4 per voice | Ravel has 8, Skiff 4 (Section 2 of `docs/research/feasibility.md`) |
| Connections | 32, of which 16 per voice | 4 per slot |
| Parameters | 272 | Instrument 128 (16 for each of 8 drum hits), inserts 3 x 12, note effects 36, channel 8, slots 8 x 8 |
| Active targets | 43, of which 19 per voice | One for each connection, each lane, and each of the 3 note values. Per voice, the 16 connections and the 3 note values. |
| Active lanes, voices | At most 8 each | Assumptions. The number of voices is question 4 in Section 10 of `docs/design/architecture.md`. |

The module `counts` of `vave-mod` holds every count as a constant, so another decision of the owner changes one file.

The sizes in this table are those that the pinned compiler gives for the device:

| Memory per track | Arithmetic | Bytes |
| --- | --- | --- |
| Base values, values after the curve, map to targets | 272 x (2 + 4 + 1) | 1,904 |
| Values per voice | 19 x 8 x 4 | 608 |
| Step values, slots, connections with their order, lanes, segments | 8 x (32 + 2) + 32 x (8 + 1) + 8 x (4 + 16) | 720 |
| Active targets with a copy of their curves | 43 x 20 | 860 |
| Modulator state | (4 x 8 + 8) x 16 | 640 |
| Source values: slots, macros, note values | (4 x 8 + 8 + 4 + 6 x 8 + 3) x 4 | 380 |
| Modules, voices, times, and the seed | 24 + 8 x 16 + 60 | 212 |
| `TrackModulation` | 16% of the 32 KiB of a track | 5,324 |
| Ramps of the engine for the values per voice | 19 x 8 x 12 | 1,824 |
| Total | 22% of the 32 KiB of a track | 7,148 |

The ramps belong to `vave-engine` and are not part of `TrackModulation`, but they use the same 32 KiB. The table leaves out the ramps for the parameters of the inserts and the channel, because their number is known only with those effects.

The `Patch` of CPU0 takes 1,144 more bytes per track, in the memory of the open project. A `TrackModulation` belongs in a static. A function that creates one at run time also puts temporary copies of its parts on the stack, and these do not fit in a stack of 8 KiB, the size that `fm1` sets.

The cycle figures are estimates and not measurements. An `f32` add or multiply takes about 2 cycles (Section 2 of `docs/research/hardware.md`). With loads and branches, this document assumes 100 cycles per modulator, 20 per connection, 60 per target or lane, and 20 to move the common phase of a slot per voice. A target that differs between voices also has a value for the track, which the screen shows. It also assumes 4 voices per synthesizer track.

| Work per tick | Arithmetic | Cycles |
| --- | --- | --- |
| One voice | 4 x 100 + 16 x 20 + 19 x 60 | 1,860 |
| One track without its voices, with 8 lanes and all 43 targets | 4 x 100 + 4 x 20 + 16 x 20 + 43 x 60 + 8 x 60 | 3,860 |
| 4 tracks with 18 voices (8 drum, 2 break, 2 x 4 synthesizer) | 18 x 1,860 + 4 x 3,860 | 48,920 |

This full load takes 195,680 cycles per block, which is 21% of a block at 320 MHz and 26% of the budget of PROP-5.

The first tick after a change to modules, slots, connections, or lanes also sorts the targets. Its cost has no estimate yet.

The M4 benchmark must confirm the cost of each modulator type, a connection, an exponential target, and the sorting of the targets on CPU1. It must also measure the slowest block at full load with all notes starting in one tick, with the code in RAM and in flash, because one cache miss takes about 413 cycles (calculated from 1.29 us in Section 4.2 of `docs/research/hardware.md`).

If the load does not fit, a tick of 64 frames comes first, which should halve the cost. Fewer voices come second and fewer slots last (OD-5).

## 7. Automation Curves

A lane has one interpolation (PROP-10), and a step may have no value. Between keyframe a and the next keyframe b, t runs from 0 to 1. Hold gives a, Linear gives a + (b - a) t, and Smooth gives a + (b - a) t^2 (3 - 2t), which never leaves the range between a and b. `Choices` allow only Hold.

A keyframe lies at the time at which its step plays, with swing, so a held value changes together with the note. At the end of the clip, a lane wraps around, so in a clip of L steps the segment after the last keyframe p leads to the first keyframe q and lasts L - p + q steps. The steps before q belong to that segment in the first pass too, so all passes sound the same. A lane with one keyframe is constant. The function `Segment::in_clip` holds this rule, and no other code depends on it.

At a change of clip, the new lanes start at their own position. A parameter without a lane in the new clip returns to its base value, as all do when playback stops, and the ramp of one tick is the only transition. An edit of the base value under a `Replace` lane is stored and heard when the lane ends.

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
}
impl Patch {
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError>;
    pub fn parameter(&self, place: Place, number: u8) -> Option<ParameterIndex>;
}
impl TrackModulation {
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError>;
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues);
    pub fn note_off(&mut self, voice: VoiceIndex);
    pub fn end_voice(&mut self, voice: VoiceIndex);
    pub fn start_clip(&mut self);
    pub fn set_segment(&mut self, lane: LaneIndex, segment: Option<Segment>);
    pub fn tick(&mut self, position: SongPosition);
    pub fn track_value(&self, parameter: ParameterIndex) -> f32;
    pub fn voice_value(&self, parameter: ParameterIndex, voice: VoiceIndex) -> f32;
}
```

- `vave-seq` holds the lanes. It sends a `Segment` (both values, interpolation, phase, and increment, in 16 bytes) at each keyframe, and the song position for each tick, which goes on while the sequencer is stopped. It also reports each start of a clip.
- `vave-engine` declares descriptors, chooses voices, calls `tick`, reads the values, and sets its ramps. It ends a voice that has become silent, because only the engine knows when that is.
- `vave-project` stores identities, `Norm`, `Amount`, slots, connections, and seeds, and builds a `Patch` only through checked functions.
- The screen reads names, units, and values as text. CPU1 returns the effective values of up to 8 shown parameters per block.

CPU0 owns the `Patch`, and changing a module removes the connections and lanes to its parameters. Emptying a slot also removes the connections that read it. CPU1 runs `TrackModulation`, which holds a copy of the `Patch` and applies the same changes in the same order, so both reach the same state. CPU1 receives them as events in the job of a block (Section 6.1 of `docs/design/architecture.md`).

For note effects, which run on CPU0, CPU1 returns the modulated values with the finished block, so they are at least one block old. That is a proposed answer to question 11 in Section 10 of that document.

## 9. Host Tests

- Descriptor tables have unique numbers and valid names. Curves are monotonic, and their ends are exact to a relative error of 0.00001, or 0.02 cents.
- For random patches, the sum before the limit differs from an `f64` reference by at most 0.0001, and all values are finite and in range. A NaN or an infinity at any input of the sum gives a value from 0 to 1.
- `connect` accepts exactly the ascending pairs of slots, and no sequence of random edits creates a loop.
- A free LFO keeps its rate to 0.01%. The test runs for 100,000 ticks, about 73 s, because the step per tick is constant and a longer run has the same relative error. A synchronized one matches the song position.
- A lane meets each keyframe to 1/32,768. For random keyframes, it stays between its neighbours, and the end of a pass joins the next one.
- The same patch, seed, and events give the same bits in two runs and for any voice allocation in which each note takes an idle voice. `vave-dsp-check` compares the host with target code.

## 10. Modules of the Crate

| Modules | Content |
| --- | --- |
| `counts`, `number`, `place`, `descriptor` | Counts, number types, indices, the places of a track, and descriptors |
| `curve`, `sum` | The curves, and the sum with its limit |
| `cycles`, `hash`, `modulator` | Phases, random values, and the four modulators |
| `segment` | Interpolation and keyframes |
| `patch` | The `Patch`, its changes, and the rules for connections |
| `targets`, `voice`, `track` | The sorted targets, the voices, and `TrackModulation` |

`cycles` and `hash` multiply 32-bit words only, because of the fault of 64-bit multiplies (Section 9 of `docs/design/device-toolchain.md`).

## 11. Open Questions

1. Does a lane replace the base value by default, with `Add` as a choice per lane, as proposed here? Bitwig Studio offers absolute and relative automation [BITWIG-AUTO]. (Owner)
2. Are 8 slots, 32 connections, and 4 macros per track the right size to aim for? (Owner)
3. Are LFO, envelope, steps, and random the right first four, or is the envelope follower needed at once? (Owner)
4. Is a lane that keeps its last value until the clip ends needed beside the wrap-around? (Owner)
5. Is a ramp of 32 frames free of clicks for a level (listening test), and how many active lanes does a clip need (design of `vave-seq`)?
6. Does the per-note level suit every engine as a term of the sum, or does an engine apply it as a gain factor and leave it unmarked (design of `vave-engine`)?

## 12. Security Considerations

The attacker supplies a crafted project. It must not cause a panic, a non-finite value, or unbounded work. The update path and the hardware are out of scope.

- `vave-project` checks lengths, versions, and checksums. The constructors of `vave-mod` check every value, index, identity, and the slot order, and an unknown identity is an error.
- The counts of Section 6 bound every loop. The sum in Section 4 has at most 34 terms after the base value, each from -1 to 1, and the limit turns a NaN into 0.
- The crate has no unsafe code and no build script, and depends only on `vave-dsp`.

A valid project can still set extreme values. RT-9 of `docs/rust-coding-standards.md` and the limiter of the master chain cover this residual risk.

## 13. Operational Considerations

The crate has no Cargo features and supports the host and the device. A refused connection leaves the patch unchanged, and the screen shows the reason. A project with an unknown parameter is not loaded. Under overload, the engine drops voices.

## 14. References

- [BITWIG-AUTO] Bitwig Studio User Guide, "The Automation Editor Panel", read 2026-12-22, <https://www.bitwig.com/userguide/latest/the_automation_editor_panel>.
- [BITWIG-MOD] Bitwig Studio User Guide, "Modulators", read 2026-12-22, <https://www.bitwig.com/userguide/latest/modulator>.
- [BITWIG-UMS] Bitwig Studio User Guide, "The Unified Modulation System", read 2026-12-22, <https://www.bitwig.com/userguide/latest/the_unified_modulation_system>.
