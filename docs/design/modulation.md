# Modulation

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-22 |
| Applies to | The planned portable crate `vave-mod`: parameters, modulators, connections, and automation curves |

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

Each module kind has one constant table of descriptors in flash (Section 8), so a parameter costs RAM only for its values. A name has at most 12 ASCII characters.

The field `access` is `Modulated` by default. It is `AutomatedOnly` for macros and for choices such as a filter type, which a modulator would switch many times per second, and `Fixed` for settings that rebuild state.

| Curve of the normalized value x | Value | Use |
| --- | --- | --- |
| `Linear` | min + (max - min) x | Pan, pitch offset in semitones |
| `Exponential` | min 2^(octaves x) | Frequency, rate |
| `Decibels` | 2^(d / 6.0206) with d = min + (max - min) x, and 0 at x = 0 | Gain |
| `Square` | max x^2 | Times that start at 0 |
| `Choices` | Entry floor(x n) of n names, at most the last | Types, note divisions |

With `Exponential`, a modulator moves a cutoff by the same musical interval at every base value. The crate needs a function for powers of two, which is added to `vave-dsp` with it.

## 4. Combining Values

Evaluation uses `f32` (PROP-7). Stored values are integers, which are smaller and have no NaN. `Norm` is a `u16` from 0 to 32,768 for 0 to 1, or 0.37 cents per step over 10 octaves, and `Amount` is an `i16` from -16,384 to 16,384 for -1 to 1.

At each control tick, `vave-mod` computes each active target in this order:

1. Start with the base value b.
2. Apply an active lane with its value v. The mode `Replace` gives v, and the mode `Add` gives b + 2v - 1.
3. For a voice, add the note value from -1 to 1, if the note has one for this parameter.
4. For each connection, in the order of the table, add amount x source, or amount x source x scaling source.
5. Limit the sum to the range from 0 to 1, then apply the curve.

Only step 5 limits, so one modulator can bring back a value that another has pushed out of the range. The fixed order gives the same rounding on every run. Per-note pan and the per-note engine parameter enter in step 3, while the per-note level is a gain factor of the voice outside the sum.

A connection runs per voice if its source and its target both do. A voice source may also drive a track target, such as an insert, because OD-14 allows any target. The target then follows the voice that started last and keeps its last value when that voice ends.

`vave-mod` computes sources for the end of the tick, and the engine moves audio-rate parameters there with a `Ramp` of `vave-dsp` over 32 frames (PROP-2). A new voice sets its ramps with a length of 0. `Choices` are not ramped.

## 5. Modulators

| Source in the first version | Scope and range | Parameters or meaning |
| --- | --- | --- |
| LFO | Slot, bipolar | Shape (sine, triangle, saw, square), rate or note division, phase, skew, fade-in |
| Envelope | Slot, unipolar | Attack, hold, decay, sustain, release, bend |
| Steps | Slot, bipolar | Up to 16 values, length, rate or note division, slew |
| Random | Slot, bipolar | Rate or note division, slew, repeat length |
| Macros 1 to 4 | Track, unipolar | Parameters of the channel |
| Note level, or velocity | Voice, unipolar | The per-note level |
| Key tracking | Voice, bipolar | (pitch - 60) / 60 in semitones after tuning, limited |
| Note random | Voice, bipolar | One value per note |

Only the first four take a slot, and the user sets the scope of each slot to track or voice. The envelope bends each stage with w(t) = t / (t + k (1 - t)), where k > 0 and k = 1 is a straight line. The amplitude envelope belongs to `vave-engine`, because it follows the frame offset of a note.

- A free modulator has a rate from 0.01 to 40 Hz. At 40 Hz, a cycle still has 34 control ticks.
- A synchronized modulator takes its phase from the song position, so it cannot drift. While the sequencer is stopped, it goes on at the current tempo.
- A slot restarts with each note, with the clip, or never. An envelope restarts from its current level.

Later versions can add these modulators of Bitwig Studio [BITWIG-MOD]: Envelope Follower, Audio Sidechain, Segments, Curves, ParSeq-8, the attack-hold-decay envelope on release, 4-Stage, Note Counter, Sample and Hold, Quantize, Math, and Expressions for key pressure. The first two are one tick late, because they need rendered audio. An LFO with a scaling source covers Vibrato, and Audio Rate is left out, because control ticks give only 1,379 values per second.

A modulator can modulate another one, as in Bitwig Studio [BITWIG-UMS]. Slots run in ascending order, and a slot can drive or scale a connection to a parameter of another slot only if that slot has a higher number. No loop can exist then, and one pass per tick is enough. Connecting or moving a slot against this rule returns an error.

Each random value is a 32-bit integer hash of the track's stored seed, the slot, the note count since the start of playback, and the index of the random step, so each start of playback gives the same values. A repeat length r replaces the index i by i mod r, which gives a looping pattern. The hash never changes after its first release, because a change would alter stored projects.

## 6. Counts and Cost

| Item per track | Count | Basis |
| --- | --- | --- |
| Slots | 8, of which 4 per voice | Ravel has 8, Skiff 4 (Section 2 of `docs/research/feasibility.md`) |
| Connections | 32, of which 16 per voice | 4 per slot |
| Parameters | 272 | Instrument 128 (16 for each of 8 drum hits), inserts 3 x 12, note effects 36, channel 8, slots 8 x 8 |
| Active lanes, voices | At most 8 each | Assumptions. The number of voices is question 4 in Section 10 of `docs/design/architecture.md`. |

| Memory per track | Arithmetic | Bytes |
| --- | --- | --- |
| Base values, values after the curve, map to targets | 272 x (2 + 4 + 1) | 1,904 |
| Values per voice | 16 x 8 x 4 | 512 |
| Slot settings, connections, lane state | 8 x 32 + 32 x 8 + 8 x 16 | 640 |
| Active targets with a copy of their curves | (32 + 8) x 16 | 640 |
| Modulator state | (4 x 8 + 8) x 20 | 800 |
| Source values: slots, macros, 5 note values | (4 x 8 + 8 + 4 + 5 x 8) x 4 | 336 |
| Total | 15% of the 32 KiB of a track | 4,832 |
| Ramps of the engine for the values per voice, not in the total | 16 x 8 x 12 | 1,536 |

The cycle figures are estimates and not measurements. An `f32` add or multiply takes about 2 cycles (Section 2 of `docs/research/hardware.md`). With loads and branches, this document assumes 100 cycles per modulator, 20 per connection, and 60 per target or lane. It also assumes 4 voices per synthesizer track.

| Work per tick | Arithmetic | Cycles |
| --- | --- | --- |
| One voice | 4 x 100 + 16 x 20 + 16 x 60 | 1,680 |
| One track without its voices, with 8 lanes and their targets | 4 x 100 + 16 x 20 + 16 x 60 + 8 x 2 x 60 | 2,640 |
| 4 tracks with 18 voices (8 drum, 2 break, 2 x 4 synthesizer) | 18 x 1,680 + 4 x 2,640 | 40,800 |

This full load takes 163,200 cycles per block, which is 18% of a block at 320 MHz and 22% of the budget of PROP-5.

The M4 benchmark must confirm the cost of each modulator type, a connection, and an exponential target on CPU1. It must also measure the slowest block at full load with all notes starting in one tick, with the code in RAM and in flash, because one cache miss takes about 413 cycles (calculated from 1.29 us in Section 4.2 of `docs/research/hardware.md`).

If the load does not fit, a tick of 64 frames comes first, which should halve the cost. Fewer voices come second and fewer slots last (OD-5).

## 7. Automation Curves

A lane has one interpolation (PROP-10), and a step may have no value. Between keyframe a and the next keyframe b, t runs from 0 to 1. Hold gives a, Linear gives a + (b - a) t, and Smooth gives a + (b - a) t^2 (3 - 2t), which never leaves the range between a and b. `Choices` allow only Hold.

A keyframe lies at the time at which its step plays, with swing, so a held value changes together with the note. At the end of the clip, a lane wraps around, so in a clip of L steps the segment after the last keyframe p leads to the first keyframe q and lasts L - p + q steps. The steps before q belong to that segment in the first pass too, so all passes sound the same. A lane with one keyframe is constant.

At a change of clip, the new lanes start at their own position. A parameter without a lane in the new clip returns to its base value, as all do when playback stops, and the ramp of one tick is the only transition. An edit of the base value under a `Replace` lane is stored and heard when the lane ends.

## 8. Interfaces

This interface does not exist yet. The signatures show its shape and may change with the code. No function allocates or panics, the crate forbids unsafe code, and each index is a newtype with a checked constructor.

```rust
pub struct Descriptor { number: u8, name: &'static str, unit: Unit, curve: Curve, default: Norm, scope: Scope, access: Access }
pub struct ModuleDescriptor { kind: ModuleKind, parameters: &'static [Descriptor] }
impl Patch {
    pub fn set_base(&mut self, parameter: ParameterIndex, value: Norm);
    pub fn set_slot(&mut self, slot: SlotIndex, modulator: Modulator) -> Result<(), SlotError>;
    pub fn connect(&mut self, connection: Connection) -> Result<ConnectionIndex, ConnectError>;
}
impl TrackModulation {
    pub fn apply(&mut self, change: &PatchChange);
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues);
    pub fn note_off(&mut self, voice: VoiceIndex);
    pub fn set_segment(&mut self, lane: LaneIndex, segment: Option<Segment>);
    pub fn tick(&mut self, transport: &Transport);
    pub fn track_value(&self, parameter: ParameterIndex) -> f32;
    pub fn voice_value(&self, parameter: ParameterIndex, voice: VoiceIndex) -> f32;
}
```

- `vave-seq` holds the lanes. It sends a `Segment` (both values, interpolation, phase, and increment, in 16 bytes) at each keyframe, and a `Transport` with the song position for each tick.
- `vave-engine` declares descriptors, chooses voices, calls `tick`, reads the values, and sets its ramps.
- `vave-project` stores identities, `Norm`, `Amount`, slots, connections, and seeds, and builds a `Patch` only through checked functions.
- The screen reads names, units, and values as text. CPU1 returns the effective values of up to 8 shown parameters per block.

CPU0 owns the `Patch`, and changing a module removes the connections to its parameters. CPU1 runs `TrackModulation` and receives changes as events in the job of a block (Section 6.1 of `docs/design/architecture.md`).

For note effects, which run on CPU0, CPU1 returns the modulated values with the finished block, so they are at least one block old. That is a proposed answer to question 11 in Section 10 of that document.

## 9. Host Tests

- Descriptor tables have unique numbers and valid names. Curves are monotonic, and their ends are exact to a relative error of 0.00001, or 0.02 cents.
- For random patches, the sum before the limit differs from an `f64` reference by at most 0.0001, and all values are finite and in range.
- `connect` accepts exactly the ascending pairs of slots, and no sequence of random edits creates a loop.
- A free LFO keeps its rate to 0.01% over one hour, and a synchronized one matches the song position.
- A lane meets each keyframe to 1/32,768. For random keyframes, it stays between its neighbours, and the end of a pass joins the next one.
- The same patch, seed, and events give the same bits in two runs and for any voice allocation. `vave-dsp-check` compares the host with target code.

## 10. Parts for Parallel Work

Part A comes first and holds the number types, indices, and descriptors. Four parts then run side by side:

- Part B: the curves, with the power of two in `vave-dsp`
- Part C: the modulators and the hash
- Part D: interpolation and `Segment`
- Part E: `Patch` with its connections

Part F joins them in `TrackModulation`, and part G adds the benchmark kernels.

## 11. Open Questions

1. Does a lane replace the base value by default, with `Add` as a choice per lane, as proposed here? Bitwig Studio offers absolute and relative automation [BITWIG-AUTO]. (Owner)
2. Are 8 slots, 32 connections, and 4 macros per track the right size to aim for? (Owner)
3. Are LFO, envelope, steps, and random the right first four, or is the envelope follower needed at once? (Owner)
4. Is a lane that keeps its last value until the clip ends needed beside the wrap-around? (Owner)
5. Is a ramp of 32 frames free of clicks for a level (listening test), and how many active lanes does a clip need (design of `vave-seq`)?

## 12. Security Considerations

The attacker supplies a crafted project. It must not cause a panic, a non-finite value, or unbounded work. The update path and the hardware are out of scope.

- `vave-project` checks lengths, versions, and checksums. The constructors of `vave-mod` check every value, index, identity, and the slot order, and an unknown identity is an error.
- The counts of Section 6 bound every loop. The sum in Section 4 has a fixed number of terms from -1 to 1, and the limit turns a NaN into 0.
- The crate has no unsafe code and no build script, and depends only on `vave-dsp`.

A valid project can still set extreme values. RT-9 of `docs/rust-coding-standards.md` and the limiter of the master chain cover this residual risk.

## 13. Operational Considerations

The crate has no Cargo features and supports the host and the device. A refused connection leaves the patch unchanged, and the screen shows the reason. A project with an unknown parameter is not loaded. Under overload, the engine drops voices.

## 14. References

- [BITWIG-AUTO] Bitwig Studio User Guide, "The Automation Editor Panel", read 2026-12-22, <https://www.bitwig.com/userguide/latest/the_automation_editor_panel>.
- [BITWIG-MOD] Bitwig Studio User Guide, "Modulators", read 2026-12-22, <https://www.bitwig.com/userguide/latest/modulator>.
- [BITWIG-UMS] Bitwig Studio User Guide, "The Unified Modulation System", read 2026-12-22, <https://www.bitwig.com/userguide/latest/the_unified_modulation_system>.
