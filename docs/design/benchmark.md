# Benchmark

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-31 |
| Applies to | Milestone M4: the first DSP code of `vave-dsp`, the benchmark image, and the decisions that its results settle |

## Abstract

The benchmark measures what the sound engine costs on both cores of the unit. Its kernels are the first reusable DSP code of the firmware, from an oscillator to a reverb. A silent image times them and sends the results over USB, so an agent collects them without a person. This document specifies the kernels with their tests, the image, the report, and the rule that turns each result into a decision.

## 1. Introduction

Everything here is a proposal, except where it cites an owner decision. Section 4 of `docs/design/roadmap.md` asks the questions. OD and PROP numbers refer to `docs/design/architecture.md`, SAFE numbers to `docs/design/device-access.md`, and RT and HW numbers to `docs/rust-coding-standards.md`. The firmware sets 320 MHz at start-up (`docs/design/clock-and-status.md`). `docs/design/flash-gate.md` describes the flash gate and the host tool `vave-unit`, which this design extends. The benchmark never writes flash. A smaller program that needs no flash write times single instructions and a few kernels earlier, in RAM and at the clock of the ROM (`docs/design/ram-timing.md`).

## 2. Terminology

- block (128 frames), control tick, insert: As in Section 2 of `docs/design/architecture.md`.
- kernel: A DSP component that the benchmark times. The functions of `vave-kernels`, which `docs/design/device-toolchain.md` also calls kernels, run these components.
- case: One kernel or load with one setting, core, cache state, and activity of the other core.
- timer tick: One count of TIMER4, which runs at 24 MHz. At 320 MHz it is 13.33 CPU cycles (calculated).

## 3. Kernels

### 3.1. Common Rules

- Audio and parameters are `f32` (PROP-7), because the chip adds and multiplies `f32` in about 2 cycles and divides in 3 to 4, and no CPU SIMD is documented (Section 2 of `docs/research/hardware.md`). Phases are `u32`, the decoder uses 32-bit integers, and delay memory holds 16-bit samples to save RAM. No kernel uses `f64` or a 64-bit multiply.
- A kernel processes slices of 1 to 128 frames in place, because control ticks and note events split a block. Section 3.2 lists the functions that read their input from other slices or work in lent memory. Inserts take one slice per stereo channel. Parameters are newtypes that refuse NaN and values out of range. The caller lends the delay memory.
- `core` has no `tan`, `exp2`, or `log2` for `f32`, so `vave-dsp` gets its own. Their relative error is at most 0.00001 for `exp2` and 0.0001 for `tan` up to 20 kHz, and the absolute error of `log2` at most 0.0001. `docs/design/modulation.md` plans the same `exp2`, and `vave-dsp` holds the only one. The distortion, the compressor, and the EQ turn decibels into a factor through its `decibels_to_gain`, and the reverb needs `exp2` for its decay time.

### 3.2. Algorithms

All kernels are written from the cited descriptions, and no code is copied. The state is a limit for one instance, without the memory that the caller lends. An interface marked "stereo" is `process(&mut self, left: &mut [f32], right: &mut [f32])`. Section 3.4 lists the parameters.

| Kernel | Algorithm | State | Interface |
| --- | --- | --- | --- |
| Oscillator | Saw with a movable peak and pulse, with a two-sample polynomial correction at each step (PolyBLEP) [BLEP] [STMLIB] and at each corner, which is the integral of the first one (calculated), a sine with its third harmonic, which together are a soft clip of degree 3, and noise through a filter with one pole | 32 bytes | `render(&mut self, shape: Shape, output: &mut [f32])` |
| Filter | State-variable filter with trapezoidal integration, and low, band, and high outputs [SVF]. One pole gives 6 dB per octave, and a second stage 24. | 100 bytes | Stereo |
| Distortion | Soft clip x - 4x^3/27 up to x = 1.5, and 1 beyond, with first-order antiderivative antialiasing [ADAA]. Below an input step of 0.01 it uses the curve at the midpoint. Section 7.3 of `docs/design/engine.md` describes the other types and options. | 172 bytes | Stereo |
| Compressor | Feedforward, with a soft knee and smoothing in decibels [COMP]. The channels share one gain, computed every 8 frames and ramped. | 64 bytes | Stereo |
| EQ | Low shelf, two bells, and high shelf with the responses of [COOKBOOK], or cuts and notches, as state-variable filters with trapezoidal integration [SVF] | 332 bytes | Stereo |
| Gate | Opens at a peak of the louder channel, and closes 6 dB below the threshold after a hold time. The channels share one gain, which follows an exponential curve, computed every 8 frames and ramped. | 64 bytes | Stereo |
| Ring modulator | Product of the signal and a sine from `sine` of `vave-dsp`, mixed with the signal | 32 bytes | Stereo |
| Delay | 16-bit line at half the rate, with a half-band filter, interpolation from 8 points, and feedback | 128 bytes | Stereo, plus `line: &mut [i16]` |
| Reverb | Four all-pass diffusers into a recirculating tank [PLATE], 16-bit at half the rate | 256 bytes, and at most 32 KiB lent | As the delay |
| Decoder | 4-bit mono IMA ADPCM [IMA] in 256-byte blocks of 505 samples [RIFF], with an interpolation from 8 points | 52 bytes | `render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError>` |
| FM pair | Phase modulation of one sine by another, with feedback, on a sine of its own with a polynomial of degree 5 [FM] | 48 bytes | `render(&mut self, output: &mut [f32])` |
| Noise | Linear congruential generator into the band-pass output of the filter, with a gain that keeps the level (Section 4.3 of `docs/design/engine.md`) | 96 bytes | `render(&mut self, output: &mut [f32])` |
| Drum models | `Kick`, `Snare`, `Metal`, and `Clap`, and the loops and oscillators of `Metal` (Section 4.3.1 of `docs/design/engine.md`) | 328 bytes, 12 for the oscillators, and 14,784 bytes lent for the loops | `render(&mut self, output: &mut [f32])`. `Metal` also takes the square waves. |
| Ring-down | Two critically damped decays for each channel, which start from the last 64 samples of a voice (Section 5.6 of `docs/design/engine.md`) | 48 bytes | `stop(&mut self, last: [&[f32; 32]; 2], gain: &StereoGain)`, and `add(&mut self, left: &mut [f32], right: &mut [f32])` |
| Envelope | A line to 1, then a constant factor per frame towards the sustain level or 0 (Section 6 of `docs/design/engine.md`) | 32 bytes | `process(&mut self, samples: &mut [f32])` |
| DC blocker | High-pass filter of the first order at 5 Hz (Section 8.2.4 of `docs/design/engine.md`) | 8 bytes | Stereo |
| Limiter | One gain for both channels, with an instant attack (Section 8.3 of `docs/design/engine.md`) | 8 bytes | Stereo |
| Modulation | `TrackModulation` of the crate `vave-mod` | `docs/design/modulation.md` | The same |

These functions save a copy, a buffer, or a second pass over the samples, and give the same bits as the function in the table:

| Function | What it saves |
| --- | --- |
| `Delay::render`, `render(&mut self, input: [&[f32]; 2], left: &mut [f32], right: &mut [f32], line: &mut [i16])` | A copy of the input, which it reads from its own slices |
| `Reverb::render_next`, `render_next(&mut self, last: Option<[&[f32; 128]; 2]>, decay: Decay, left: &mut [f32; 128], right: &mut [f32; 128], line: &mut [i16; 16_384])` | The wait for the input. It feeds what was sent in the last block and gives the echoes of the next one, with the same bits as `process` in every block. |
| `Oscillator::blend(&mut self, shape: Shape, amount: f32, output: &mut [f32])` | The buffer of a second oscillator whose share rests |
| `Distortion::process_with_level(&mut self, level: &mut StereoGain, left: &mut [f32], right: &mut [f32])` | A second pass for the level while it rests |

`Metal::render(&mut self, squares: &[f32], memory: &mut [f32; TICK], output: &mut [f32])` computes a cymbal in `memory`, so it clears no buffer of its own.

The filter computes its coefficients for groups of 8 frames, and only while a parameter moves. An output that does not change has a loop of its own, which leaves out the mix of the three outputs. `process_mono` filters one channel, so a voice pays for one channel only.

The EQ computes its coefficients for groups of 16 frames, and only while a band moves. What each filter adds to its input moves with every frame, because stairs of 16 frames would add a tone to a jump of a gain.

Its bands are filters like the one of the row `Filter` [SVF]. Without an input, the sum of the squares of the two states of such a band cannot grow: it falls in each frame by the square of the band-pass, times 4, the angle, and the damping (calculated). This holds for any order of angles and dampings above 0, so no movement of a parameter makes the EQ unstable.

The other types use the same filters (calculated by this project):

| Type | Filters |
| --- | --- |
| Cut with 6 dB per octave | One, with a damping of 2 and a zero that hides one of its two poles |
| Cut with 12 or 24 dB per octave | One or two, with the dampings of a Butterworth filter |
| Notch with 6 dB per octave | One, that of a bell whose numerator has no width |
| Bell or notch with 12 dB per octave | Two, whose frequencies lie at the same distance above and below that of the band. They come from a Butterworth low-pass of two poles that is moved to the frequency of the band. |

A cut is thus a shelf that leaves nothing, and a cut with up to 12 dB per octave takes the same time as a shelf. A bell has half its decibels at two frequencies, and a notch lowers the level by 3 dB at two. At each slope, their distance is the frequency of the band divided by Q.

Biquads were rejected. Their state holds a part of the output, and a peak that jumped between 1,803 and 55 Hz made them grow by 453 dB in 2 s (measured on the host). While a parameter moves, the bands are a trade against biquads whose coefficients hold for groups of 8 frames:

| An LFO of 2 Hz moves, for a peak of 18 dB | Tone | What lies more than 300 Hz from the tone, against the biquads |
| --- | --- | --- |
| Its frequency, between 40 Hz and 1 kHz | 9 kHz | 8 to 20 dB more, at most -58 dB against the tone |
| The same | 12 kHz | At most 2 dB more or less |
| Its gain | 9 and 12 kHz | 7 to 37 dB less |
| Its frequency, between 100 Hz and 5 kHz, with a Q of up to 1 | 110 Hz | 11 to 14 dB less |

For a tone of 3 kHz with a peak of 0.1, the difference is larger. A sine moves the frequency of a peak with 18 dB and a Q of 1 between 40 and 1,000 Hz, and this is the loudest false tone relative to the tone:

| Rate of the movement | Bands | Biquads |
| --- | --- | --- |
| 0.1 Hz | -84 dB | -107 dB |
| 0.5 Hz | -74 dB | -95 dB |
| 2 Hz | -62 dB | -83 dB |
| 8 Hz | -50 dB | -71 dB |

False tones are those more than 300 Hz from the tone. The parameters change in every tick, and both tables are measured on the host, the second one over 11.9 s.

The loudest false tone of the bands lies at 243 Hz, which is the distance of the tone from the 2,757 groups of 16 frames in a second. Its cause is that `kept` and `taken`, the coefficients of the states, step once in each group (inferred). Smaller groups would lower it and raise the cost of the EQ, so it stays (proposal).

The FM pair rounds its phase shift to 1/2,097,152 of a turn, which moves the phase by at most 0.0000015 radians (calculated). Its sine has an error of at most 0.00007, where `sine` stays below 0.000001. The modulation multiplies this error, so the largest one comes at an index of 10. The table gives it relative to the tone, for modulators from 20 Hz up (measured on the host over 10 s for each pitch):

| Feedback | Root mean square | Largest sample | Limit of the test |
| --- | --- | --- | --- |
| 0 | -65 dB | 0.0007 | 0.0009 |
| 0.5 | -64 dB | 0.0013 | 0.0017 |
| 1 | -62 dB | 0.0081 | 0.0085 |

At a feedback of 1, the modulator also amplifies its own error. For modulators from 2.5 to 10 Hz, the root mean square is then -60 dB, and single samples are off by up to 0.018, which no test covers. Section 4.3.5 of `docs/design/engine.md` gives the reason for the shorter sine.

[PLATE] gives its delay lengths for 29,761 Hz. At 22.05 kHz they take 32.5 KiB (Section 4 of `docs/research/feasibility.md`), so the reverb shortens them by 2% to fit the 32 KiB of the architecture. It gives each delay and each output a loss for its length instead of four decay factors, because a short decay would otherwise not lower the first 150 ms.

This project calculated the half-band filter of the delay and the reverb. It is an elliptic low-pass filter of the ninth order with 60 dB of attenuation from 12,540 Hz. Its passband ripple and its edge are chosen so that all poles lie on the imaginary axis. The filter then splits into two chains of all-pass sections at the lower rate, and the coefficient of each section is the squared magnitude of a pair of poles. The weights of the interpolation come from a linear program that minimizes the largest error up to 8,000 Hz while no gain exceeds 0.01 dB.

Both lines hold samples in a logarithmic 16-bit format with 2,048 steps in each octave down to -84 dBFS, equal steps below, and a largest sample of 4. Linear 16-bit samples rounded towards 0, as [PLATE] recommends, made a quiet sound decay too fast: a sine at -40 dBFS took 5 s instead of 10 s (measured on the host). The format rounds to the nearest step above -84 dBFS, where the loss of each feedback path is larger than the rounding, and towards 0 below, so the sound still ends in exact silence.

Both effects compute several samples in one pass, step by step, because short loops keep their numbers in registers. A pass of the reverb has up to 64 samples of the line and one of the delay up to 24. Every place that a pass reads lies further back than its length. The feedback of the delay takes the echo that was read 3 samples earlier instead of reading the line a second time. At rest both are the same, and in a glide the feedback follows the delay time 0.14 ms late (calculated). In the reverb, the moving diffusers follow a line between points of the sine that are 32 samples apart, and new gains move in a line within each pass.

The delay line clips at 4 times the full scale, which is +12 dBFS. The output of the reverb is not limited. Full-scale noise at the longest decay gave a peak of 3.1 (measured on the host), so the caller has to scale the send or the output of the reverb.

The decoder reads groups of 8 codes, as many as the next 32 frames need, because decoding a whole ADPCM block at once would make one audio block cost more than the next (RT-6). It stores its place and up to 16 samples that the next frames need again. The samples for 32 frames lie in a buffer on the stack, from which the filter of Section 4.2.1 of `docs/design/engine.md` reads them, so no read has to look for a border. A table of 4 KiB in flash gives the step and the next index for each code, so no code needs a branch or a multiplication. The decoder plays at up to 4 times the speed, so it reads at most 512 samples per audio block. A slice that starts inside an ADPCM block adds up to 507 samples to its first audio block, because an ADPCM block can only be decoded from its start and the filter also reads the three samples before the slice.

A recording can end inside its last block. The type `Samples` holds checked data with the number of its samples, and `Decoder::render_samples` plays silence after the last one. Up to there it gives the same results as `render`. By the calibrated estimate, it costs about 120 cycles more per audio block than `render`, which takes about 13,000 for a drum hit at 0.6 times the speed and 26,000 for a break at four times the speed. From the last sample until at most one ADPCM block later, silencing the surplus costs up to about 2,000 cycles more per audio block.

`vave-dsp` also has a decoder for the 3-bit format of the breaks (Section 4.2.1 of `docs/design/engine.md`). The kernels `decoder-3-bit`, `decoder-3-bit-slow`, and `decoder-3-bit-end` check it in the emulator. The loads still play breaks with the 4-bit decoder. Section 5.5 estimates the difference.

WaveGraph's effects use Q23, and its sampler uses 64-byte blocks, so it is a model here and not a dependency. Its licence, and that of the STM32F modules of Mutable Instruments, would allow reuse (Section 2 of `docs/research/prior-art.md`). `audio-codec-algorithms` is a development dependency for the tests only, under Apache-2.0, one of its two licences. It reads the block format of [RIFF], but it limits a step index above 88 where the decoder returns an error.

### 3.3. Host Tests

The sample rate is 44,117.647 Hz, and references are computed in `f64`. The limits are targets of this project, and nobody loosens one without reporting it.

The test profile optimizes `vave-dsp`, because some tests run minutes of sound. Checks for overflow stay on, and the optimization does not change the results of `f32` arithmetic.

| Kernel | Acceptance limits |
| --- | --- |
| Oscillator | Saw near 1,000 Hz, for several places of its peak: harmonics up to 5 kHz within 0.5 dB of the formula, and aliases below the fundamental by at least 60 dB up to 5 kHz and 50 dB up to 10 kHz (calculated from the sinc^2 response of the correction). While the shape and the width jump, each sample is within 0.02 of the plain wave averaged over two samples. |
| Filter | Within 0.1 dB of the analytic response above -60 dB, from 20 Hz to 18 kHz, for cutoffs of 100 Hz, 1 kHz, and 8 kHz and Q of 0.5, 2, and 20. For a 440 Hz sine and a cutoff that moves on every control tick, everything from 2 kHz up is at least 60 dB below the sine. |
| Distortion | A small signal keeps its level to 0.1 dB up to 1 kHz. Above, the antialiasing takes treble away: 0.6 dB at 5 kHz and 2.4 dB at 10 kHz, each to 0.1 dB. For a 1,245 Hz sine at 20 dB of drive, the aliases below 10 kHz have at least 10 dB less power than with the plain curve, for each of the 6 curves. |
| Compressor | Within 0.1 dB of the static curve of [COMP] for constant inputs from -60 to 0 dBFS, and attack and release times within 5%. The limit applies to the time constant. The gain follows in groups of 8 frames, which may add up to 7 frames (0.16 ms, calculated). With jumping settings, within 0.00002 of a model of 64 bits. |
| EQ | Within 0.1 dB of the analytic response from 20 Hz to 18 kHz, for bands from 40 Hz, Q up to 4, and gains of -18, 0, and 18 dB, and the same for every type. For steps of 1/128 of a band under a full tone of 40 Hz, everything from 500 Hz up is below -48.5 dB, apart from the gain of the low shelf, which changes the level of the tone itself. |
| Gate | Within 0.00002 of a model of 64 bits, for noise whose level and settings jump. Attack, hold, and release times within 5%, with up to 16 frames for the groups. Silence stays exactly silent. |
| Ring modulator | Within 0.0001 of the formula in 64 bits over 256 frames, with a change of both parameters. Silence stays exactly silent. |
| Delay, reverb | An impulse returns from the delay at the set frame. A repeat at any time, also between two frames, loses at most 1 dB at 8 kHz. For a 1 kHz sine at -6, -26, and -40 dBFS, the level after 30 repeats at a feedback of 0.9 is within 5% of the set fall in decibels, and the decay time of the reverb is within 20% of the setting. After 60 s of noise at the longest decay, the output is finite and then falls to exactly 0. |
| Decoder | Equal to `audio-codec-algorithms`. At least 20 dB signal-to-noise ratio for an encoded 1 kHz sine at -6 dBFS. Truncated data and a step index above 88 return an error. |
| FM pair | Carrier and five sidebands within 0.1 dB of the Bessel functions for indices 0.5, 2, and 5, above -60 dB |
| Noise | Section 12.3 of `docs/design/engine.md` |
| Drum models | Section 12.4 of `docs/design/engine.md` |
| Ring-down | For full-scale tones that stop at any of 64 phases, relative to a full-scale sine. Click from 2 to 8 kHz: below -80 dB at 55 Hz, -72 dB at 130 Hz, and -67 dB at 200 Hz. Thump from 30 to 200 Hz: at most 2 dB above that of a hard cut for sines from 240 to 1,200 Hz and for triangles of 450 and 600 Hz, and at most 3 dB for noise above 7 kHz. Click from 500 Hz to 8 kHz of a sine of 262 Hz: below -23.1 dB, and at least 3 dB below that of a hard cut. Thump of tones with long straight flanks, for which the kernel is worse than a hard cut: FM at a ratio of 1 below -5.2 dB at 262 Hz with an index of 0.3, and below -4.5 and -3.7 dB at 300 and 350 Hz with 0.5, and triangles below -4.1 and -3.2 dB at 262 and 350 Hz. Peak: at most 1.2 times the amplitude of a sine, 1.45 times that of the FM tone of 300 Hz, and for sines and triangles from 262 Hz up that of the last 32 samples. Exact silence after 1,280 frames. |
| Envelope | Times within 1% or one frame, and the simulation in Section 12.1 of `docs/design/engine.md` |
| DC blocker | Within 0.01 dB of the analytic response from 20 Hz to 18 kHz. A tone of 30, 40, or 60 Hz loses at most 0.13 dB and moves by at most 9.6 degrees. The slice after a broken one is that of a new filter. |
| Limiter | No sample above the ceiling for random bits, NaN, infinities, and every power of two. For a sine from 40 Hz, the distortion is at most -36, -30, and -22 dB at 3, 6, and 12 dB above the ceiling. |
| Modulation | Section 9 of `docs/design/modulation.md` |
| Every kernel: stability | Output stays finite for 60 s of full-scale noise, while each parameter jumps at every control tick to a random value or to an end of its range. The filter covers 20 Hz to 20 kHz with Q up to 40, and is below -120 dBFS 20 s after the input stops. |
| Every kernel: no panic | Random valid parameters, silence, full scale, and subnormal input. Tests cannot prove this, so a reviewer also checks RT-4. |
| Every kernel: no allocation | The crate does not link `alloc`, so code that allocates does not build |
| Every kernel: same result | Any split of a 128-frame slice gives the same bits while no parameter changes. Each kernel joins `Kernel::ALL`, and `just check-device-dsp` compares the host with target code bit for bit |

The helpers in `crates/vave-dsp/tests/dsp/support/` measure what the table asks for, and a test of each helper passes only if the helper rejects a wrong kernel:

| Helper | Use |
| --- | --- |
| `spectrum::amplitude`, `spectrum::Spectrum` | The level of one sine, and the largest alias or the power in a band beside given frequencies |
| `response::Response` | The gain of a linear stereo kernel at any frequency, compared with a formula |
| `splits::assert_splits_change_nothing` | The same bits for any split |
| `stability::assert_stays_finite`, `stability::assert_falls_to` | 60 s of noise with jumping parameters, silence, subnormal input, and a square wave, and then the decay to a limit |
| `random::Random`, `range::assert_range` | Noise and parameters from a seed, and the range of a parameter type |

The test of the distortion prints the power of the aliases below 10 kHz beside that of the whole output from 20 Hz to 20 kHz, for a full sine of 1,245 Hz at 20 dB of drive, without the other options (measured on the host):

| Type | With the antialiasing | Plain curve |
| --- | --- | --- |
| `Soft` | -66.9 dB | -46.8 dB |
| `Tube` | -59.9 dB | -43.0 dB |
| `Hard` | -58.6 dB | -39.9 dB |
| `Fold` | -36.8 dB | -21.3 dB |
| `Sine fold` | -57.4 dB | -42.9 dB |
| `Rectify` | -23.9 dB | -10.0 dB |
| `Bits` | - | -33.7 dB |
| `Rate` | - | -7.4 dB |

`Bits` and `Rate` have no antialiasing on purpose. The value of `Rectify` is high because most of its output is a DC offset at this drive, which the measure leaves out.

### 3.4. Parameters and New Kernels

Each kernel has a public module in `vave-dsp`, such as `vave_dsp::filter`, which holds its parameter types and the kernel. `Frequency` is shared and lies at the root of the crate. The API documentation of each type states its range. A kernel type exists only once it works, because an empty one would look finished.

The constructor `new` takes the parameters in the order of this table. A function `set` takes the same ones and keeps the state, so a change goes on from the current sound. Where a jump would click, the kernel ramps it (RT-8).

| Module | Type | Parameters of `new` and `set` |
| --- | --- | --- |
| `oscillator` | `Oscillator` | `Frequency`. The shape is an argument of `render`. |
| `filter` | `Filter` | `Response`, `Cutoff`, `Resonance` |
| `distortion` | `Distortion` | `Drive`, and `Options` with `Kind`, `Bias`, `Tone`, and `Mix` |
| `compressor` | `Compressor` | `Threshold`, `Ratio`, `Knee`, `Attack`, `Release`, `Makeup` |
| `eq` | `Eq` | `Shelf` (low), `Bell`, `Bell`, `Shelf` (high) |
| `gate` | `Gate` | `Threshold`, `Floor`, `Attack`, `Hold`, `Release` |
| `ring_modulator` | `RingModulator` | `Frequency`, `Mix` |
| `delay` | `Delay` | `Time`, `Feedback` |
| `reverb` | `Reverb` | `Decay` |
| `decoder` | `Decoder` | `Speed` |
| `three_bit` | `Decoder` | `Speed`, from `decoder` |
| `fm` | `FmPair` | `Frequency`, `Ratio`, `Index`, `Feedback` |
| `noise` | `Noise` | `Brightness`. Only `new` also takes a seed, as its first argument. |
| `drums::kick`, `drums::snare`, `drums::metal`, `drums::clap` | `Kick`, `Snare`, `Metal`, `Clap` | `Settings` of the module. Only `new` also takes a `Kind`, as its first argument, and a seed after it where the model has noise. |
| `envelope` | `Envelope` | `Attack`, `Decay`, `Sustain`, `Release` |
| `dc_blocker` | `DcBlocker` | None, and it has no `set` |
| `limiter` | `Limiter` | None, and it has no `set` |

`Oscillator` and `FmPair` also have a function `add`, which adds to the output instead of replacing it. `StereoGain`, at the root of the crate, sets the level and the pan of a signal in one pass and ramps both over one control tick. A voice can therefore stay in one channel until its last step and needs no buffer for each generator. `RingDown`, also at the root, ends the drum hits that give way to others (PROP-18 in Section 5 of `docs/design/architecture.md`). It has no parameters. `FadeOut` fades a voice that goes on sounding for 256 frames, as the engine plans for a replaced slice.

The delay and the reverb are sends, so they give only the delayed sound. Their caller clears the line before the first call and lends the same one to each call. The two channels share it. The delay time is limited to what the line holds. A line of the delay below 72 samples cannot hold the shortest time of 64 frames, so it gives silence. After the last sample, the decoder gives silence.

A new kernel of `vave-dsp` changes three files, whose names are the same as that of its module:

1. `crates/vave-dsp/src/<module>.rs` gets the kernel type.
2. `crates/vave-dsp/tests/dsp/<module>.rs` gets the acceptance tests of Section 3.3.
3. `crates/vave-kernels/src/dsp/<module>.rs` gets an entry in `KERNELS` for each setting, made with `Kernel::from_blocks`. It holds the name, a function that sets the kernel up and hands it to `drive`, and the number of results with their digest. This puts it into `Kernel::ALL`. Its parameters go through `black_box`, so the compiler cannot compute the result in advance. The failing test `every_kernel_emits_its_known_results` prints the last two values.

A new module also gets a line for its `KERNELS` in the list `GROUPS`, in `crates/vave-kernels/src/dsp.rs`. No other list names a kernel or holds their number.

`just test-host` and `just check-device-dsp` then cover the kernel without another edit.

A kernel with a state of its own, such as those of `vave-engine`, is made with `Kernel::from_state`. All kernels share the memory of their states, because only one of them runs at a time. The type of the state gets a line in one of the two tables `states!` of `crates/vave-kernels/src/memory.rs`, and `Memory::start` lends the kernel a new one with both delay lines empty. The states have three places in the memory. One is for those of 28 KiB and more, one for those of up to 16 KiB, and one for the state of a song, which holds a whole engine. An image holds a constant for each state, and each constant is as large as the largest state of its place. With all states in one place, or with only the song apart, the image did not fit into the flash. The memory is therefore as large as the three places and the lines.

## 4. Benchmark Image

### 4.1. Build

The image is a test build of `vave-firmware` with a new Cargo feature `benchmark`, which turns on `recovery-test`. It keeps the recovery core, the status message, and the silent output (SAFE-20), and links no flash code. M4 therefore needs no audible build and no safety limiter.

The kernel list, statistics, and record format are portable code in `vave-kernels`, so the host computes the expected digests from the same source. `Kernel::blocks` gives a kernel that its caller runs block by block, so the image times the code that `just check-device-dsp` compares.

The caller lends 32 KiB of delay memory from a static, because the main stack is smaller than that and lies above that of the interrupts (Section 7.1 of `docs/design/architecture.md`). The state of the kernel lives only until the caller returns, so on CPU0 the caller does the work of the main loop between slices (Section 4.4). Hardware code goes into `crates/vave-firmware/src/benchmark/`.

The first bootstrap session did not wait for the benchmark. It used the recovery test build without it, because its results on the clock, the watchdog, and the RAM that is kept over a reset shape the benchmark (Section 4.9 of `docs/research/device-safety.md`). Before agents flash the benchmark unattended, it needs a new session, because it changes files on the dependency list of the recovery core.

All of the following is merged as one change, so that later kernels need no further session:

- `main.rs` starts CPU1 and calls one function of the benchmark.
- `service.rs` sends the records from a buffer. The file of that buffer joins the list, because `scripts/recovery-hashes` refuses a listed file that uses an unlisted module.
- `image.ld` and `scripts/device-build` get the new images.
- The manifest of `vave-firmware` gets the feature `benchmark`, which turns on `cpu1-probe` of `fm1`. The dependency hash covers the features too.

None of these files names a single kernel. A new kernel changes only `vave-dsp` and `vave-kernels`, which are not on the list.

`docs/design/flash-gate.md` accepts two image names, and the names of the benchmark images have to be added there. A portable crate cannot place a function in RAM, because that attribute counts as unsafe code. The linker script is therefore to place the kernels in flash for one image and in RAM for a second, as it does for the engine in the test build (Section 3.5 of `docs/design/device-toolchain.md`).

### 4.2. CPU1

The firmware starts CPU1 for the sound at every start (Section 6.1 of `docs/design/instrument.md`), and the steps of Section 5.9 start it on request in the test build. fm1-rust offers a start in its feature `cpu1-probe` [BSP-CPU1]. This project does not enable it and has a start of its own.

A study tried the feature in a copy of the firmware. Its results are of four kinds. "Emulator" means run in the emulator with code on both cores, "read" means read in the source, "measured by others" means on another FM-1, and "inferred" means concluded from the rest. Nothing was tried on the unit.

| Finding | Kind |
| --- | --- |
| The feature puts its own code at the reset entry, ahead of the C start-up and so ahead of the recovery core. This code holds CPU1 and loops forever if the hold does not read back. | Read |
| No watchdog of this project runs at that point, so such a hang would need a person who switches the unit off and on. | Inferred |
| `start()` resets TIMER4, which the recovery core has started, and leaves it stopped. | Read, emulator |
| `start()` puts its own entry into exception vector 1, which both cores share. The glue later replaces it. | Read, emulator |
| A fault on CPU1 is then silent. CPU1 stops in the entry of the glue, CPU0 runs on for the 12 s of the test, and `healthy()` still answers yes. | Emulator |
| `stop()` puts the old vector back, which removes the exception entry of the glue. It loops forever if the hold does not read back. | Read |
| `start()` sets bit 3 of `0x10008` and then restores the old value. Section 5.2 of `docs/design/clock-and-status.md` allows this write for the start of CPU1. | Read |
| The run bit of CPU1 reads 0 while CPU1 runs, so the recovery core did not hold it. The core now decides by the hold bit (Section 8 of `docs/design/recovery-core.md`). | Measured by others, emulator |
| With that change, the `7D` message reaches the request for download mode while CPU1 is idle, overwrites the boot record, or keeps the hardware lock. | Emulator |
| If CPU0 hangs while CPU1 feeds the watchdog through P33, no reset came within the 30 s of the test. | Emulator |
| If CPU1 calls `recovery::report()` for the main loop and the audio path, and command `10` stops the main loop, no reset came within the 30 s of the test. | Emulator |
| If CPU1 overwrites the request at `0x01C7FD80` and all three holds are lost, the ROM would not see the request. | Emulator |
| These three are not all the ways in which CPU1 can defeat the recovery functions, because it can write to all RAM that CPU0 uses. | Inferred |
| CPU1 started in nine of nine boots, with a software reset between them. In two other runs, CPU1 was stopped and released again within a boot. All five recorded tries failed and ended in a watchdog reset. | Measured by others [ISA-APP4] |

The start of this project is written from the register sequence in `boot.rs` of fm1-rust, and copies no code. That file names no licence of its own. The `Cargo.toml` of the crate says `MIT AND MPL-2.0 AND Apache-2.0`, and its `LICENSE` file holds only the MIT licence, so the licence of the file would have to be clarified before a copy. These rules apply to the start:

- It has no code ahead of the recovery core, no wait without a limit, and no `stop()`. A start that fails holds CPU1 with a limited number of attempts and goes on with one core.
- It neither resets nor stops TIMER4.
- The exception entry of the glue is in place before the start of CPU1. It reads the number of its core. On CPU1 it stores a mark that CPU0 reads, and then stops. On CPU0 it does what it does today.
- CPU0 has a deadline for every job (Section 4.4). It reports audio progress only after it has checked itself that a job is finished.
- The worker polls with interrupts masked. It uses no P33 access, no atomic read-modify-write operation, and no critical section. The last two can take the hardware lock, and CPU0 could then wait for it.
- CPU1 never calls `recovery::report()`, and never writes the state of the recovery core, the boot record, or the request at `0x01C7FD80`.
- A hold that fails leaves a mark in the boot record and in the status answer. The core holds CPU1 before it waits 30 ms on the way to download mode.

A firmware that always uses CPU1 has this order at a start:

1. The recovery core
2. The clock switch
3. `fail_start_if_told()`, in a test build
4. The entry of exceptions
5. The start of CPU1, with a worker that only polls
6. `Board::from_reset()`, which sets TIMER4 up again, clears the configuration of the interrupts, and raises the supplies
7. The entry of exceptions again
8. The first job, only if the field `supply_setup` of the board reports success

A CPU1 that runs on after a reset could overwrite RAM while the ROM or the next image uses it. On this unit, a reset by the watchdog stopped CPU1, and the `7D` message held a CPU1 at work and then reached download mode (Section 2.6 of `docs/research/hardware.md`). Both ways may therefore be used after an image has started CPU1, if no hold has failed (proposal). A core reset without a hold was not tested, so the core still holds CPU1 first. After a failed hold, download mode is entered only by switching the unit off and on with REC held.

It is unknown whether CPU1 starts under M-Bootloader 3.1 at 320 MHz, whether each core has its own caches, and whether the memory order between the cores suffices. If CPU1 does not start, the image runs the cases of CPU0 and reports the reason.

### 4.3. Measurement

The firmware plays blocks of 256 frames today, and the architecture proposes 128 (PROP-1). The benchmark measures 128 frames, and also 256 for comparison if that costs little.

Both cores can read TIMER4, so a case times single blocks with it and subtracts an empty case. It first runs 64 blocks without timing them, and then reports the smallest, median, and largest time of 1,024 blocks. The median is the smallest time that half of the blocks did not exceed. A timer tick is 0.7% of a kernel that takes 2,000 cycles (calculated). The service interrupt stays on, and a case of its own measures what it adds on CPU0.

TIMER4 is the base method. fm1-rust offers no cycle counter, but the core has one, with counters of stalls for fetches, reads, and writes (Section 8 of `docs/research/hardware.md`). They would show how much of a time is waiting for memory. They run only while bits 0 to 2 of `DBG_CON` are set, and nobody knows whether that is safe while the firmware runs, because the bits may arm fault exceptions. They are therefore proposed as an extra measurement, which needs a safety check of its own first. The timing program of `docs/design/ram-timing.md` sets the same bits, but in the ROM and not while the firmware runs. No fault followed there on this unit (Section 2.2 of `docs/research/hardware.md`).

| Axis | Values |
| --- | --- |
| Core, placement | CPU0 or CPU1, with the kernels in flash or in RAM |
| Input | Full scale, silence, and a decaying tail (RT-6) |
| Cache | Warm: the block before ran the same code. Cold: 64 KiB each of filler code and filler data ran in between, because fm1-rust has no public function that empties the caches. A control case with half the filler must give the same time, or 64 KiB is not enough. |
| Other core | Idle, full load (Section 5.1), or random reads of 64-byte lines from flash |

The list of cases is `vave_kernels::cases`, which the image and the host tool share. The number of a case is its place in the list of the commit, and record 0 names the commit. Not every combination has a case:

- The control case and the work of the other core run with noise only.
- Kernels of the full load and of the modulation make their own input, so they count as full scale.
- `load-cpu0` and `load-cpu1` are the shares of Section 5.1, and each has cases on its core only. The same holds for the shares `load-busy-cpu0` and `load-busy-cpu1` of the busy load.
- `load` beside the full load means that both cores share it. Its result is that of one core.
- The modulation, `load-busy`, and the kernels of single tracks have no case beside the full load, because they use the same memory.

Two more groups of cases settle what Section 2.1 of `docs/research/hardware.md` leaves open:

- One branch that repeats in a loop, with taken, alternating, and random patterns. Equal costs mean that the core predicts no branch. In RAM at 48 MHz the costs were equal (Section 2.2.2 of `docs/research/hardware.md`).
- Loads and stores to RAM on one core while the other core is idle, and while it does the same. The difference is what the cores cost each other.

One branch or load is far shorter than a timer tick, so these cases need TIMER4 over many repetitions, or the counters.

### 4.4. Time Limits

The recovery core feeds the watchdog only if the main loop, the audio path, and the USB poll each report every 2 s. CPU0 therefore works in slices of at most 100 ms and runs the work of the main loop after each, which also refills the silent output. It waits at most 100 ms for CPU1 and then counts a failed job. The host sends the keep-alive message every 60 s, because a test build enters download mode after 300 s without one. A long run makes a record every minute, so a reset loses little.

### 4.5. Report

The host asks for each record, so a slow host loses none. The commands have the form `F0 7D 56 42 cc F7`: `20` starts the timing run, `21` the exchange run, and `22` the multiply run. `23` asks for the next record, and `24` for the last one again. A record starts with `F0 7D 56 42 25`, ends with `F7`, and has 42 bytes, which fit into one USB transfer. Numbers are sent in groups of 7 bits, high group first:

| Field | Bytes | Content |
| --- | --- | --- |
| Version, sequence, case, mode | 1, 2, 2, 2 | The format is version 1. The mode holds the axes of Section 4.3. |
| Count, errors | 3, 3 | Blocks or slices done, and errors |
| Smallest, median, largest | 5, 5, 5 | Timer ticks |
| Digest, check | 5, 3 | Hash of the output, and CRC-16 of the fields before it, with polynomial `0x1021` and start value `0xFFFF` |

The mode has one group of bits for each axis, from the lowest bit up. All other bits are 0:

| Bits | Axis | Values from 0 |
| --- | --- | --- |
| 0 | Core | CPU0, CPU1 |
| 1 | Placement | Flash, RAM |
| 2 and 3 | Input | Full scale, silence, decaying tail |
| 4 and 5 | Cache | Warm, cold, cold with half the filler |
| 6 and 7 | Other core | Idle, full load, reads from flash |

In record 0, the number of cases, 32 bits of the commit, and the measured clock in units of 0.1 MHz take the place of the times, and the other fields are 0. Case 16,383 means that no record is ready. `vave_kernels::record` writes and reads the messages. `vave-unit` is to get a command `benchmark` that starts a run, sends the keep-alive messages, checks sequence and CRC, compares the digests with the host's, and writes one comma-separated line per record. The change that adds the messages also adds them to Section 6.2 of `docs/design/device-access.md`, for test builds only. A research document holds the results as cycles, with the unit revision, commit, clock, and method.

## 5. Decisions

### 5.1. Full Load

The full load renders 4 tracks. It adds the modulation of their voices, a distortion, a compressor, and an EQ on each track, both sends, and an EQ and two compressors as the master chain. One of these compressors stands in for the limiter. It runs with a cold cache, flash reads, and all notes starting in one control tick.

`vave_kernels::load` holds this load. The modulation gives every parameter that it reaches a target on each control tick. Some targets, such as those from a step pattern, often repeat, and their ramps then rest. In a trial with an earlier load, the full load took 3% more when the ramps of all voices moved. Amplitude envelopes, note effects, and the sequencer are missing.

A track plays a break, 4 drum hits of different pitches (OD-50), or 4 synthesizer voices of 2 oscillators and a filter. The number of synthesizer voices is an assumption, because it is open. At most one track can play breaks (OD-49) and at most two can play drums (OD-52). A break needs the 2 voices of OD-10 only while a slice replaces another one, which fades out over 2 blocks and reads no parameters. The modulation therefore computes one voice for it.

The slowest load consists of 2 drum tracks, 1 break track, and 1 synthesizer track. By the estimate of Section 5.5, a drum track costs the most, and a break track costs 20 to 29 thousand cycles less than a synthesizer track. The load still has a break track, because only this one also reads much sample data from flash, which the estimate leaves out. If the reads of 8 to 12 thousand cycles in Section 5.5 are all that they add, a second synthesizer track in its place would raise the slowest load by 1 to 2%. This holds for the hand-made voices. Section 5.6 has the sums for the real ones. All of that falls on CPU0, so Section 5.5 gives rows of their own for this case and judges each core by the larger value. A clearly different ranking after a change to the kernels changes the load.

This load stacks worst cases that rarely meet in music:

- Both drum tracks play 4 hits in every block.
- The break plays at 3.8 to 4 times the speed of its recording. Each slice starts at sample 504, the last one of an ADPCM block, so the decoder reads that whole block at once. The slice before it fades out at the same speed.
- All notes start again together every 4 blocks, which is 11.6 ms.
- Each hit that starts takes the place of one that still sounds, so 8 hits stop in one control tick and end in the ring-downs of their kits (PROP-18 in Section 5 of `docs/design/architecture.md`).

A second load, the busy load, uses conditions that music can produce. The kernel is `load-busy`:

| Condition | Busy load | Reason |
| --- | --- | --- |
| Tracks | One with breaks, one with drums, and two synthesizers | A project that uses each instrument, with a bass and a lead or chords |
| Speed of the breaks | 0.8 to 1.0 | A break that was recorded near the tempo of the project plays near its original speed. |
| Start of the breaks | Sample 0 | A break that plays from its beginning starts at the first sample of its first ADPCM block. |
| Drum hits | 4, of which 2 replace others | A kick, a snare, and two cymbals ring at the same time. A sound that repeats while it still rings replaces itself, as a cymbal often does. |
| Start of the notes | Together every 4 blocks | All tracks can start a note on the same step. The interval is shorter than in music, but it does not change the cost of the slowest block. |
| Synthesizers, modulation, and effects | All in use | A project can use everything that a track offers for as long as it plays. |

The busy load shows how far the slowest load lies above ordinary use. It does not decide anything unless the owner changes the rule.

The kernels `load-track-breaks`, `load-track-drums`, and `load-track-synthesizer` render one track of each kind as the slowest load plays it.

The proposed split gives two tracks to CPU0, which are the break track and a synthesizer track. CPU1 renders the other two tracks and then runs the sends and the master chain, once all tracks are ready. The tracks share no state, so the result does not depend on the split.

The rules use the largest time of the slowest load, because the slowest block decides. A block has about 928,000 cycles at 320 MHz, and the 80% of PROP-5 are 742,400 (calculated). The 80% are open again (question 17 in Section 10 of `docs/design/architecture.md`). Rendering on CPU0 may use 40% of a block, which is 371,200 cycles. This is an assumption, because nobody has measured the interface, USB, and the sequencer.

### 5.2. Rules

| Question of the roadmap | Measured by | Rule |
| --- | --- | --- |
| 1. Kernel cost | Timing run | A kernel that is more than 10% faster in RAM is a candidate for the 64 KiB of RAM code, best gain per byte first. |
| 2. Tracks | Full load | 4 tracks with 3 inserts fit if CPU1 alone stays within 742,400 cycles, or if a fixed split keeps CPU1 within 742,400 and CPU0 within 371,200. 4 tracks are also the maximum (OD-4). If they do not fit, Section 5.3 applies. |
| 3. Two cores | Exchange run: 60 minutes of numbered jobs with check words, and compared digests | No error: PROP-4 stands. Errors that every check word catches: the owner decides. A wrong digest, a fault, or a failed start: CPU0 renders alone, within 371,200 cycles and with fewer voices (PROP-6). A test at 360 MHz needs the owner's approval (SAFE-13), and a changed clock switch, whose build agents flash unattended only after a new bootstrap session. |
| 4. Flash reads | Reads of constants of the image, in order and at random, while the other core runs code from flash | The decoder reads flash directly if the full load fits that way. Otherwise a RAM buffer is filled one ADPCM block ahead, and the load is measured again. |
| 5. FFT | A driver of this project, because fm1-rust has none, from the registers in Section 3 of `docs/research/hardware.md`, on CPU0, with a wait of at most 1 ms | At most 5% of a block (46,400 cycles): the test for time-stretch goes ahead (PROP-11). Slower: spectrum display only. A result that differs from a software FFT by more than its rounding: unused. |
| 6. Image size | `just device-size`, and the size of each kernel in the linked file | The kernels are compared with the 528 KiB for code. The rest of the firmware is missing, so CI goes on reporting the size. |
| 7. 64-bit multiplies | Multiply run: 60 minutes each, inlined beside 16-bit loads, inlined beside 32-bit loads, and not inlined, checked with 16-bit parts. A reset counts as an error. | An error in an inlined form: a check of the linked image refuses it. No error: audio code still uses only the form that is not inlined, because a test proves no absence. An error in that form: no 64-bit multiply in device code. |
| 8. Modulation | `TrackModulation` with several counts of each item, to fit a cost per item | Section 5.4 |

### 5.3. Order of Cuts

By the estimate of Section 5.5, the slowest load is over the limits of both cores at `"s"`, and within them after step 1. With `opt-level = 3` for the sound engine, which is the setting of the firmware, it is within them without a step if CPU0 renders the break track. If CPU0 renders 2 synthesizer tracks, the work of the other core takes more than what is left there. The busy load is within them without a step at both levels. This does not show that any of them fits. The estimate leaves out cache misses, the work of the other core, and more. Only the benchmark image at 320 MHz can show that a load fits.

Optimizations come before every step (PROP-19). Section 5.7 says what an agent has to show before it claims that none is left.

Depth of sound design comes first (OD-5). If 4 tracks do not fit, the full load is measured again after each step:

1. A control tick of 64 frames instead of 32 (PROP-2), which removes no feature. The owner has already allowed it for this case (OD-51), so it needs no further question. It waits for a measurement on the unit, and the estimate of Section 5.5 is not enough for it.
2. At most 1 drum track instead of 2. The owner has already accepted this too (OD-52), so it needs no further question.
3. Synthesizer voices, from 4 per track to 3 and then to 2. The owner put voices first.
4. Anything else is the owner's decision. No agent removes an insert slot.

### 5.4. Modulation

Section 6 of `docs/design/modulation.md` gives the counted instructions of connections, targets, and lanes, which are not measured cycles, and names the kernels that show those of the modulators. With its 13 voices, the slowest load has 16 modulators, 272 connections, and 419 targets and lanes per control tick, and 4 control ticks per block. With the measured average costs m, c, and t and the cost e of an empty track, a block takes 4 x (16m + 272c + 419t + 4e) cycles. A slot whose parameters move costs more than m, because `vave-mod` then computes its settings again, and no case has such a slot. Cases of their own time each modulator type and an exponential target.

One more case times the first control tick after a change to modules, slots, or connections, which also prepares the targets and connections. It reports the largest time for a track with all 35 targets and 8 lanes active, and `docs/design/modulation.md` gets the result.

A scene can change the clips of all 4 tracks (OD-37, OD-38) in one tick, which prepares the lanes of all tracks at once. This change stays in one tick, because the clips have to start together. A case of its own times the whole block with 8 new lanes and segments on each track, for both rows of this table:

| Voices | Change | Counted instructions per block | Estimated cycles per block (Section 5.5) | Part of a block |
| --- | --- | --- | --- | --- |
| 13, as in the slowest load | None | 51,055 | 106,000 | 11% |
| 13, as in the slowest load | New clips | 69,219 | 159,000 | 17% |
| 4 on each of 4 tracks | None | 54,631 | 113,000 | 12% |
| 4 on each of 4 tracks | New clips | 72,795 | 166,000 | 18% |

The estimates are calibrated values of the kernels `mod-load`, `mod-load-scene`, `mod-dense`, and `mod-dense-scene` at `opt-level = 3` on 2026-12-30. They leave out the start of notes in that tick.

The kernel `mod-patch` loads a whole patch on one track and starts 4 notes in every block. In an earlier build with modulators for each voice, a block of it took 204,000 cycles by the calibrated estimate at `"s"` and 115,000 at 3. Without the change and the notes, the same track took 42,000 and 36,000. The load therefore added 79,000 to 162,000 cycles. With the smaller loops of Section 5.6, a block took 98,000 at 3. With modulators of the track, it takes 89,000, and 29,000 without the change and the notes. In a trial with a module in every place and 8 new segments, a reviewer of this project found 77,000 to 169,000. The upper figure is 18% of a block at `"s"`, which is why the firmware loads one track per block (Section 9 of `docs/design/engine.md`).

An earlier version of this rule allowed the modulation 225,000 cycles, which is 1 cycle for each instruction. The sources show that this is too low, so the rule now judges the modulation only as a part of the full load:

- If the full load fits, 4 slots (OD-55) and 32 connections (OD-43) per track stand, and `docs/design/modulation.md` gets the measured costs.
- Otherwise Section 5.3 applies. Fewer slots come after fewer voices, and the owner decides on them.

### 5.5. Estimate Before the Measurement

`just device-cost` runs both loads of Section 5.1 in the emulator, one instruction at a time, and weights each instruction with its cost from Section 2.1 of `docs/research/hardware.md`. The low and the high value use the lower and the higher figure of the sources, and both include the waits for a result. An `f32` instruction that is paired with a load or a store costs what the longer of the two costs. These are estimates from executed instructions and not measured cycles.

A third value is calibrated. It uses what single instructions cost on the unit (Section 2.2 of `docs/research/hardware.md`), and the figure of pi32v2-isa for an instruction that the unit has not timed. Compared with the low value, it takes 9 cycles for a taken forward branch, 6 for a backward one, 2 for a load or a store, and no wait for a loaded value. Nothing in it is fitted to a kernel. The second version of the timing program ran the single kernels and both loads on the unit. The calibrated value differs from the measured one by this much (calculated):

| Code | At `"s"` | At 3 |
| --- | --- | --- |
| Oscillator | +1% | +1% |
| Filter | -2% | +5% |
| EQ | -1% | +1% |
| Drum hit | 0% | -1% |
| Modulation of 8 voices on one track | -4% | -4% |
| Full load, slowest block | -1.2% | -1.2% |
| Full load, mean block | -1.4% | -1.4% |
| Busy load, mean block | -1.8% | -1.6% |

- Loads: the error lies between -0.7% and -2.1% for the slowest, the median, and the mean block of the full load, the busy load, and the three single tracks. The estimate is always too low.
- Single kernels: the error lies between -4% and +5%.
- Parts of a load, in the mean block: the modulation is 4 to 7% too low and the distortion 5 to 6%. All other parts lie between -2% and +3%. The sum is better than its parts because their errors partly cancel.

These errors hold for the kernels of commit `a9cd1b7`, in RAM at 48 MHz, on one core and without a cache. The present kernels differ from those in three ways: a ring-down takes the place of the fade of the drum hits, the busy load has 2 hits that replace others, and the break track plays one slice that replaces another instead of 2 that start at once. Other code can lie outside the range. The errors say nothing about the costs that the estimate leaves out (see below). The low value is also below the measured one for both loads, and the high value is 13 to 14% above it. The runs show no interrupts, so the errors are those of the model.

One cost of the model is known to be wrong and stays: a load, followed by an instruction that does not use its value, takes half a cycle less on the unit than the calibrated value says. A trial with this cost corrected made the case for it exact, and every load worse:

| Measured value divided by the calibrated one | At `"s"` | In the trial | At 3 | In the trial |
| --- | --- | --- | --- | --- |
| Full load, slowest block | 1.012 | 1.019 | 1.013 | 1.024 |
| Full load, mean block | 1.014 | 1.020 | 1.014 | 1.025 |
| Busy load, mean block | 1.019 | 1.024 | 1.016 | 1.027 |
| Modulation of 8 voices on one track | 1.04 | 1.04 | 1.04 | 1.05 |
| Filter | 1.02 | 1.02 | 0.95 | 0.97 |
| EQ | 1.01 | 1.01 | 0.99 | 1.02 |

The measurement covers one address and one pair of instructions, so it does not show when the half cycle is saved.

The calibrated value is the main figure of this section. A case is within the limits by the estimate if the calibrated value plus 3% stays below the limit of each core. The 3% are the largest error of a load, rounded up. They cover only the error of the model for a whole load, in RAM at 48 MHz on one core. The error for the part of each core was not measured. Cache misses, the work of the other core, flash reads, envelopes, and note effects are not in the 3%, and all of them together have to fit into the cycles that are left. No row below shows that a load fits. Only the benchmark image at 320 MHz can show that.

On 2026-12-27, a build with simple sounds took about 1.4 to 1.6 times its calibrated value on the unit, probably because of misses of the instruction cache (Section 2.4 of `docs/research/hardware.md`). That is 2.1 to 2.4 times the plain count of the emulator, which takes one cycle for each instruction and which this section does not use. Every statement here and in Section 5.6 that a load or a song fits is an estimate without this effect.

On the same day, the songs of the real engine took 2.0 to 2.8 times their calibrated value on the unit, for the shares of the cores and without the interrupts (Section 2.5.4 of `docs/research/hardware.md`). Most of what is missing is the cache. The unit also showed other costs for a few instructions, such as 1 cycle for a store and 19 for an integer division (Section 2.5.6 there). The calibrated value keeps its table, so that the figures of this document stay comparable.

`just song-times-model` therefore adds a model of the caches and of the interrupts, with those costs, and compares it with the answers of a unit. Its values come from small cases and not from a song. For the slowest block of both cores, it is within 2% of the unit, and within 7% for the share of a core. Single stages are off by more (Section 2.5.9 there).

This is a proposal for `just device-cost`:

- It prints a second figure for each kernel, with the misses of this model. The present figures stay beside it.
- The figure of a kernel depends on where the linker places its code. It is therefore given for the image that is built, and a later build can differ.
- The new figure becomes the main one when its largest error for the share of a core in the songs is at most 5%. It is 7% now (Section 2.5.9 of `docs/research/hardware.md`), so a decision takes the measured times of the unit.

The high value takes 10 cycles for each conditional branch that is taken. The low value takes 7.5 for a forward branch and 6.3 for a backward one, which is what regular loops on an FM-1 pay for each pass [MATRYOSHKA]. A regular loop is therefore not nearly free. The unit gave 6 cycles for each pass of the shortest loop. A branch that changes its direction irregularly costs no more than a regular one (Section 2.2.2 of `docs/research/hardware.md`).

The tables of the loads in this section come from an image whose decoders still interpolated with a straight line. With the filter of 8 points and with modulators of the track, the image of 2026-12-30 takes this much at 3, in thousands of cycles:

| Case at 3 | Both cores | CPU1 | CPU0 | Left on CPU1 | Other core, on CPU1 | Left on CPU0 | Other core, on CPU0 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Slowest load | 972 | 654 | 324 | 68 | 36 | 37 | 18 |
| Busy load | 876 | 576 | 306 | 148 | 32 | 56 | 16 |

The filter adds 67 to the slowest load, which plays 8 drum hits with recordings and 2 slices. By the estimate, both loads fit on each core, also with the work of the other core. The songs with real patches change little (Section 5.6). The other rows and the conclusions below were not calculated again.

The tables show the slowest block of each load in thousands of cycles, with the whole image at `opt-level = "s"`, and with `opt-level = 3` for the sound engine. The profile of the firmware uses the second setting, as the end of this section explains. CPU1 may use 742, CPU0 371, and both together 1,114. "Left" is the limit less the calibrated value plus 3%, so a negative number is over the limit. "Other core" is what the work of the other core adds, at 0.1 cycle for each instruction [MATRYOSHKA-EMU]. The instructions are counted by `just device-cost`:

| Case at `"s"` | Both cores | CPU1 | CPU0 | Left on CPU1 | Other core, on CPU1 | Left on CPU0 | Other core, on CPU0 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Slowest load | 1,145 | 755 | 396 | -36 | 37 | -36 | 18 |
| The same with 2 synthesizer tracks on CPU0 | 1,174 | 754 | 427 | -34 | 38 | -68 | 19 |
| With a control tick of 64 frames (OD-51) | 1,034 | 690 | 348 | 32 | 35 | 13 | 16 |
| The same with 2 synthesizer tracks on CPU0 | 1,055 | 690 | 369 | 32 | 35 | -9 | 16 |
| With a synthesizer track in place of a drum track (OD-52) | 1,096 | 706 | 397 | 15 | 35 | -38 | 18 |
| The same with 2 synthesizer tracks on CPU0 | 1,126 | 706 | 427 | 15 | 35 | -68 | 19 |
| With both | 986 | 644 | 348 | 79 | 32 | 13 | 16 |
| The same with 2 synthesizer tracks on CPU0 | 1,007 | 644 | 369 | 79 | 32 | -9 | 16 |
| Busy load | 1,061 | 703 | 365 | 18 | 34 | -5 | 17 |

| Case at 3 | Both cores | CPU1 | CPU0 | Left on CPU1 | Other core, on CPU1 | Left on CPU0 | Other core, on CPU0 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Slowest load | 958 | 627 | 336 | 97 | 34 | 25 | 18 |
| The same with 2 synthesizer tracks on CPU0 | 976 | 627 | 355 | 97 | 34 | 6 | 18 |
| With a control tick of 64 frames (OD-51) | 874 | 580 | 297 | 145 | 32 | 65 | 16 |
| The same with 2 synthesizer tracks on CPU0 | 886 | 580 | 309 | 145 | 32 | 53 | 16 |
| With a synthesizer track in place of a drum track (OD-52) | 908 | 577 | 336 | 148 | 31 | 25 | 18 |
| The same with 2 synthesizer tracks on CPU0 | 926 | 577 | 355 | 148 | 31 | 6 | 18 |
| With both | 826 | 532 | 297 | 194 | 29 | 65 | 16 |
| The same with 2 synthesizer tracks on CPU0 | 838 | 532 | 309 | 194 | 29 | 53 | 16 |
| Busy load | 876 | 576 | 306 | 149 | 31 | 56 | 16 |

At 3, the first and the last row come from the last image before the filter of 8 points. At `"s"`, these two rows come from an earlier image, whose loads compute the same.

At 3, all other rows are calculated from the first one and from the single tracks and the modulation of the same image. At `"s"`, they come from earlier builds, less what the shorter sine of the FM pair now saves in their drum hits, and with what the present EQ adds (calculated). The sine saves 10 with two drum tracks and 5 with one.

In the rows with 2 synthesizer tracks on CPU0, a synthesizer track takes the place of the break track. At `"s"`, they come from a trial. The conclusions use the larger value for each core.

By the calibrated value plus 3% and the work of the other core:

- At `"s"`, no case keeps cycles on both cores. The case with both changes and the break track on CPU0 comes closest and lacks 3 thousand there. The busy load lacks 16 thousand on CPU1 and 22 on CPU0.
- At 3, the slowest load and OD-52 alone lack 13 thousand on CPU0 if CPU0 renders 2 synthesizer tracks, and keep 7 thousand with the break track. OD-52 changes only the tracks of CPU1, so it does not help CPU0.
- All other cases at 3 keep cycles on both cores. CPU0 is the tight one, with 41 thousand left in the busy load and 37 in the cases with OD-51 and 2 synthesizer tracks. Between 51 and 77 cache misses use up the 37 at 720 or 480 cycles each (calculated). A block of the busy load runs 605 lines on CPU1 at 3, and the cache holds 512.

The rows with OD-51 and OD-52 are calculated from the parts and not from a build, and so are their instructions. A longer control tick halves the modulation, which saves 110 at `"s"` and 83 at 3. It also sets the parameters of the voices and effects half as often, which the rows do not count. The other track saves 53 and 50.

Step 3 of Section 5.3 follows after step 2. Half of the voices of the 2 synthesizers that are then left save 70 at `"s"` and 60 at 3, and also their part of the modulation (calculated).

The low and the high value of the slowest load are 1,160 to 1,319 at `"s"` and 960 to 1,088 at 3. Those of the busy load are 1,074 to 1,224 and 875 to 994. A block of the slowest load in which no note starts takes at least 1,070 at `"s"` and 888 at 3 by the calibrated value.

These figures also move when only the code around the loads changes. While `vave-engine` grew up to the mixer, the slowest load took between 1,089 and 1,094 at `"s"`, and it computed the same bits. Most of the difference lies in the drum hits. The present EQ then added 63 there and 34 at 3. The cause is probably that the compiler inlines other functions once they have a second caller (inferred). A difference of up to 0.5% between two versions therefore says nothing about a kernel.

A stage can cost more in another block than in the slowest one. If each stage took its largest value at once, the slowest load would take 1,147 at `"s"` instead of 1,145, and the busy load 1,072 instead of 1,061. The part of CPU0 in the busy load would take 374 instead of 365. At 3, the busy load would take 886 instead of 876 and its part of CPU0 315 instead of 306. No block of the loads takes that much, because the stages need the most in different blocks.

One track costs this much, with its modulation, its three inserts, and its level and pan:

| Track in its slowest form | At `"s"` | At 3 |
| --- | --- | --- |
| 4 drum hits that replace 4 others | 261 | 227 |
| 4 synthesizer voices | 212 | 177 |
| A break slice that replaces another one | 183 | 158 |

The two slices read up to 16 lines of 64 bytes from flash in the block in which they start. If none of them is cached, these add 8 to 12 (calculated). A break track then still costs less than a synthesizer track.

The loads play breaks with the 4-bit decoder. The decoder for the 3-bit format of OD-64 costs this much by the calibrated value with the profile of the firmware, in cycles per frame and voice, without the start of a slice. `just device-cost` prints these figures after the loads. The straight line is the interpolation that the decoders had before:

| Speed of the recording | 4 bits | 3 bits | 4 bits, straight line | 3 bits, straight line |
| --- | --- | --- | --- | --- |
| 0.6 | 102 | 103 | 47 | 60 |
| 3.9 | 176 | 177 | 130 | 142 |

About 68 of these cycles belong to the loop of the filter (calculated from its instructions). It loads 16 words for each frame, which takes 32 cycles, and half of its products and additions run beside these loads. Several forms were tried, all for a speed of 0.6 with 3 bits:

| Form | Cycles per frame |
| --- | --- |
| Samples and factors of 16 bits, with a buffer that each call clears | 117 |
| Factors of 32 bits, sums of 64 bits, and a buffer without a call of `memset` or `memcpy` | 100 |
| As built: samples and factors of 32 bits, sums of 32 bits | 103 |

The form with sums of 64 bits is not used, because such multiplications beside loads can fail on the chip (Section 9 of `docs/research/hardware.md`). This is no proof of a limit in the sense of Section 5.7. The instruction for two products of 16 bits would take about 34 cycles for the 8 points (calculated from Section 2.5.12 of `docs/research/hardware.md`), but it needs assembly, which `vave-dsp` cannot hold because it is unsafe code.

With 3 bits, two slices in the slowest block, of which one starts, take a few thousand cycles more (estimated).

The loads play drum hits with a recording and a tone, and none with a drum model. The kernels `hit-*` time one hit of each model for an audio block, without its level and pan and without the kit. In the kernels with settings that move, a new hit starts in every fourth block, and `just device-cost` prints that block, because it is the slowest one. The other columns hold the blocks without a start. The calibrated values in thousands of cycles are:

| Kernel | At `"s"` | Settings that move in each tick, at `"s"` | At 3 | Settings that move, at 3 | Start, with settings that move, at 3 |
| --- | --- | --- | --- | --- | --- |
| The oscillators of a kit, for one width of the squares | 13.0 | - | 4.4 | - | - |
| `Kick`, 909 bass drum | 17.6 | 18.6 | 17.0 | 16.9 | 18.2 |
| `Snare`, 909 snare | 18.7 | 23.2 | 18.1 | 21.7 | 23.1 |
| `Metal`, 808 open hi-hat | 11.6 | 19.7 | 10.9 | 18.1 | 19.9 |
| `Metal`, 808 cymbal | 27.2 | 42.5 | 22.9 | 35.7 | 36.6 |
| `Metal`, 808 cowbell | - | 31.2 | - | 30.7 | 31.7 |
| `Clap`, 808 clap | 13.6 | 17.6 | 12.8 | 15.7 | 16.2 |

For comparison, one hit with a recording and a tone takes 27.5 at `"s"` and 26.5 at 3 in the busy load, with its level, its pan, and its part of the ring-down. Level and pan take 5.0 for a stereo signal, which is the upper limit for a hit. A kit renders the oscillators only while a hit of `Metal` sounds, once for the hi-hats and the cowbell and once for the cymbal.

The kernels `kit-*` time the kit of `vave-engine`. Four hits start in the same block and replace the four that sound, which is the slowest case. The start includes the choice of the voices in `note_on`. All settings that the table counts move in every tick. The kernels give these calibrated values in thousands of cycles, for one kit and its slowest block, without the modulation of the track:

| Kernel | Hits | Settings per hit that move in each tick | At `"s"` | At 3 |
| --- | --- | --- | --- | --- |
| `kit-models` | Cymbal and three snares | 8 | 224 | 158 |
| `kit-plain` | The same | 2 | 215 | 149 |
| `kit-recordings` | Four with a recording of 3 bits and a tone | 8 | 215, with a straight line between the samples | 188 |
| `kit-recordings-4-bit` | Four with a recording of 4 bits and a tone | 8 | 205, with a straight line between the samples | 187 |
| Hand-made hits of the loads | Four with a recording and a tone | - | 110 | 106 |

- The modulation of the track takes 24 at 3 with 8 settings per hit, and 10 with 2. An earlier build took 30 and 14, and 28 and 14 at `"s"`. Its modulators are LFOs. The loads count their own modulation.
- The kernels alone, with moving settings and with level and pan, add up to 144 at `"s"` and 124 at 3 for the cymbal and the three snares (calculated). The kit adds the reading and conversion of its settings, the starts, the ring-down, and the buffers.
- A cymbal and three snares take 30 less at 3 than four recordings of 3 bits with their tones. In the trial of Section 4.3.5 of `docs/design/engine.md`, four cymbals took 232. The build of that trial took 168 for a cymbal and three snares, and four cymbals were not timed again. The recordings themselves are only a part of what their hits take, because each hit also has an FM pair, two envelopes, and the conversion of 8 settings.
- Section 4.3.5 of `docs/design/engine.md` holds the cost of each kind of hit.

Both kits run on CPU1. The slowest load has two kits and the busy load has one. This is what they leave there of the 742 thousand cycles that CPU1 may use, if the kits of the kernels take the place of the hand-made hits (calculated before the filter of 8 points, which takes 23 more from each kit with recordings of 3 bits, 31 with 4 bits, and up to 65 from the loads on CPU1):

| Hits in each kit | Slowest load at `"s"` | Slowest load at 3 | Busy load at `"s"` | Busy load at 3 |
| --- | --- | --- | --- | --- |
| Hand-made, as in the loads | -36 | 97 | 18 | 149 |
| `kit-recordings-4-bit` | -231 | -7 | -80 | 97 |
| `kit-plain` | -251 | 8 | -90 | 105 |
| `kit-recordings` | -252 | -26 | -90 | 88 |
| `kit-models` | -270 | -10 | -99 | 96 |

- At 3, the busy load fits with every kit. The slowest load keeps 8 with `kit-plain` and lacks 7 to 26 with the others, and the work of the other core takes 34 more.
- At `"s"`, neither load fits with any of these kits.
- These rows replace only the drum hits. Section 5.6 has the load with all real parts.
- For such extremes, the budget of Section 10.1 of `docs/design/engine.md` ends the voices that were triggered least recently (OD-94). A weight for each hit inside a kit was rejected (Section 4.3.5 there).

The loads keep their hand-made hits until the engine itself becomes the load.

Before OD-62, each replaced hit was computed for 2 more blocks while it faded out. The ring-down in its place saved this much with the loads of that time, in thousands of cycles:

| Load | With the fade, at `"s"` | Saving at `"s"` | With the fade, at 3 | Saving at 3 |
| --- | --- | --- | --- | --- |
| Slowest load | 1,283 | 192 (15%) | 1,141 | 187 (16%) |
| Busy load | 1,048 | 45 (4%) | 913 | 45 (5%) |

In a trial with an earlier load, which played 2 break voices that started at once, the slowest load took 207 less at `"s"` and 199 less at 3 when replaced hits stopped at once. With the ring-down, it took 183 and 180 less. On the unit, a full load without the fade took 212 and 206 less with the kernels of commit `a9cd1b7`. The two ring-downs together therefore cost about 24 and 19 in the slowest block (calculated).

The parts of both loads, in thousands of cycles:

| Part | Slowest load at `"s"` | Slowest load at 3 | Busy load at `"s"` | Busy load at 3 |
| --- | --- | --- | --- | --- |
| Drum hits, with the ring-down | 218 | 212 | 109 | 106 |
| Synthesizers | 69 | 60 | 138 | 121 |
| Breaks | 59 | 55 | 27 | 25 |
| Modulation, with the start of the notes and the end of the replaced hits | 220 | 167 | 208 | 161 |
| EQ of 4 tracks | 219 | 173 | The same | The same |
| Reverb, and the sum of both effects and the mix | 101 | 79 | The same | The same |
| Delay | 77 | 41 | The same | The same |
| Distortion of 4 tracks | 58 | 58 | The same | The same |
| Compressor of 4 tracks | 44 | 38 | The same | The same |
| Master chain, with the limiter | 44 | 40 | The same | The same |
| Level and pan of 4 tracks | 20 | 16 | The same | The same |
| Sum of the tracks and the sends | 17 | 17 | The same | The same |

Three trials with an earlier load, in which 2 break voices started at once, show cases that cost more than those of the loads. They have only the low and the high value, and each figure is for one block:

| Case | At `"s"` | At 3 |
| --- | --- | --- |
| Modulation of the slowest load, when the parameters of every slot move | 255 to 295 | 212 to 247 |
| Reverb while its decay moves | 120 to 138 | 91 to 105 |
| Distortion of 4 tracks for a quiet passage, in which every step of the driven input is below 0.01 | 83 to 93 | 54 to 63 |

The estimate leaves out these costs, which come on top:

| Cost | Size |
| --- | --- |
| Instruction cache | A block of either load runs code from 523 to 524 lines of 64 bytes at `"s"` and 614 at 3, which is about 34 and 39 KB. If none of it is cached, the misses add 251 to 377 thousand cycles at `"s"` and 295 to 442 at 3 (calculated). This takes 480 cycles for a line, as measured for sequential code, or the 720 that the model of [MATRYOSHKA-EMU] fitted. |
| Flash reads of samples | Unknown. The estimate charges a load from flash like one from RAM. |
| Both cores at work | The model of [MATRYOSHKA-EMU] charges 0.1 cycle more for each instruction. For the slowest load, that is 52 to 55 thousand cycles for both cores together, which is about 5% (calculated). |
| Sequencer | 50,000 cycles in the median block while 4 clips play, and 684,000 in the most expensive block known, while a take records (calibrated estimate, Section 12 of `docs/design/sequencer.md`). The loads do not include it. |
| Amplitude envelopes | 12 to 20 cycles per frame for each voice at `"s"`, or 1,500 to 2,600 per block, by the calibrated value. This includes one call of `set` for each tick of 32 frames with unchanged parameters. Times that change in every tick add about 3 (estimated). A release costs the least and an attack the most. A block in which a note takes over from a level above 1 costs 23. |
| Real synthesizer voices | The voices of the loads are hand-made. They have no amplitude envelope, no glide, no mix of the two oscillators, and no gains for the level and the pan of a note. With those of `vave-engine`, a synthesizer track costs up to 52 more at 3, by the kernel `synthesizer` (Section 4.4 of `docs/design/engine.md`). At `"s"`, the slowest load would rise to 1,198 to 1,218, and the busy one to 1,167 to 1,206 (inferred). Both are over the 1,114 of both cores. Section 5.6 has the load of the real parts at 3. The hand-made loads stay as they are until the engine itself becomes the load. |
| Real channels and mixer | The channels, the sum, the calls of both effects, and the limiter of the loads are hand-made. Their levels and sends rest, they find no peaks, and they have no DC blocker. With those of `vave-engine`, the slowest load rises by at most about 73 at `"s"` and 60 at 3, if all levels, pans, sends, mutes, throws, and settings of the effects move at once (calculated, Section 8.2.3 of `docs/design/engine.md`). This comes on top of the row above. The busy load rises by at most as much. |
| Changes of inserts | Section 8.1 of `docs/design/engine.md` |
| Safety limiter | 34 cycles per frame at `"s"`, or 4,300 per block, by the calibrated value. The low and the high value are 35 and 43. A NaN in every frame raises the calibrated value to 68. |
| Note effects | Unknown |

The instruction cache has 512 lines (32 KB). If both cores share it, the lines of both count, and the code of a block fits neither at `"s"` nor at 3, so some of it is read from flash again in each block. If each core has a cache of its own, CPU0 needs up to 351 lines and CPU1 605 at 3. How much stays in the cache also depends on the number of ways, on which the sources disagree (Section 10 of `docs/research/hardware.md`), and on the other code that runs.

At `"s"`, jumps and the registers that they save take 22% of the slowest load, and a block makes 3,000 calls. With `opt-level = 3`, a block makes 2,000 calls, many of them to `exp2` and `tan`. Jumps then take 19%. The load falls by 20% if the present code is built at both levels. The results stay the same bit for bit. With the same setting for `vave-kernels`, which here stands in for the engine, the low estimate falls by another 3%, and the code of `vave-dsp-check` grows by another 25 KB.

Level 3 does not pay equally everywhere. Trials set the level for parts of the code. They ran an earlier load with the older kit, whose replaced hits faded out, and with 2 break voices that started at once:

| Code at 3 | Both cores | CPU1 | CPU0 | Lines of a block | Bytes of `vave-dsp-check` |
| --- | --- | --- | --- | --- | --- |
| None | 1,292 | 918 | 380 | 460 | 303,668 |
| Only `vave-mod` | 1,268 | 904 | 370 | 487 | 325,172 |
| Only `vave-dsp` | 1,173 | 825 | 354 | 544 | 318,448 |
| Only `vave-dsp`, without the EQ and the filter | 1,196 | 836 | 366 | 515 | 311,376 |
| Both, without the EQ and the filter | 1,175 | 825 | 356 | 537 | 332,100 |
| Both, without the EQ, the filter, and the reverb | 1,200 | 850 | 356 | 515 | 328,500 |
| Both | 1,153 | 814 | 345 | 568 | 339,104 |

- Little gain for much code: the EQ, which runs 72% more lines for 11% less time, the reverb without its converters, and the filter.
- The present EQ, which came after these trials, gains more. It takes 23% less at 3 than at `"s"`.
- No gain: the FM pair, which costs 4% more and keeps its size.
- Good gain for little code: the conversion to and from half the sample rate, the delay, the decoder, the gains, and the distortion.
- The modulation gains 14% and takes most of the growth of the image.

The best mix by the figures of these trials is level 3 for `vave-dsp` without the EQ and the filter. It keeps about 70% of the gain with 22% of the growth of the image, and a block runs 515 lines instead of 568.

On the unit, level 3 took 10% off the slowest block of the full load and 13% off that of the busy load, in RAM and without a cache (Section 2.2.2 of `docs/research/hardware.md`). The estimate gives 11 and 13% for the kernels of that run, and 20 to 23% for the present ones. The drum hit alone, with a compressed sample and a tone of 2 oscillators, got 4% slower.

A profile sets the level for each package, so the EQ and the filter would need a crate of their own. The attribute that sets it for a function is unstable, and marking the functions for size made the slowest load slower than at `"s"`, probably because the compiler no longer inlined small functions into them.

The profile of the firmware builds the sound engine at `opt-level = 3` and the crates that the table in Section 3.3 of `docs/design/device-toolchain.md` names at `"s"`. With the voices of the engine, the slowest load does not fit into both cores at `"s"`, and no saving in single kernels came close to the difference. The setting has these effects (calibrated estimates in thousands of cycles, and sizes from the linked images):

| Item | All at `"s"` | Engine at 3 |
| --- | --- | --- |
| Slowest load, at `"s"` from an earlier image | 1,145 | 958 |
| Kernel `synthesizer`, stage of the synthesizer | 144 | 116 |
| Program of `docs/design/ram-timing.md` | 277,548 bytes | 309,836 bytes |

- Recovery core: its bytes and the core hash stay the same. The dependency hash changes, because it covers the profile. The change came before the first bootstrap session, so it cost no extra session.
- Stack: the largest depths of the release build and the test build stay the same.
- 64-bit multiplies: at 3, the compiler turns a division by a constant into a multiplication with a result of 64 bits, which can fail on the chip (Section 9 of `docs/research/hardware.md`). `just check-device-dsp` found this in the delay and in the decoders. They now hide the divisor or do without the division, and new code has to do the same. Division by a power of 2 is not affected.
- Flash: at 3, `vave-dsp-check` exceeds the first limit of the linker script of `fm1`, so it uses the second one, which ends at `0xDC000` in the flash (Section 5 of `docs/design/device-toolchain.md`). The static memory of its kernels starts empty, because one that held a kernel would take 158 KB more of the flash.
- Cache: whether the larger code costs more in the cache than it saves is still open, and only the unit can show it. If it does, the best mix above is the next to measure.

### 5.6. Load From the Real Parts

The kernels `song-*` play four tracks on the engine of `vave-engine`, with the sequencer, the instruments, three inserts on each track, the channels, and the mixer. They take the place of a sum of separate kernels, which this section held before. The hand-made loads of Section 5.1 stay until the benchmark image exists, and this change is step 17 in Section 15 of `docs/design/engine.md`.

| Kernel | Tracks | Conditions |
| --- | --- | --- |
| `song-slowest` | 2 synthesizers, 2 kits | All voices are taken over in one block. All 8 modulators run, and 32 connections move parameters of the instrument, the inserts, and the channel. The mixer moves its levels and times in each block. The kits play a cymbal and three snares. Four cymbals took 64 more in each kit in an earlier build (Section 5.5). |
| `song-tracking` | As `song-slowest` | As `song-slowest`, and connections also move `Key track` of both synthesizers. It exists so that `just check-device-cost-table` compares the plan of such a track with the real engine. |
| `song-busy` | 1 sampler, 2 synthesizers, 1 kit | Each instrument has a usual patch, with 2 to 8 connections. A second beat replaces the chop, both chords, and 2 of the 4 hits. The mixer rests. |
| `song-load` | As `song-busy` | As `song-busy`, and one synthesizer fades out over two blocks and gets a whole patch in the block of the second beat |
| `song-drums` | 2 synthesizers, 2 kits | The usual patches of `song-busy`. The second beat replaces all chords and hits. |
| `song-*-cpu0` | The first two tracks | The share of CPU0 |
| `song-*-cpu1` | The other two tracks and the mixer | The share of CPU1. `song-load` and `song-tracking` have no kernels for the shares. |

The inserts of each track are a distortion, a filter, and a distortion. Each kernel plays 8 blocks after one that is not counted, because the first tick of a new patch costs more than any other. The sequencer runs outside the counted part. `just check-device-dsp` compares the digest of each kernel with the host.

The notes of `song-slowest` have the full level of 128, and those of `song-drums` a level of 64. Of 14 levels from 1 to 128, these cost the most, because a distortion computes the areas of its curve only where its driven input changes by at least 0.01 between two frames. These are the slowest blocks at some of the levels, in thousands of cycles (calibrated estimate with `just device-cost`, on 2026-12-30):

| Level | 4 | 16 | 32 | 64 | 96 | 128 |
| --- | --- | --- | --- | --- | --- | --- |
| `song-slowest` | 1,042 | 1,053 | 1,054 | 1,061 | 1,064 | 1,065 |
| `song-drums` | 893 | 905 | 911 | 916 | 915 | 916 |

Both songs played notes of level 4 before that day, because quiet notes cost more with the distortion of that time. The estimates of `song-slowest` and `song-drums` in the other tables of this section, and all their times on the unit, belong to that level. The loud notes raise the estimate by 2.2% for `song-slowest`, from 400 to 411 on CPU0 and from 642 to 654 on CPU1, and by 2.6% for `song-drums` (calculated from the stages). A comparison of an image with older answers of the unit therefore starts with this difference.

These are the calibrated estimates of the slowest block at 3, in thousands of cycles:

| Part | `song-slowest` | `song-busy` |
| --- | --- | --- |
| Synthesizer tracks | 2 x 205 | 2 x 148 |
| Drum tracks | 2 x 236 | 207 |
| Break track | - | 97 |
| Sum of the tracks | 26 | 25 |
| Delay send | 52 | 44 |
| Reverb send | 86 | 77 |
| Master level, DC blocker, and safety limiter | 14 | 14 |
| Both cores | 1,058 | 759 |
| CPU0 | 409 | 244 |
| CPU1 | 648 | 514 |

The column `largest` of `just device-cost` gives about 1 more at most for each of these kernels and parts, so nearly every part needs the most in the slowest block. The low and the high value are 1,045 to 1,204 for `song-slowest` and 749 to 869 for `song-busy`.

With the same hits, the sum of separate kernels is 1,270 for the slowest load and 989 for the busy one with a usual patch. The difference has these causes. The sums and the figures of this list come from the build before the channel moved the sends over a block, which adds 2 to the kernels and at most 4 to the sums:

- Both sums hold 28 for the EQ and the compressor of the master chain, which the engine does not have yet. With the present EQ, they take 32.
- Both sums take 57 for three hand-made inserts of a track, among them the EQ of that time, which was the dearest one. The three real inserts took 46 with loud input and 50 with quiet input in the same build.
- Without the master chain and with the real inserts, the sum for the slowest load is 1,198, and the kernel would take 1,148 with loud notes (both calculated). The separate kernels are therefore a good guide, and 4% too high.
- The sum for the busy load takes the break track with every parameter moving, which is 167. With a usual patch, it takes 107.

#### Songs With Modulators of the Track

A modulator runs once for its track (OD-230). The songs had modulators for each voice until 2026-12-30, because `vave-mod` could run them. This raised their cost above that of any project. They now have modulators of the track, and `vave-mod` can no longer run others (Section 6 of `docs/design/modulation.md`). These are the slowest blocks in thousands of cycles, estimated with the engine of that day. "Before" is the same engine with modulators for each voice:

| Song | CPU0, before | CPU0 | CPU1, before | CPU1 | Both, before | Both | Difference for both |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 272 | 263 | 530 | 517 | 802 | 781 | -2.6% |
| `song-load` | - | - | - | - | 804 | 783 | -2.7% |
| `song-drums`, at level 64 | - | 299 | - | 588 | 916 | 887 | -3.2% |
| `song-slowest`, at level 128 | 411 | 371 | 654 | 620 | 1,065 | 991 | -7.0% |

- All other figures of the songs in this section and in `docs/research/hardware.md` belong to modulators for each voice. This includes every time of a song on the unit up to 2026-12-29. A comparison of a new image with those times has to take off the differences of this table first. The unit has not run the songs in their new form.
- The full load of Section 5.5 also has modulators of the track now. The modulation takes 141 of its slowest block. Before, the whole block took 30 more.
- At level 4, `song-slowest` took 968 in place of 1,042, and `song-drums` 864 in place of 893.
- With the four shapes of the oscillators and their width, the estimates for `song-slowest` and `song-busy` stay about the same. Both songs play saws and pulses. If all voices of the two synthesizers of `song-busy` played sines, they would take about 30 more (calculated from the kernels `synthesizer-sines` and `synthesizer-plain`), which leaves the song below the 1,114 of both cores.
- In this table, `song-slowest` takes the whole 371 that CPU0 may use. Later features raised its part on CPU0 to 379. On 2026-12-31, cheaper starts of notes, fewer reads of values that all voices share, and a distortion with fewer jumps lowered it to 358, and both cores together to 965 (estimated). With the 3% of Section 5.5, 2 are left on CPU0. The work of the other core takes more than that, so the song still does not fit there (calculated).

#### Limits

CPU1 may use 742, CPU0 371, and both together 1,114. The columns "Left" include the 3% of Section 5.5 and leave out the work of the other core, which adds the last two columns:

| Load | CPU0 | CPU1 | Both | Left on CPU0 | Left on CPU1 | Other core, on CPU0 | Other core, on CPU1 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 244 | 514 | 759 | 120 | 213 | 12 | 27 |
| `song-load`, with the load on CPU0 | 248 | 514 | 764 | 115 | 213 | 13 | 27 |
| `song-drums` | 309 | 602 | 912 | 53 | 122 | 16 | 32 |
| `song-slowest` | 409 | 648 | 1,058 | -50 | 75 | 20 | 35 |
| 4 synthesizers with the conditions of `song-slowest` (calculated) | 409 | 587 | 996 | -50 | 138 | - | - |
| `song-slowest` with a break track in place of one synthesizer (calculated) | 363 | 648 | 1,011 | -2 | 75 | - | - |
| `song-slowest` with a control tick of 64 frames, OD-51 (calculated) | 361 | 601 | 962 | -1 | 124 | - | - |

- These figures come from an image whose decoders interpolated with a straight line. With the filter of 8 points, `song-busy` takes 770 with 255 on CPU0, which leaves 109 there, and `song-load` takes 774. The filter adds about 11 to the break track. The other songs have no break track, and their figures stay the same.
- `song-busy` fits on both cores by the estimate, also with the work of the other core, but the estimate leaves out the slowdown that Section 5.5 reports. If the master chain gets its EQ and compressor, 151 of the 213 are left on CPU1 after the work of the other core. The table below shows what other inserts leave.
- The load of a whole patch adds 4 to the slowest block, which is the difference between `song-load` and `song-busy`. It was 46 before most of the load moved to the end of the fade. The value for CPU0 is calculated from it. By the estimate, and without this slowdown, the song still fits, also with the load on CPU1, where 208 are then left (calculated). The loaded patch has the same kinds of inserts, so no slot crossfades.
- The end of the fade meets the first part of the load, in the block before the beat. This block takes 30 more than the same one of `song-busy`, by the counted instructions of the scratch build of this change, and stays far below that of the beat.
- A crossfade of all three slots at the load takes 71 more in a trial with an earlier build. CPU0 then has 42 left, of which the work of the other core takes 13, and CPU1 has 135 left, of which it takes 27 (calculated). A patch with other kinds of inserts costs about as much, so by the estimate its load fits on both.
- `song-drums` is ordinary music, because two drum tracks are allowed. It fits on both cores by the estimate, also with the work of the other core and in a block in which all voices are taken over at once. CPU0 then has 37 left, which leaves out the same slowdown.
- `song-slowest` does not fit. CPU0 lacks 50, and CPU1 has 75 left, of which the work of the other core takes 35. No division makes it fit, because both cores together have 24 left, and the work of the other core takes 55 on both. The longer control tick halves the modulation, which saves about 95 (calculated), and CPU0 is still over its limit. The voices have to be cut, by step 3 of Section 5.3 or by the budget of Section 10.1 of `docs/design/engine.md`.
- A busy load in which every parameter moves has no kernel. It lies between the two.
- No song changes a module in a slot. The block in which one insert changes takes up to 47 more than the block before, for a change from a distortion to an EQ (Section 8.1 of `docs/design/engine.md`).

Cache misses, reads of samples from flash, the sequencer, and note effects are not in these figures (Section 5.5). A block runs code from 1,116 lines of 64 bytes in `song-slowest` and 1,135 in `song-busy`. That is 2.2 times what the cache of 512 lines holds. The hand-made load runs 614. If each line of `song-busy` missed once, this would add 545 to 817 thousand cycles (calculated), so the calibrated value does not show that the busy song fits. Only the unit can show it. Section 5.5 says how far a build with simple sounds exceeded its calibrated value there.

#### Measurement on the Unit

On 2026-12-27, the unit timed these songs with the engine of the third image, which is slower than the present one. The code was in flash, and one core rendered both shares (Section 2.5.8 of `docs/research/hardware.md`). No song fits, not even with the free choice of a division:

| Kernel | Both cores, estimate | Both cores, slowest block (measured) | Part of the 1,114 | CPU0, part of the 371 | CPU1, part of the 742 |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | 848 | 2,392 | 2.15 | 2.12 | 2.17 |
| `song-load` | 891 | 2,596 | 2.33 | 2.57 | 2.21 |
| `song-drums` | 1,016 | 3,005 | 2.70 | 2.42 | 2.84 |
| `song-slowest` | 1,162 | 3,590 | 3.22 | 3.14 | 3.27 |

- The measured times include the interrupts, which take 16.4% and run on CPU0 only in the final firmware.
- With an older engine, which ran all inserts in each tick, the unit took 2,707, 2,862, 3,472, and 4,134 (Section 2.5.1 there).
- By the model of the cache, misses take 47 to 50% of a mean block without the interrupts (Section 2.5.9 there, calculated). For the slowest block of `song-busy`, the first model gave 0.93 times the cycles of both cores without any miss, with the interrupts (Section 2.5.2 there, calculated). A smaller cost of the misses, for example by hot code in RAM, therefore decides more than the count of instructions.
- The conclusions above and in the tables below about what fits are estimates without misses, and the measurement shows that they do not hold for code that runs from flash. The differences between two variants still show which one needs fewer instructions.

#### Code in RAM

The test build runs the busiest functions of the engine from RAM (Section 3.5 of `docs/design/device-toolchain.md`), and it has the panel scan of Section 5.2 of `docs/design/instrument.md`. The model of Section 2.5.9 of `docs/research/hardware.md` gives these figures for the slowest block, in thousands of cycles, with the interrupts (estimates). The engine of the first row is that of the third image, and the other rows have the faster loops of this section, the smaller functions of the drum kit, and an earlier list of functions. They come from before the load of a patch was spread over two blocks:

| Build | Part | `song-busy` | `song-load` | `song-drums` | `song-slowest` | Limit |
| --- | --- | --- | --- | --- | --- | --- |
| Code in flash, scan of `fm1`, engine of the third image | CPU0 | 799 | 1,001 | 887 | 1,086 | 371 |
| | CPU1 | 1,580 | 1,629 | 2,165 | 2,469 | 742 |
| | Both | 2,379 | 2,630 | 3,048 | 3,555 | 1,114 |
| Code in flash, present scan | CPU0 | 675 | 840 | 767 | 1,041 | 371 |
| | CPU1 | 1,159 | 1,213 | 1,404 | 1,604 | 742 |
| | Both | 1,834 | 2,053 | 2,172 | 2,645 | 1,114 |
| 91 KiB in RAM, present scan | CPU0 | 274 | 375 | 338 | 462 | 371 |
| | CPU1 | 551 | 555 | 627 | 697 | 742 |
| | Both | 826 | 930 | 965 | 1,159 | 1,114 |
| The same without any miss | CPU0 | 256 | 302 | 324 | 436 | 371 |
| | CPU1 | 535 | 536 | 623 | 685 | 742 |
| | Both | 791 | 838 | 947 | 1,121 | 1,114 |

- By the model, `song-busy` fits, with 0.74 times the 1,114 of both cores and the same part of each limit. `song-drums` fits too, with 0.87 times the 1,114, 0.91 times the limit of CPU0, and 0.84 times that of CPU1.
- `song-load` needed 0.84 times the 1,114, but its share of CPU0 needed 1.01 times the 371. This is closer than the error of the model, and the unit then took 1.10 times. The next part describes the change that makes it fit. `song-slowest` needs 1.04 times the 1,114 and 1.24 times what CPU0 has. Its share of CPU0 does not fit even without a miss.
- For the third image, the model is within 1.5% of the unit for both cores. For one core it is off by up to 7%, which is CPU0 in `song-slowest`, and single stages by more: the second synthesizer comes out up to 12% too low, and the short stages of the mixer too high, by up to 59% (Section 2.5.9 there). For the code in RAM, it is within 4% for both cores, and up to 8% too low for CPU0 (Section 2.5.11 there).
- The figures are for one core that does all the work alone. The cores share the cache for code, so code that both run from the flash adds misses. With the busiest code in RAM, the songs did not become slower through this (Section 2.5.13 of `docs/research/hardware.md`).
- `just ram-code-propose` chose the functions (Section 3.5 of `docs/design/device-toolchain.md`), from a build without code in RAM. The same program took another list from a build that already had code in RAM. The songs then took from 1.7% less to 4.4% more, so the list is good but not proven to be the best one.

##### Load of a Patch Over Two Blocks

On 2026-12-28, `song-load` was the only song beside `song-slowest` that did not fit on CPU0: its slowest block took 408 on the unit (Section 2.5.11 of `docs/research/hardware.md`). 120 of them came from the synthesizer that loads its patch. About 70 of this were missing lines. The model traced 49 to the control tick, which held the preparation of the targets, and 28 to the code of the track, against 4 and 11 in `song-busy`. These changes keep every bit of the sound:

- The track does most of the load at the end of the fade, one block earlier (Section 9 of `docs/design/engine.md`).
- The preparation of the targets is loops over what is in use, without copies that the compiler had unrolled.
- The values at rest are computed for each module and not for each of the 240 parameters.
- An instrument of the same kind is cleared in place. A copy of an empty one takes 2,796 bytes from the flash.
- The list for the code in RAM is new, now with the code of the track and the control tick, and without a filter, the start of a synthesizer voice, the sum of the mixer, and the end of a tick of the sampler. `just ram-code-propose` chose it, and then functions that mostly the load needs made room for the control tick.

The model gives these figures for the slowest blocks before and after, with 20 s of the time of the chip and with the interrupts (estimates):

| Song | CPU0 before | CPU0 after | CPU1 before | CPU1 after | Both before | Both after |
| --- | --- | --- | --- | --- | --- | --- |
| `song-busy` | 282 | 268 | 543 | 539 | 821 | 806 |
| `song-load` | 407 | 285 | 548 | 544 | 955 | 829 |
| `song-load`, a trial with the load one block later | 381 | 281 | 544 | 546 | 897 | 827 |
| `song-drums` | 344 | 331 | 628 | 629 | 972 | 960 |
| `song-slowest` | 453 | 435 | 685 | 686 | 1,138 | 1,121 |

- `song-load` fits on CPU0, with 0.77 times the 371. In the trial, the end of the fade meets the second beat, so the earlier work does not only move the slowest block to another one.
- The figures of one build depend on where the linker puts the code. Two images that differ only in the trial gave figures for the other songs that are up to 5 apart, so the changes of up to 2 on CPU1 say nothing.
- A load of another kind of instrument still copies an empty one. This takes about 28 more, 7 for the copy and 21 for its 44 lines of constants (calculated), so it fits too.
- The function that starts the patch after the fade would save about 12 in RAM, for 1,692 bytes. The preparation of the targets would save 8 in the block at the end of the fade, for 4,370 bytes (estimates from the misses). No room is left for them.
- On the unit, CPU0 took 279, 288, 347, and 455 for the slowest blocks of the four songs, while CPU1 worked beside it (Section 2.5.13 of `docs/research/hardware.md`). The model is 1% too low for `song-load` and 4% to 5% for the others (calculated). For one core that does everything, it is 3% to 4% too low.

##### Misses That Stay

The interrupts stay in the flash. The figures of this part and of the traced misses below come from the engine and the list before the kit was split. The present model gives this for the slowest block of each song, with USB and the recovery core (estimates):

| Build | Share of the time | Cycles of an interrupt | Missing lines in each |
| --- | --- | --- | --- |
| Code in flash, scan of `fm1` | 20.9 to 21.2% | 13,100 to 13,400 | 5.3 to 5.9 |
| Code in flash, present scan | 9.0 to 9.7% | 2,890 to 3,120, twice in a slot | 3.2 to 3.5 |
| 91 KiB in RAM, present scan | 3.9 to 4.3% | 1,240 to 1,400, twice in a slot | 0.3 to 0.6 |

- The engine in RAM no longer pushes the lines of the interrupts out, so few of them load again. In the slowest block of `song-busy`, their own misses take 7 of 890 thousand cycles.
- If all functions with a missing line in an interrupt had no miss, the songs would take 851, 911, 980, and 1,140 thousand cycles, or 2.7, 6.8, 3.5, and 6.5% less. This is an upper bound for code in RAM, because these functions include the main loop.
- Blank uses 6 lines and Read 17. The poll of USB, once in a millisecond, uses about 69. Together with the end of a sweep, the usual interrupts touch 96 lines, or 6 KiB, and the functions that hold them have about 10.5 KiB. Only 4,352 bytes are left in RAM, and CPU1 needs them.
- The rule for the recovery forbids it in any case. The poll handles the `7D` message, and the scan runs in the same interrupt, so a bad copy of either would stop the recovery.
- Fewer lines would have to come from the poll, which is mostly the USB driver of `fm1`. The bound above also holds for this. Even at the bound, `song-slowest` would not fit. `song-load` would have got room on CPU0, with 337 of the 371. It has this room now without a smaller poll.

The misses that stay were traced in the slowest block of `song-busy`, line by line, with the same caches:

| Build | Code misses | Of the interrupts | Different lines of code in the block | Misses without the lines of the interrupts | The same, if a line could lie anywhere |
| --- | --- | --- | --- | --- | --- |
| Earlier engine, 64 KiB and the drum kit without misses, old scan | 267 | 17 | 542 | 158 | 83 |
| Engine of the third image, 91 KiB, new scan | 312 | 41 | 472 | 203 | 231 |

- The first row is a trial that only the model can run. It answers why about 260 misses stayed although the busiest code was in RAM. The block uses 542 lines, and the cache holds 512. About 83 of its misses are code that the blocks before did not leave in the cache, mostly the start of notes and the main loop. About 75 are conflicts in a set, and about 109 come from the lines of the interrupts, which push out lines of the engine. Constants cause 4 misses in the cache for data.
- Both rows come from older models, and from the engine before the faster loops. The second one counts 32 more lines for each interrupt, which the present model leaves out. With the present model, engine, and list, the slowest block has 169 misses, 11 of them in the interrupts. In the second row, the renderer of the drum kit causes 192 of the 312 misses. It takes 34 KiB, more than the whole cache, so its code is gone before the next block. Conflicts in sets add nothing there. Only a smaller renderer, or room for it in RAM, removes these misses.
- The real rule by which the chip replaces lines is not known. The model assumes that the line that was used longest ago goes first.

#### Division Between the Cores

This section is about the songs of the benchmark. The firmware divides the work in another way (Section 6.1 of `docs/design/instrument.md`). In the songs, CPU0 renders its two tracks first, and CPU1 its own two and then the mixer. The kits stay on CPU1, because CPU0 has half the cycles. These alternatives were rejected:

- CPU1 runs the last insert and the channel of the tracks of CPU0. This moves about 25 for each track (calculated). `song-slowest` then has only 1 left on CPU0, and the 23 left on CPU1 are less than the work of the other core, so it fits on neither. The insert needs the parameter values of all 4 ticks of the block, so CPU0 would have to hand them over together with the sound, and the rest of the track could not run on CPU1 before CPU0 has finished it.
- The sends run on CPU0. The delay can start only after all tracks and their sum, so CPU0 would wait. The reverb does not have to wait (Section 14.1 of `docs/design/engine.md`), but CPU0 has no time left for it in `song-slowest`.
- The voices of a track are divided. The cores would have to exchange data within each tick (Section 14.1 of `docs/design/engine.md`).

On the unit, both cores together took these times for the slowest block, in thousands of cycles. The times are measured (Section 2.5.13 of `docs/research/hardware.md`), and the parts are calculated. The time of CPU1 is that of the whole block on both cores, because CPU1 finishes last:

| Song | CPU0 | Part of the 371 | CPU1 | Part of the 742 | Part of a block |
| --- | --- | --- | --- | --- | --- |
| `song-busy` | 279 | 0.75 | 553 | 0.74 | 0.59 |
| `song-load` | 288 | 0.78 | 550 | 0.74 | 0.59 |
| `song-drums` | 347 | 0.94 | 616 | 0.83 | 0.66 |
| `song-slowest` | 455 | 1.22 | 672 | 0.91 | 0.72 |

- The first three songs fit on both cores. `song-slowest` fits on CPU1 and is 83 over the limit of CPU0, although it finishes within a block.
- The estimate adds 12 to 35 for the work of the other core. The unit shows no such cost with the busiest code in RAM.
- The division stays (proposal). CPU1 finishes last in every song, so work that moves from CPU0 to CPU1 makes the block longer. CPU1 has 70 left in `song-slowest`, which is less than the 83 that CPU0 lacks. The EQ and the compressor of the master chain, about 33 by the estimate, would still fit there.
- The 371 are 40% of a block and an assumption. With 50% (464), all four songs fit, and `song-slowest` leaves 10. One drawing step of at most 20% of a block and the interrupts in the rest of the time still fit beside it, with about 270 left for the sequencer and the output (calculated). The 20% are an estimate without cache misses (Section 3.2 of `docs/design/interface-code.md`). The code that draws runs from the flash and shares the cache with CPU1, so it can slow both cores. This is therefore a proposal for question 1 in Section 8, and it needs a measurement of the sequencer, the interface, and the engine in one image. None of the figures here holds the sequencer or the drawing (question 9 in Section 4 of `docs/design/roadmap.md`).
- With the limit of 371, `song-slowest` has to lose 18% of its work on CPU0, by the order of Section 5.3 or by the plan of Section 10.1 of `docs/design/engine.md`.

#### Which Inserts Fit

This table answers for `song-busy` with division A which inserts all 4 tracks can have at once. All figures are thousands of cycles in each block, at 3. The cost is for the three slots of one track and what the inserts add to its modulation. It comes from the table in Section 8.1 of `docs/design/engine.md`, with quiet input for the distortion, which costs 3 more. "Left" is what remains on each core after both of its tracks have these inserts, the 3% of Section 5.5, and the work of the other core. A negative number is over the limit. The last of the three columns also takes off 33 for the EQ and the compressor of the master chain, which the engine does not have yet, and the work of the other core for them (calculated from separate kernels):

| Inserts of each track | Cost, still | Left on CPU0 | Left on CPU1 | With the master chain | Cost, moving | Left on CPU0 | Left on CPU1 | With the master chain |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| None | 2 | 145 | 195 | 160 | 2 | 145 | 195 | 160 |
| Only a filter | 11 | 127 | 177 | 142 | 14 | 120 | 169 | 134 |
| Only an EQ | 31 | 85 | 134 | 99 | 48 | 46 | 96 | 61 |
| Filter, compressor, gate | 26 | 95 | 144 | 110 | 34 | 77 | 126 | 91 |
| Distortion, compressor, gate | 35 | 75 | 125 | 90 | 42 | 60 | 109 | 75 |
| Distortion, filter, compressor | 37 | 70 | 120 | 85 | 45 | 52 | 102 | 67 |
| Three distortions | 54 | 32 | 82 | 47 | 61 | 18 | 68 | 33 |
| EQ, ring modulator, gate | 43 | 57 | 106 | 71 | 66 | 7 | 57 | 22 |
| EQ, filter, compressor | 48 | 47 | 97 | 62 | 72 | -4 | 45 | 10 |
| EQ, distortion, compressor | 57 | 27 | 77 | 42 | 79 | -21 | 28 | -6 |
| EQ and two distortions | 65 | 9 | 58 | 24 | 87 | -38 | 11 | -24 |
| Two EQs and a compressor | 68 | 4 | 54 | 19 | 106 | -78 | -28 | -63 |
| Two EQs and a distortion | 76 | -14 | 35 | 1 | 114 | -95 | -46 | -80 |
| Three EQs | 87 | -37 | 12 | -23 | 140 | -152 | -102 | -137 |

"Still" means that no parameter of an insert moves, and "moving" that every parameter of every insert that a modulator can move changes in each tick. The instruments keep their usual patches in both cases, and the mixer rests. The costs of the inserts and of the song come from an earlier build. In the present one, the song with its own inserts leaves 38 more on CPU0 and 66 more on CPU1 by the estimate, and Section 8.1 of `docs/design/engine.md` says how the inserts differ. The table and the counts below are not calculated again. Trial kernels played an earlier form of the song with four of these mixes, still and moving, and with none. The table lies within 4 of them for three EQs and for EQ, filter, and compressor. Mixes with a distortion get up to 15 more, because the notes of the song are loud.

- Inserts at rest: 54 of the 56 mixes fit on both cores. Three EQs, and two EQs with a distortion, are too much for CPU0.
- All inserts moving: 41 of the 56 mixes fit on both cores. All 35 without an EQ do. Of the 21 with an EQ, 6 do, and each of them has only one. An EQ with a filter and a ring modulator lacks less than 1 on CPU0, and an EQ with a compressor and a ring modulator has less than 1 left there.
- CPU1 has more room. It takes all 56 mixes at rest, and with the master chain all but three EQs. Of the moving ones it takes 50 without the master chain and 46 with it.
- The EQ decides. At rest it costs 1.6 to 4.7 times as much as another insert, and moving 2.4 to 5.6 times. An EQ whose bands move takes 18 more than one at rest, and each of them costs its core this much.
- The tracks of one core share what is left. A track with fewer inserts leaves its rest to the other one.
- `song-slowest` hardly fits on CPU0 even if neither of the two tracks there has an insert. By the savings since the build of the table, its voices and its modulation alone would leave about 18 there, and the work of the other core takes 20 (calculated).

What is left also has to pay for the sequencer, the reads from flash, and the cache misses, which are not in these figures (Section 5.5). A mix that leaves little is therefore not safe, and only the unit can show where the limit is. An insert that changes, or that enters the patch anew, adds the cost of the old one for 2 blocks, or for 4 if the new one is an EQ (Section 8.1 of `docs/design/engine.md`).

### 5.7. Proof of a Limit

The owner wants proof from anyone who says that code cannot get faster (OD-195). An agent that cannot give it goes on optimizing. The parts of the proof are a proposal. A claim that a limit is reached names all three:

1. The lower bound: the fewest operations, loads, stores, and cache misses that the result needs, at the best rate measured on the core. The claim shows the calculation and cites the measurement of each rate.
2. The time measured on the unit, beside the bound. An estimate of Section 5.5 is not enough.
3. What was tried, with the measured effect of each attempt, also of those that did not help.

If the measured time is above the bound, the claim explains the difference. A difference without an explanation means that the limit is not proven. The bound holds for one algorithm only, so the claim also says which other algorithms were considered.

### 5.8. Cases of the Third Image and for the Next One

This section lists what is missing for a proven lower bound, and what other projects claim and this one has not confirmed. Section 2.5.6 of `docs/research/hardware.md` has the rates that are known.

The gate accepts unsafe code only in files that the dependency hash covers. A case therefore keeps the hash only if it is safe Rust in `vave-kernels` or `vave-app`. Such a case depends on the compiler to emit the instruction.

These cases exist in the test build, and Section 3.2 of `docs/design/instrument.md` lists them by group. They ran on the unit on 2026-12-27, and Section 2.5.8 of `docs/research/hardware.md` has the answers:

| Case | Question | How |
| --- | --- | --- |
| Pairs | What does an integer instruction or a product cost beside a load or a store? | Loops of `Mix`, with 4 or 8 operations written out in each pass. The compiler marks 7 pairs in a pass of 8 loads with a sum. |
| Multiply-add | What does it cost in a chain, and in four chains that take turns? | `FloatSum` and `FloatSumsApart` over a buffer in RAM |
| Places | Does it matter where a loop starts? | Each loop of the second image and of `Mix` twice, at two places whose distance from a multiple of 4 bytes differs |
| Misses alone and in order | Are there two costs? | Functions and reads in both directions after other code or constants, and reads that start at another word of a line |
| Constants and code together | Do both stay in the cache? | 20 to 28 KiB of each in turn |
| Sizes near that of the cache | Which rule replaces a line? | 25 to 33 KiB in steps of 1 KiB |
| What was unexplained | Why do branches, a chain of reads, and the limiter take longer than the model? | A branch without `black_box`, a chain of 8 reads in a pass, and the limiter four times in a row |

The model of the caches gives the totals of the songs within 2%, but a drum kit or a sampler that runs again directly after itself comes out up to 12% too low, and the cause is open (Section 2.5.9 there). These cases for a next image are a proposal, and none exists. All of them keep the hash:

| Case | Question | How |
| --- | --- | --- |
| Smallest times of the stages in a row, and of the tracks with fewer parts | Does the difference come from the interrupts? | Keep the smallest time beside the mean. A track without notes or a kit without hits is shorter than the time between two interrupts, so its smallest time has none. |
| Code and constants missing at once | Does a miss cost more while the other cache waits for the flash? | Functions of which each new line reads one missing line of constants, beside the same functions with constants that are there. The songs hardly do this, but recordings in flash will. |
| Misses behind stores | Does a missing line wait until the stores to RAM are done? | Functions of which each new line stores 1 to 4 words, beside the same functions without a store |
| Misses beside a transfer | Do the display and the flash share a bus? | The cases beside a transfer with their smallest times, and with a transfer that lasts longer than the case |
| Code of the kit alone | Which part of the kit takes longer than the model says? | One hit of each drum model in a row, three times, with the smallest time |

A write-back is no case of its own. The songs change only the RAM, and no source describes the RAM as cached. The case with the stores would show a cost of that kind too.

Three questions of the earlier list cannot be answered without a new hash:

- `rep`: the compiler emits none with the present options. A disassembly of the image shows 39 of them, and all are the data of jump tables that the disassembler reads as instructions. The option `--pi32v2-rep-loops` would turn them on for the whole image, and `scripts/device-toolchain.bash`, where the options are set, is on the dependency list.
- Dual 16-bit instructions: the compiler emits none. A sum of products of 16 bits becomes two loads, a product, and an addition, and a sum with a limit becomes an addition and `sat16`.
- Two integer instructions without a load or a store: the compiler marks no such pair in the loop `TwoSums`.

Section 5.9 plans these and the other cases that change the hash.

### 5.9. Plan for the Test of CPU1

This section describes the test that answers what needs unsafe code or CPU1. Every threshold in it is a proposal.

#### Answers of the Unit

The steps have run on the unit, and Sections 4.10 and 4.11 of `docs/research/device-safety.md` describe the sessions. The other parts of this section give the design and its reasons. The answers have their figures in `docs/research/hardware.md`:

| Question | Answer | Section there |
| --- | --- | --- |
| Does CPU1 start, and does the hold stop it? | Yes | 2.6 |
| Does a reset by the watchdog stop CPU1? | Yes | 2.6 |
| Does a core reset without a hold stop it? | Not tested | - |
| Do the unit and the `7D` message work beside a CPU1 that never ends its job? | Yes | 2.6 |
| Which core takes the exception for an illegal instruction on CPU1? | CPU1 alone | 2.6 |
| How long do the songs take on both cores? | 0.59 to 0.72 of a block for the slowest one | 2.5.13 |
| Does CPU1 read shared RAM wrongly? | Not in three runs of 20 rounds of the songs. The exchange run of 60 minutes (Section 5.2) has to show it for a longer time. | 2.5.13, 2.5.14 |
| Does the reverb on CPU1 save the time that the model expects? | Yes, 8.4% to 9.7% of a block in the slowest block of each song, and no track becomes slower | 2.5.14 |
| Do both cores share the caches? | The one for code yes, the one for constants probably (inferred) | 2.5.13 |
| What do the instructions, the interrupt, and the counters of stalls show? | Cases A and B | 2.5.12 |

#### A Bootstrap Session

The steps of this test need the build of a bootstrap session on the unit (Section 7.3 of `docs/design/flash-gate.md`).

On 2026-12-27, the owner decided that the start of CPU1 does not wait for a recovery dongle and accepted the risk below (OD-199 in Section 3 of `docs/design/architecture.md`).

The build holds the code for CPU1 from the beginning, but only its commands reach it. The attestation does not cover the start of CPU1. If a step with CPU1 fails, its command is not sent again before the owner decides.

The owner has to be at the unit. The one session without the owner, which Section 5.2 of `docs/design/device-access.md` describes, was the exception, and "Without the Owner" below says what was different in it.

#### Memory That CPU1 May Use

A CPU1 that runs on through a reset meets the programs that run next. They use these areas:

| Area | User | Kind |
| --- | --- | --- |
| `0x01C02000..0x01C0A800` | M-Bootloader 3.1 | Sourced [MBOOT-SPEC], High |
| `0x01C0A800..0x01C16800` | Its updater and the unpacking of its first stage | Sourced [MBOOT-SPEC], High |
| `0x01C20000..0x01C28000` and `0x01C28000..0x01C30000` | The two places of the flash loader | Sourced [MBOOT-SPEC], High |
| `0x01C30000` | The RAM reader | Section 10 of `docs/design/flash-gate.md` |
| `0x01C00000..0x01C5BB84` | `.bss` of the test build, which the start-up code clears | Measured in the linked file on 2026-12-28 |
| `0x01C5BBA0..0x01C72E60` | Its `.data`, which the start-up code copies, and its code in RAM, which the glue copies. The code of the real worker is at the start of `.data`, which ends at `0x01C5C34C`. | The same |
| From `0x01C7FD80` | The request for download mode, the boot parameters, and the vectors | Sourced [MBOOT-SPEC], High |

A worker with its stack or its mailbox in `.bss` could therefore write into M-Bootloader or into the flash loader after a reset, and the flash loader could then write wrong data into the flash. Two workers avoid this:

| Worker | Steps | Place | Content |
| --- | --- | --- | --- |
| Small | 3 and 4 | Code at `0x01C7F600`, mailbox at `0x01C7F700`, both in RAM that no program of the table uses | A loop in assembly without a stack, a call, or an interrupt. Each pass raises a counter and stores it, the present count of TIMER4, and then the control register of TIMER4 into the mailbox. |
| Real | 5 to 8 | Code in `.cpu1.text`, which `fm1.ld` places in `.data` [BSP-CPU1]. Stacks at `0x01C7C000..0x01C7EF00` and its hand-over words directly behind them. | The loop that waits, and the jobs |

The linker assigns no RAM from `0x01C7C000` up, and the records of the project end at `0x01C7F19C`. The RAM reader answers only `0x01C7F000..0x01C7F800`. The small worker lies in this window, so the reader needs no change. An address from `0x01C7F800` up would need one.

On another FM-1 under M-Bootloader 1.2, every sampled word of `0x01C7F000..0x01C7F800` survived a core reset ([ISA-APP], measured by others). Step 1 shows first that the place of the small worker survives a reset by the watchdog. On this unit it did (Section 2.6 of `docs/research/hardware.md`).

#### Questions and Order

The order is 1, 3, 4, 5 with 6, 8, and 7. Each step has a command and a start of its own. CPU1 is released at most once in a boot, because a second release failed in all five recorded tries ([ISA-APP4], measured by others).

| Step | What happens | Goes on if | Stops if |
| --- | --- | --- | --- |
| 0 | The proofs `watchdog`, `failed-starts`, `usb-recovery`, and `keep-alive`, without CPU1 | All four succeed | One fails |
| 1 | The firmware fills `0x01C7F600..0x01C7F800` with a pattern and lets the watchdog reset the chip. The next start compares the pattern and reads `SFC_CON` and `SFC_BAUD` once each. The core reports the hold bit and the state of TIMER4 that it found. | The hold bit was set and the pattern is intact | The hold bit was clear, or the pattern is lost. Other values of the flash registers rule out step 8 only. |
| 3 | CPU0 starts the small worker, restores all registers of the start, sees the counter move, holds CPU1, and watches the counter for 10 ms. Then it stops feeding the watchdog. | The next start finds the hold bit set and the counter as it was | The worker does not start, stops before the hold, or runs on after it. Then no reset follows. Any other finding of the next start stops the test too. |
| 4 | The same without the hold | A row of the table below whose meaning is "Passed" | Any other row of that table |
| 5 | The real worker gets a job that never ends. CPU0 gives up after 100 ms, reports it, and goes on without a hold. | The unit answers for 14 s, the uptime never goes back, the fill pattern of the stacks is intact, and the counter still moves at the end | One of these is not true |
| 6 | The same command of the host sends `7D` while the job runs. In download mode, it reads the records, and the counter of the job twice, 2 s apart. | Reason 1, a hold bit that was clear before the hold and set after it, and two equal values | Anything else |
| 7, after 8 | The real worker runs an illegal instruction | CPU0 goes on and reports the fault, or the watchdog resets the chip and the next start reports it | No stored fault. If the fourth value is 1, the watchdog has reset the chip, so CPU0 alone took the exception. That answers the question of this step and needs no new build. |
| 8 | The songs on one core and on both, and then the test of the shared cache | All 90 reports arrive, without a finding of the last column | A wrong result or a job after its deadline, after which the host still collects the 90 reports. Also a damaged fill pattern, or other settings of the flash controller or the supplies |
| 9 | With the 5 V of the USB ports off, the owner switches the unit off for at least 10 s and on again | P33 register `0x12` names power-on, the count is 1, and neither the marker of the mailbox nor a result is left | Any other start |

No step has the number 2. Step 3 reports a failure of the hold before any reset. Each of steps 1, 3, and 4 needs two resets by the watchdog, the first of which begins the step.

Step 7 comes last, because its fault may stop both cores. Step 5 comes before step 8, because step 6 proves the way to download mode beside a running CPU1.

Step 9 also ends a session that stops early, and the proof `rec` and the attestation come after the steps or before them. The switch probably cuts the power, because the records in RAM were lost after a few seconds without it (inferred, Section 4.9 of `docs/research/device-safety.md`).

Steps 5 to 8 need step 4. If CPU1 can run on through a reset, the real worker has no safe place, and the session ends. The stacks and the hand-over words of the real worker lie above the place of the interrupt stack, in RAM that no program of the table above uses. The code of the worker lies above `0x01C5BBA0`, which only the start-up code of the same build uses. An unplanned reset would therefore not make the worker write into M-Bootloader or into the flash loader (calculated from the addresses). In step 8, the jobs also write to the memory of the engine in `.bss`, so this holds only for steps 5 and 7.

Three results could look better than they are, and the steps exclude them:

- The restored limits of the program counter could stop CPU1, and the hold would get the credit. CPU0 therefore checks after all restores, directly before the hold, that the counter still moves. Before a start it checks that a window for code covers `0x01C7F600..0x01C7F700`.
- A main loop that hangs resets the chip only after about 10.7 s (measured, Section 4.9 of `docs/research/device-safety.md`). Step 5 therefore watches for 14 s.
- CPU0 could have held CPU1 before the `7D` message came, and the way to download mode would then find nothing to hold. The core therefore stores the hold bit that it found. CPU0 holds CPU1 by itself only 30 s after the first status answer.

Step 5 leaves CPU1 running on purpose. Step 6 is the only exception to the rule of Section 4.2 that download mode is entered only with REC once CPU1 has run. After it, `m-flasher restart` starts the unit again.

Two groups of cases do not involve CPU1. They need step 0, and they run before step 1:

| Case | Question | New risk |
| --- | --- | --- |
| A | What do `rep`, `pfetch`, `copex`, dual 16-bit instructions, and one interrupt cost? | Assembly in the main loop |
| B | Do the counters of stalls count misses? | A write to `DBG_CON` |

All steps start only by a command of the host, and only in a test build. A build that nobody sends a command to never starts CPU1.

#### Rules for the Host

- `just unit-step NUMBER` carries out one step, and `just unit-step-unattended NUMBER` does so without the owner. Both keep the order and refuse a step before its predecessor has passed (Section 7.3 of `docs/design/flash-gate.md`).
- `just unit-measure-cores` carries out step 8 alone, outside a session, with nobody at a terminal (OD-235, Section 7.5 of `docs/design/flash-gate.md`). Step 8 plays its eight songs and, before them, about 3 s of the demo song, both without sound. The firmware needs only a count of starts of 0 for this step. The recipe does not check that the proofs or the steps before it have passed with the build on the unit.
- A step waits until the count of starts is 0. Then the host sends the command and prints the result. The firmware refuses the command while the count is not 0, because a planned reset would add to earlier ones, and the third one ends in download mode. The `7D` message of step 6 needs no count, so step 6 follows at once.
- The command sends keep-alive messages while it runs. Between two steps, less than 300 s may pass, or the core enters download mode. With the owner, the next step then refuses without a stop, and `just unit-restart` starts the unit again.
- One rule holds for every step after its command. If no answer comes for 60 s, or the unit is in download mode without a request, the step is stopped and undecided. The host sends nothing more, and it leaves a stop that refuses every later write, restart, and step. The owner switches the unit off for at least 10 s and starts it with REC held. The command prints this.
- A hold of CPU1 that failed also stops the session. The host asks for it before the command, during step 5, and after each step.
- `just unit-step` refuses to run without a terminal, inside `tmux`, and with piped input, as `flash-confirm` does. The owner types the number of the step.
- After a `7D` message, the gate writes to the flash only if the boot record is valid, holds reason 1, and has no mark of a failed hold.

#### What the Core Records

The recovery core does this for the test:

| What | Reason |
| --- | --- |
| It reads the control and the count of TIMER4 before it starts this timer. | On this unit, a reset stops the timer and keeps its count (Section 2.6 of `docs/research/hardware.md`). The count then shows when the reset came, and step 4 compares the times of CPU1 with it. |
| Directly after it has started TIMER4 and the watchdog, it reads the hold bit and the counter, waits 1 ms, and reads both again. It stores the four values, and holds CPU1 only then. | A single value cannot tell a CPU1 that stands still from one that runs |
| On the way to download mode, it holds CPU1 before its wait of 30 ms, and it stores whether the hold bit was set before. | CPU1 could write during the wait, and a hold that found nothing to hold proves nothing |
| A hold that fails sets a mark in the boot record and in the status answer. | The core goes on after a failed hold, and the gate has to learn of it |

The counter of the small worker alone could mislead. If CPU1 stopped long before the reset, its counter also stands still, and the test would seem to pass. The worker therefore stores TIMER4 in each pass, and CPU0 stores the value of its last feed. TIMER4 counts 24 MHz and wraps after 179 s (calculated).

The firmware judges the values in this order. The first row that fits counts:

| Hold bit | Counter | TIMER4 at the start | Last values of CPU1 | Meaning |
| --- | --- | --- | --- | --- |
| Clear | Moves | - | - | The reset does not stop CPU1 |
| Clear or not equal | Any other case | - | - | Unexplained |
| Set, twice | Moves | - | - | Unexplained |
| Set, twice | Stands still | - | A control register of 0 | CPU1 ran on past the reset, and something held it later |
| Set, twice | Stands still | Runs, with an old count | - | Undecided |
| Set, twice | Stands still | Stopped, less than 7 s after the last feed or before the last count of CPU1 | - | Unexplained |
| Set, twice | Stands still | Stopped, with an old count | At most 24 ticks below that count | Passed. CPU1 ran until the reset and was held when the core started. |
| Set, twice | Stands still | Stopped, with an old count | More than 24 ticks below it | Undecided, because CPU1 stopped before the reset |
| Set, twice | Stands still | A count below 7 s, which a reset has cleared | At least 7 s after the last feed | Passed, as above |
| Set, twice | Stands still | The same | From the last feed up to that time | Undecided, as above |
| Set, twice | Stands still | The same | Lower than the last feed | CPU1 ran on past the reset, or it was held before the reset |

- The bound of 24 ticks is 1 us. A pass of the worker took 1.8 ticks before it also stored the control register, so its last values are a few ticks old at most. A stop by chance in the last microsecond of 8 s is unlikely.
- The last count can be equal to the count that stayed, also when CPU1 stopped at the reset. TIMER4 takes 13 cycles for a tick, and a pass that reads it after its last tick stores the same number. For a pass of 24 cycles, this happens in up to 28% of all resets (calculated). A count alone would therefore not tell this case from a CPU1 that went on. The control register does, because a reset sets it to 0.
- On this unit, the worker without the control register gave a last count one tick below the one that stayed. The last three rows are for a chip that clears the count.

A pass does not say whether the reset or M-Bootloader held CPU1, because M-Bootloader runs in between. It also says nothing about the core reset that leads to download mode. For that way, the proof is the hold itself, in steps 3 and 6. Several projects hold CPU1 first thing at a start because a reset may leave it running ([BSP-SECOND], [BASE-SECOND], [X0X-SECOND], comments, Medium). None gives a measurement.

#### Safe Start of CPU1

The rules of Section 4.2 apply. These choices complete them:

| Point | Choice | Reason |
| --- | --- | --- |
| Place of the start | After the clock switch and `fail_start_if_told()`, before `Board::from_reset()` | The watchdog already runs, and no interrupt or audio does |
| Exceptions | The glue installs its entry in vector 1 before the start of CPU1, and again after `Board::from_reset()`, which clears the configuration of the interrupts | Without the first one, a fault of CPU1 runs into the entry of the bootloader (Section 9 of `docs/design/recovery-core.md`) |
| Mark of a command | Three words: a marker, the number of the step, and a check word. The next start removes the mark before it acts on it. | Random RAM must not start CPU1, and a start that hangs happens only once |
| Stacks | 11,264 bytes and 768 for the start and for exceptions, for the real worker only. The limit registers of CPU1 cover both, less the lowest 256 bytes. | `just check-device-stack-depth` prints the largest sum for CPU1 and fails if it does not fit (Section 5 of `docs/design/device-toolchain.md`). The RAM there is free. |
| Fill pattern | The firmware fills the stacks before the start, because nothing clears this RAM. CPU0 checks the pattern after each job. | A stack that is too small damages other data without a fault |
| Wait | 20 ms by TIMER4, and a limited number of polls | It is far below the 8 s of the watchdog |
| After each start | CPU0 restores bit 3 of `0x10008`, the entry word at `0x01C7FFF8`, and the limits of the program counter, after a success too. If CPU1 does not answer or a new fault is there, it also holds CPU1, stores the reason, and goes on with one core. | felucca-bsp, fm1-rust, and MC-1 restore the first and the last after a success, and fm1-rust also the entry word (code, High). An open gate or an old entry word could start CPU1 again. |
| Hand-over | One job at a time. Each word has one writer, `csync` stands around each access, and a check word covers the job. | felucca-bsp reports wrong reads on some units |
| Watchdog | Only CPU0 feeds it. CPU0 waits at most 100 ms for a job. After that it holds CPU1, except in step 5. | CPU1 must not hide a CPU0 that hangs |

#### Faults on CPU1

A fault of CPU1 may raise the exception on CPU0 too. A comment of felucca-bsp says so for the errors of the debug unit, because CPU1 enables no interrupt ([BSP-SECOND], comment, Medium). The handler there reads the cause at `0x01EEE244`, waits up to 200 us until CPU1 has stored its fault, holds CPU1, and returns. The causes of illegal instructions are separate for each core, at `0x01EEF0D4` for CPU0 and `0x01EEF2D4` for CPU1 ([BSP-SECOND], code, Medium). No source says which core takes the exception for an illegal instruction on CPU1.

The entry of this build reads the number of its core. On CPU1 it stores the cause, the program counter, and a mark in the mailbox, and stops. On CPU0 it stops for good. The watchdog then resets the chip after at most about 10 s, and step 7 accepts this result. The alternative is an entry on CPU0 that holds CPU1 and returns, as in felucca-bsp. It is rejected for now, because it would change the last resort of the recovery functions. On this unit, CPU1 alone took the exception for an illegal instruction, so CPU0 can go on with one core after such a fault without it. For faults that both cores share, the question stays open.

#### Failures

| Failure | `7D` and the keep-alive timer | Watchdog |
| --- | --- | --- |
| CPU1 loops for ever | They run in the service interrupt of CPU0 and do not need CPU1. The core holds CPU1 with three attempts and then enters download mode. | CPU0 stops waiting after 100 ms, so it goes on feeding |
| CPU1 faults alone | The same | The same |
| Both cores take the fault | They no longer run | It resets the chip |
| CPU1 keeps the hardware lock | The core uses no lock. The worker takes none either, and a review and the disassembly check this. | CPU0 could wait for it in `fm1`. The watchdog then resets the chip. |
| CPU1 writes into the RAM of CPU0 | Not covered. The core can lose its record or its request. | Not covered either. If CPU1 changes the marks of progress or the state of the core, or feeds the watchdog itself, the feeding goes on and no reset comes (Section 4.2). |
| The hold does not read back | The core goes on and leaves a mark. The gate then refuses to write. | It runs until the core stops it |

In the last two rows, only the owner can help, by switching the unit off and on with REC held.

#### Without the Owner

A person beside the unit can end a CPU1 that runs out of control within a minute. Without one, nobody can cut the power, because the unit has a battery. A CPU1 that runs for hours is therefore worse than one that a person stops:

- A CPU1 in an endless loop repeats the same accesses, so more time adds little.
- A CPU1 that runs through wrong addresses gets more chances to hit a register that matters, with every second. The risk of the next section grows with that time.

These limits act without a person:

| State | Limit | Longest time |
| --- | --- | --- |
| CPU0 works, and CPU1 runs on | A job of steps 7 and 8 ends with a hold when CPU0 has waited 100 ms. In step 5, which has no such hold, the host sends `7D`. | 100 ms, or about 15 s in step 5 |
| The same, and the host has stopped or is gone | The keep-alive timer. The core holds CPU1 and enters download mode. After a stop, the scripts send no keep-alive messages, so that this limit acts. | 300 s after the last message |
| CPU0 hangs | The watchdog, which only CPU0 feeds. The next start holds CPU1 before anything else of this project. After a panic of CPU0, the panic handler holds it at once. | About 10.7 s, and the time in M-Bootloader |
| The hold fails | None. The core tries it three times, goes on, and leaves a mark, and nothing is written then. | Until the owner comes, or until the battery is empty |
| CPU1 feeds the watchdog or changes the state of the core | None | The same |
| The unit hangs in the ROM or in M-Bootloader | None. The core stops the watchdog before download mode. | The same |

In download mode, the keep-alive timer and the watchdog no longer act. A CPU1 that is held there stays held, because the core reads the hold bit back. The scripts leave the 5 V off after a stop, so the battery empties at some point and ends every state (inferred). Nobody has measured how long that takes.

After a stop, the unit can be left in these states:

| Step | State after a stop | What CPU1 can reach there |
| --- | --- | --- |
| Cases A and B | The firmware runs, and after 300 s the unit is in download mode. After a fault, the watchdog has restarted it first. | It never starts |
| 1 | The same, or the unit hangs in M-Bootloader after a reset | It never starts |
| 3 | The same, with CPU1 held. If the hold fails, the small loop runs on. | Its mailbox |
| 4 | The same. If the reset does not stop CPU1, the small loop runs until the next start holds it, or for as long as M-Bootloader hangs. | Its mailbox |
| 5 and 6 | Download mode with CPU1 held. If the hold fails, the endless job runs on in RAM. | Its stack and its hand-over words, which no program of download mode uses |
| 8 | The firmware runs with CPU1 held, and then the unit is in download mode. If the hold fails, a job of the songs runs on. | The memory of the engine in `.bss`, which M-Bootloader and the flash loader use after a reset |
| 7 | Both cores have stopped, and the watchdog restarts the unit within about 10.7 s. Then as in step 1. | Nothing. It has stopped in the entry of exceptions. |

These states assume that CPU1 runs the code that it was given. After a jump to a wrong address, it can reach everything that the next section names. Step 8 is the step with the most code on CPU1, so it holds most of this risk, and step 4 has shown before it that a reset stops CPU1.

If a step stops, nobody sends anything more to the unit or restarts it until the owner is there. The gate refuses to write after a failed hold in every mode.

#### Remaining Risk for the Owner

A CPU1 that runs out of control can probably write to the registers of the flash controller and of P33. No source describes a limit for CPU1 there. In `0x01EEE244`, felucca-bsp gives bit 13 to the write limit of CPU0 and bit 11 to CPU1 ([BSP] `chip/fm1_irq.h`, `chip/fm1_guard.h`, code, Medium). CPU1 may therefore have such a limit too, but no source shows how to set it (inferred). In plain words:

- CPU1 could change or erase a part of the flash by accident. If it hits the application, the unit stays repairable through REC and M-Bootloader.
- If it hits the boot area, REC no longer works, and nothing that this project has tested brings the unit back.
- This is unlikely. Both workers are short, and they hold no address of these registers. The emulator fails on every write of CPU1 outside the places that its program needs, and `check-stack-depth` compares the instructions of the start with a fixed list. The danger is a jump to a wrong address, as after a damaged stack or a wrong read. The small worker has no stack and makes no call.
- The project has one unit and no spare. The owner accepted this: "Worst case, I'll need to buy a new fm-1".

A tested recovery dongle would reduce the damage. It puts the chip into download mode at power-on without the boot area, so the backup could be written back (Section 7.2 of `docs/design/device-access.md`). A damaged boot area would then mean a repair and not the loss of the unit. The author of the tool reports one repaired unit, and this project has not tried it. The session does not wait for it (OD-199).

The limits of the program counter do not reduce this risk. The sources show only one pair of windows, in the four registers from `0x01EEE380` to `0x01EEE38C` ([BSP] `chip/fm1_guard.h`, code, Medium). felucca-bsp has to open them before the ROM can start CPU1, so the windows probably apply to both cores (inferred). Windows that are narrow enough for the worker would stop CPU0.

#### Songs on Both Cores

Step 8 plays the four songs of Section 5.8 and a fifth one in seven ways in each of 8 rounds. A digest of each block has to be the same in all of them, so a wrong read of shared RAM shows up as a wrong block:

| Way | CPU0 | CPU1 | Times in the report |
| --- | --- | --- | --- |
| One core | Everything | Nothing | The block |
| Both cores | The first two tracks | The other two, and then the mixer, which waits for the tracks of both cores | The block, both shares, and the mixer |
| Reverb on CPU0 | The drums and the sampler, the reverb, and then the rest of the mixer | The synthesizers | The block, the tracks of each core, the reverb, and the wait of CPU0 |
| Reverb on CPU1 | The drums and the sampler, and then the rest of the mixer | The synthesizers, and then the reverb | The same |
| Fixed division | The first two tracks, and then the rest of the mixer | The other two, and then the reverb | The block |
| Kept division | What the division by the patches of the song gives it (Section 14.3 of `docs/design/engine.md`) | The rest | The block, and the number of the division |
| Moving | Other tracks in each block, in half of the blocks the reverb, and then the rest of the mixer | The other tracks, and the reverb in the other half of the blocks | Each track on each core |

The third and the fourth way divide the tracks by instrument. The fixed division is the constant `Division::FIXED`, with which the firmware renders each block (Section 6.1 of `docs/design/instrument.md`). The two differ in all five songs, because the tracks of these songs have another order than those of the firmware:

| Tracks 1 to 4 | Division by instrument, with the reverb on CPU1 | Fixed division |
| --- | --- | --- |
| Drums, sampler, and two synthesizers, as in the firmware | CPU0 has the drums and the sampler | The same |
| `song-busy` and `song-load`: sampler, two synthesizers, and drums | CPU0 has the drums and the sampler | CPU0 has the sampler and a synthesizer |
| `song-drums`, `song-slowest`, and the fifth song: two synthesizers and two kits | CPU0 has both kits | CPU0 has both synthesizers |

For the instruments of `song-busy` and `song-load`, the fourth way is therefore what the firmware does. The other three songs have two kits, which the firmware cannot have. Section 2.5.16 of `docs/research/hardware.md` has times of all of these divisions. The earlier sections have only the division by instrument.

The fourth way differs from the third one only in the place of the reverb. The third way is not that of the firmware before PROP-20, in which CPU0 ran the reverb after the wait for CPU1 and the sum. If the shared cache for code costs time, the reverb or the tracks of CPU0 take longer in the fourth way than in the third one. The emulator cannot show this, because its time counts instructions. The unit showed no such cost on 2026-12-30 with the test build of commit `504e81346`: the tracks of CPU0 took the same time to within 0.4%, and the slowest block of each song became 78 to 90 thousand cycles shorter (measured, Section 2.5.14 of `docs/research/hardware.md`).

In the last way, every track and the reverb change the core in every block, for the scheduler (Section 6.2 of `docs/design/instrument.md`). Each round takes one of the 8 pairs of opposite divisions of the tracks, and the blocks take both in turn. On CPU1, the reverb runs behind the tracks and beside the sum in turn. In 8 rounds, all 16 divisions occur in each song, and each block of each song renders each track 4 times on either core. Earlier builds had 20 rounds. With all ways of five songs, these would take too long. This is the only way in which CPU0 goes on with a track that CPU1 has rendered, and it moves each track about 140 times in each direction (calculated). Its wrong blocks also have a count of their own. The step passes only if no way has a wrong block.

The last way also gives the time of each track alone on each core, beside whatever the other core does in that block. No other way tells the two tracks of a core apart.

The fifth song, `PlayedSong::Changing`, is only for this measurement. It has two synthesizers and two drum kits with expensive patches: a steep filter, a distortion with all of its options, and an equalizer that moves, on each track. Its notes end soon, and in seven of its eight blocks some tracks start or end notes, so the dearest tracks are not the same ones from block to block. One division cannot fit all of its blocks, so the song can show whether a plan for each block is worth it. No kernel plays it.

Three more songs only compare the fixed division with the kept one, so step 8 plays each of them in three ways: on one core for the digest, with the first two tracks on CPU0 and the others with the reverb on CPU1, and with the division by the patches. They have no times of single tracks:

| Song | Tracks 1 to 4 | Notes | Question |
| --- | --- | --- | --- |
| `PlayedSong::TwoChops` | A usual drum kit, a sampler of which every parameter moves, and two usual synthesizers | Two chops with the dearest time-stretch start together. After four blocks, a third one replaces one of them, whose tail fades out. | Do two full voices of the sampler fit beside a busy song? |
| `PlayedSong::ThreeKits` | Three drum kits and a sampler with a stretched chop, all with the expensive effects of the fifth song | The first two kits play four hits and the third one a single hit. After four blocks, it is the other way round. | Is the kept division worse than the fixed one when it does not fit the notes? |
| `PlayedSong::KitWithChop` | A drum kit and a sampler with a stretched chop, both with these effects, and two usual synthesizers | Four hits and the chop start again in the same block, while both chords go on | How much does the kept division save when both dear tracks belong to CPU0? |

The time of each block starts at its tracks, so the time before the first exchange comes on top. The table of costs counts both chops of `TwoChops` (Section 14.3 of `docs/design/engine.md`), so its kept division gives the sampler and the kit to different cores.

The step takes about 50 s from the command to the last report (estimated). Three runs in a row started 55 and 50 s apart (measured). About 19 s of these are the 90 reports. `vave-unit` makes one exchange for each report, and an exchange takes about 0.21 s. In the runs of 2026-12-30 and 2026-12-31 on the Raspberry Pi 2, four exchanges for each report took about 0.84 s together (measured).

Step 8 also measures these, on CPU0:

| What | How | Purpose |
| --- | --- | --- |
| The time before the first exchange | Before the first song, the demo song plays 1,024 blocks in silence with the sounds and the division of the firmware. The time runs from the start of a block of 128 frames until CPU0 passes the job on. | What the sequencer and the changes leave for the tracks |
| 4,096 reads of RAM from 4 KiB and from 64 KiB | Each read takes a sample from another line of 64 bytes, after one pass that is not timed. Both cases run the same instructions. | Equal times show that RAM goes through no data cache of up to 32 KiB |

The demo song has no late notes, no lanes that move, and no input of the panel, so a session of a person can take longer before the exchange.

`just core-times FILE` prints the tables from the output of the step, and `just unit-measure-cores` prints them at its end. The last table compares the present division with the kept one in all eight songs. The present one is the division by instrument in the first five songs, and the fixed one in the others, whose tracks need no other order. A table before it has the fixed division for the first five songs too and decides nothing. Below the last table, the program says whether the threshold of step 5 is met (Section 6.2 of `docs/design/instrument.md`), and whether two chops at once fit into a block. If the first run is too near to a limit, two more follow, and `just core-times FIRST SECOND THIRD` decides by the median. It refuses an output from which it cannot decide, and `scripts/song-times-table --help` lists the reasons.

#### Test of the Shared Cache

Step 8 runs only under these conditions:

- `SFC_BAUD` holds the divider and `SFC_CON` the read mode and the chip-select-high field that belong to the clock after the switch. The field is expected to be 9 (Section 3.1 of `docs/design/clock-and-status.md`), and the divider 1 as in felucca-bsp ([BSP] `chip/fm1_clock.h`, code, Medium). The read mode has to be 3, 5, or 7, which are those of the three mode words of M-Bootloader. This unit has 9, 1, and 3 (Section 4.2 of `docs/research/hardware.md`). With two cores, the flash is read more densely than ever before on this unit, so an unexpected setting ends the step.
- `Board::from_reset()` has reported success in `supply_setup`. A job from the flash loads both cores at once.

The case `code(20)` runs 20 functions of 1 KiB, and `code(12)` runs 12. CPU1 takes the functions after those of CPU0, so the 40 functions that the image already has suffice. CPU0 measures with TIMER4, and CPU1 counts its passes in the same time.

| CPU1 | CPU0 runs 20 KiB | CPU0 runs 12 KiB | What it shows |
| --- | --- | --- | --- |
| Held, at the end | Yes | Yes | The value to compare with |
| Waits in RAM | Yes | Yes | What the second core costs on the bus |
| Reads RAM | Yes | Yes | The same with traffic |
| The same functions | Yes | Yes | A shared cache serves both cores from the same lines |
| Other functions, as many as CPU0 | Yes | Yes | The answer |

These results are possible:

- Two runs of 20 KiB do not fit into 32 KiB together, and two of 12 KiB do. If only the larger runs become much slower, the cores share the cache.
- If neither becomes slower, each core has its own.
- If both do, the flash or the bus is the more likely cause, and the row with the same functions tells them apart.

The effect is large enough for a clear answer. 20 KiB are 320 lines. If each missed at 484 cycles, a pass would take 155,000 cycles more (calculated), and the pass alone takes about 5,400 instructions (counted in the emulator).

Four projects write that both cores share the caches: felucca-bsp, fm1-base, X0X, and MC-1 ([BSP-SECOND], [BASE-SECOND], [X0X-SECOND], [MC1-SECOND], code, Medium). The chip has one set of registers for the caches, and the projects probably conclude it from that (inferred). This project found no measurement of it in them. The same test with `table(20)` and `table(12)` answers the question for constants. The table has only 36 KiB, so the row with other constants shares 4 KiB with CPU0 for `table(20)`. Its slowdown is therefore smaller than that of the functions.

#### What Others Do to Start CPU1

| Point | felucca-bsp, from Melodee, also used by fm1-base and Evenkeel | fm1-rust | MC-1 |
| --- | --- | --- | --- |
| When | At power-on, before the audio and the timers, with interrupts off | At the reset entry and then at the start | At the start |
| Entry | Its address in `0x01C7FFF8`. The ROM of the chip jumps there. | The same | The same |
| Registers | Bit 3 of `0x10008` set during the start, limits of the program counter open, all interrupts of CPU1 off, then bit 3 of `0x01EEE004` set and bit 1 cleared | The same | The same |
| Wait for the answer | 20 ms | 20 ms and 1,000,000 polls | Limited |
| Stack | 2,816 bytes, and 256 bytes for exceptions | Own stacks | 4,096 bytes, 512 for exceptions, and 3 guards of 32 bytes |
| Limit of the stack | `0x01EEF2D8` to `0x01EEF2E4`, 256 bytes above its end | Yes | Guards that CPU0 reads |
| Longest job | 8 ms | - | 0.5 ms |
| Fault on CPU1 | CPU1 stores it and stops. CPU0 holds CPU1 and restarts the chip, or goes on alone if the application chose that. | A reply that no longer matches | CPU0 holds CPU1 and goes on alone until the next reset |
| Wrong reads | A check word for each job. Some units read shared RAM wrongly on CPU1. | A question and an answer at the start | A sequence number and a result |

The sources are [BSP-SECOND], [BSP-CPU1], [BASE-SECOND], and [MC1-SECOND]. Melodee and X0X found that only a start at power-on works ([BSP-SECOND], comment, Medium). This agrees with the five failed attempts of Section 4.2.

#### RAM

The code in RAM of the test build ends below `0x01C76000`, and the build reserves 4,096 bytes behind it. The stacks of the real worker do not use this reserve. They lie at `0x01C7C000`, above everything that the linker assigns, where 11,264 bytes for the main program are free without moving the code.

With the measurement of Section 5.8, the code for the test fits into a package only because the test build optimizes three crates for size, none of which is timed (Section 3.3 of `docs/design/device-toolchain.md`). About 3 KB remain free.

#### Safety of the Counters of Stalls

Case B sets bits 0 to 2 of `DBG_CON` at `0x01EEE344`. This is known:

- The chip maker's names for them are `if_inv_en`, `of_inv_en`, and `ex_inv_en`. They may let an invalid fetch, operand, or execution raise an exception ([BSP] `chip/fm1_perf.h`, code, Medium).
- An FM-1 ran with the bits set at 360 MHz and counted 360,031 cycles in a millisecond [BSP-18]. The timing program set them on this unit in the ROM at 48 MHz, and no fault followed.
- Bit 18 of the same register arms the exception of the program-counter limits again ([EMU] `crates/fm1-soc`, code, High). A write must therefore keep it 0.

The worst case is an exception that the chip ignores today. The entry of the glue then stops CPU0, and the watchdog resets the chip after at most about 10 s. The register does not lie in the flash or in P33. No source says whether each reset clears it, so each start of the test build reads it once and reports it as the fourth value of the status, unless the last run stopped itself. After an exception, the value names its address and not the setting (Section 3.1 of `docs/design/instrument.md`).

The case has these parts:

1. Mask interrupts, and open the access with `0xE7` in `0x01EEE240` only if it is closed. The write toggles it, and the recovery core uses the same register.
2. Set the three bits, read them back, and restore the access and the interrupts.
3. Let the work fill the caches with interrupts on, and mask them again only from the first reading of the counters to the second. No interrupt then adds its own misses, and none waits for longer than the work takes once.
4. Run cases with a known number of misses: `lines(4)` after other constants with 64 lines, `whole(8)` after other code with 128 lines, and the loop with none.
5. Clear the three bits and bit 18 before the next message, also if a reset has left them set.

If the counter of fetches grows with 128 lines and not with the loop, it counts misses or the time for them. The ratio to the fitted cost of 484 or 746 cycles tells which.

#### Safety of Reading the Flash Controller

Step 1 reads `SFC_CON` at `0x40200` and `SFC_BAUD` at `0x40204` once each, as words, and writes neither. This is known:

- felucca-bsp and the projects that use its driver read `SFC_CON` before each erase and write, while code still runs from the flash ([BSP] `chip/fm1_flash.h`, code, High). Evenkeel reads it at each start ([EVENKEEL] `firmware/main.c`, code, High).
- Hortator reads `SFC_BAUD` ([HORTATOR-SFC], code, High). Skiff reads it for its console and not before its clock switch ([SKIFF-CONSOLE], code, High).
- No source reports an effect of a read. Bit 31 of `SFC_CON` shows a transfer, and nothing suggests that a read clears it.

The danger is a write by mistake, because a wrong value stops the execution from the flash until the next reset. These checks prevent it:

- One function with two volatile reads holds both addresses, in a file on the dependency list, and it takes no parameter.
- `flash-constants` allows exactly these two constants in exactly this function, and only when the next instruction that uses the register is a load. Every other place stays an error, and its self-test gets a case for each.
- The runner fails on every write to `0x40200..0x40400`, from both cores.

Both programs are on no hash, so a review has to look at their changes.

#### Instructions

`rep`, `pfetch`, `copex`, and dual 16-bit instructions come as assembly in one file, with a safe function for each case. The option `--pi32v2-rep-loops` stays off. It would change the code of the whole image before its effect is known, and it would also reach six short loops of the recovery core. The cases in assembly measure `rep` instead. The assembler of the pinned toolchain warns that the results of `copex` are unpredictable, which is true of two modes that no case uses ([BSP] `docs/ACCEL.md`, Medium). The case compares three results with known values.

- One `rep` runs at most 32 times, and an interrupt waits until it has finished ([EMU] `docs/isa-notes.md`, measured by that project, Medium). Evenkeel measured 14 cycles for an element of a sum of 16-bit values in a loop of the compiler and 5.5 with `rep`, and wrong sums in runs of more than 16 ([EVENKEEL] `README.md`, 0.9.3, Medium). The two limits differ.
- A `rep` with a count c of 32 or more in a register runs `(c & 31) + 1` passes and leaves the rest of c there, so a count of 32 gives one pass and leaves 31 ([EMU] `docs/isa-notes.md`, measured by that project, Medium). The compiler jumps back to the `rep` while the register is not 0, and the cases do the same.
- Each case therefore compares its result with that of safe code for the counts 1 to 32, with the service interrupt on.
- A `rep` of 32 passes with 16 cycles each delays an interrupt by 512 cycles or 1.6 us (calculated), which is little beside its period of 200 us.

The cost of one interrupt comes from times inside the handler of the service interrupt. The report holds the mean and the largest value of each of its four parts: the scan of the panel, the USB poll, the core, and the blanking of the lights.

fm1-emu does not know the sum of two products and `copex`. The runner computes these two itself and gives the result that the cases expect, so the emulator shows nothing about them (Section 5 of `docs/design/device-toolchain.md`).

#### Hashed Files

These files of the test change the dependency hash. All of them are in `scripts/recovery-dependencies.txt`.

| File | Content | Step |
| --- | --- | --- |
| `crates/vave-firmware/src/main.rs` | The place of the start, and the calls in the main loop | All |
| `crates/vave-firmware/src/retained.rs` | Every access of the glue to RAM that keeps its contents over a reset | All |
| `crates/vave-firmware/src/flash_reading.rs` | Two reads | 1, 8 |
| `crates/vave-firmware/src/small_worker.rs` | The loop in assembly and its copy into retained RAM | 3, 4 |
| `crates/vave-firmware/src/second_core.rs` | The steps, without unsafe code | 1 to 8 |
| `crates/vave-firmware/src/second_core/device.rs` | Start and hold of CPU1, and the entry, the stacks, and the jobs of the real worker | 3 to 8 |
| `crates/vave-firmware/src/exception_entry.rs`, `vector.rs` | The entry of exceptions for each core, and its place in the vectors | 3 to 8 |
| `crates/vave-firmware/src/instruction_cases.rs`, `interrupt_times.rs`, `service.rs` | The assembly, and the times of the handler | A |
| `crates/vave-firmware/src/stall_counters.rs` | `DBG_CON` and the counters | B |
| `crates/vave-firmware/src/test_commands.rs` | A command for each step | All |
| `crates/vave-recovery/src/` | The commands, the records, and the decision tables of steps 3 and 4 | All |

The recovery core also changes, with the files `main.rs`, `cpu.rs`, `download.rs`, and `registers.rs`. These files are on no hash: the cases in `vave-kernels` and `vave-app`, `flash-constants`, `stack-depth-code`, the runner, `vave-unit`, and the scripts of the gate.

#### Before the Session

1. A skeptic runs the finished build in the emulator.
2. The checks of Section 8.1 of `docs/design/device-access.md` pass, among them `just flash-check vave-firmware-test`.

The emulator runs every step and the failures that the tables name (Section 11.1 of `docs/design/recovery-core.md`).

One session covers the code in RAM, the new scan of the panel, and CPU1. These parts take about 60 minutes if nothing fails (estimated):

| Part | Minutes | Needs the owner |
| --- | --- | --- |
| The flash of the build | 8 | No, in the session without the owner |
| The proofs `watchdog`, `failed-starts`, `usb-recovery`, and `keep-alive` | 10 | No |
| The songs from RAM, before and after a reset by the watchdog (check U2 in Section 8.1 of `docs/design/instrument.md`) | 12 | No |
| The cases A and B | 3 | No |
| Steps 1, 3, and 4, with six resets by the watchdog and a wait of 30 s before each step | 5 | No, in the session without the owner |
| Steps 5, 8, and 7, with a restart from download mode | 13 | The same |
| The proof `rec` | 2 | Yes |
| The checks U1 and U3 of the panel | 10 | Yes |
| Step 9 and the attestation | 5 | Yes |

## 6. What Each Level Shows

| Level | Shows | Does not show |
| --- | --- | --- |
| Host | Section 3.3, the statistics, and the record format | Target code |
| Emulator | Equal digests, all commands and records, slices within the limits, silence, no flash write, and recovery during a run | Speed, caches, misread RAM, the multiply fault, and exact FFT results. Its times are never reported as results (RT-10), and the figures of Section 5.5 are estimates. The runner can run a program on CPU1. It rejects an image that starts CPU1 unless a check allows the start, and only the scenarios of the test of CPU1 do. |
| Unit | Times, both cores under load, flash speed, and the arithmetic of the chip | Other units |

## 7. Parts for Parallel Work

Part A is merged first. It fixes the interfaces and gives each kernel its own source and test file, so parts B to F edit no `lib.rs`, no list of kernels, no manifest, and no file on the dependency list. Its hooks of Section 4.1 are a separate change that follows the first bootstrap session, and parts B to F do not wait for it. Parts B to K run side by side.

| Part | Content | Files |
| --- | --- | --- |
| A | Parameters, `tan`, `log2`, test helpers, kernel list, records, and the hooks of Section 4.1 | Shared files of the three crates |
| B to F | Oscillator and FM pair, filter and EQ, distortion and compressor, delay and reverb, decoder with a test encoder | The three files of Section 3.4 for each kernel |
| G, H, I | CPU1 worker and mailbox, timing with filler, statistics, and long runs, FFT driver | `cpu1.rs`, `timing.rs`, and `fft.rs` in `benchmark/`, and for H one new module in `vave-kernels` with the statistics and the input signals |
| J, K | Emulator scenarios, and the command of the host tool, which needs `vave-unit` | One new file in the runner, one in `vave-unit` |
| L, M | Modulation cases, which need `vave-mod`. Then the full load, which needs all other parts, the runs on the unit after the bootstrap session of the benchmark, and the results. | One file each in `vave-kernels`, and the research document |

## 8. Open Questions

1. Does the owner accept 40% for rendering on CPU0, or the 50% that Section 5.6 proposes, and the longer control tick as the first cut? (Owner)
2. Does a core reset stop a CPU1 that nobody holds? A reset by the watchdog does. The watchdog and the `7D` message work while CPU1 runs, and the keep-alive timer was not tried then (Section 5.9).
3. How long does the battery last? The long runs take 4 hours, so the exchange run and the multiply run have commands of their own.
4. Does the distortion need a compensation in the treble? Its antialiasing dampens quiet signals by 0.6 dB at 5 kHz and by 2.4 dB at 10 kHz (calculated). The first listening test decides. (Owner)

## 9. Security Considerations

The threat is a faulty build, and physical access is out of scope. USB messages and sample data are untrusted input. Commands carry no address, length, or other data, so they cannot make the image read or write flash. Records hold no identifier of the unit.

Unsafe code stays in `vave-firmware`, for CPU1, the mailbox, and the FFT unit. Each register needs a source (HW-2). The FFT unit writes to RAM by address, so its driver uses only fixed buffers. If both cores hang, the watchdog resets the unit. The recovery core holds CPU1 before it asks for download mode, and goes on if the hold does not read back. CPU1 can still defeat this, for example when it feeds the watchdog through P33, reports progress for CPU0, or overwrites the request after a failed hold. The rules of Section 4.2 forbid each of these, but nothing in the hardware enforces them, because CPU1 can write to all RAM that CPU0 uses. A reset by the watchdog stops CPU1 on this unit, and a core reset without a hold is untested. CPU1 can probably also write to the flash controller, which Section 5.9 describes as the remaining risk for the owner.

## 10. References

- All pages were read on 2026-12-22 unless an entry says otherwise.
- [ADAA] Parker, Zavalishin, Le Bivic, "Reducing the aliasing of nonlinear waveshaping using continuous-time convolution", DAFx-16, 2016, <https://dafx16.vut.cz/dafxpapers/20-DAFx-16_paper_41-PN.pdf>.
- [BASE-SECOND] fm1-base, `docs/SECOND-CORE.md` and `device/cpu2.c`, at a40f9e8, read on 2026-12-27, <https://github.com/charlesvestal/fm1-base>.
- [BLEP] Valimaki, Pekonen, Nam, "Perceptually informed synthesis of bandlimited classical waveforms using integrated polynomial interpolation", JASA 131(1), 2012, <https://doi.org/10.1121/1.3651227>. Not accessible, so its text was not read.
- [BSP-CPU1] fm1-rust, `fm1/src/cpu1.rs`, `fm1/src/cpu1/boot.rs`, `fm1/runtime/fm1.ld`, `fm1/README.md`, and the example `rticx-cpu1-audio`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [BSP] felucca-bsp, at 5e54988, read on 2026-12-27, <https://github.com/hugelton/felucca-bsp>.
- [BSP-18] felucca-bsp, issue 18, read on 2026-12-27, <https://github.com/hugelton/felucca-bsp/issues/18>.
- [BSP-SECOND] felucca-bsp, `chip/fm1_cpu1.h`, `chip/fm1_cpu1.S`, `chip/fm1_cpu1_stop.h`, and `chip/fm1_irq.h`, at 5e54988, read on 2026-12-27, <https://github.com/hugelton/felucca-bsp>.
- [COMP] Giannoulis, Massberg, Reiss, "Digital Dynamic Range Compressor Design - A Tutorial and Analysis", JAES 60(6), 2012, <https://web.archive.org/web/20240119011141/https://www.eecs.qmul.ac.uk/~josh/documents/2012/GiannoulisMassbergReiss-dynamicrangecompression-JAES2012.pdf>.
- [COOKBOOK] Bristow-Johnson, "Audio EQ Cookbook", W3C Note, 2021-06-08, <https://www.w3.org/TR/audio-eq-cookbook/>.
- [EMU] fm1-emu, `docs/isa-notes.md` and `crates/fm1-soc/src/lib.rs`, at 80943d6, read on 2026-12-27, <https://github.com/joakimeriksson/fm1-emu>.
- [EVENKEEL] Evenkeel, `README.md` and `firmware/main.c`, at 0d94e78, read on 2026-12-27, <https://github.com/BestChickCorea/evenkeel-fm1>.
- [FM] Chowning, "The Synthesis of Complex Audio Spectra by Means of Frequency Modulation", JAES 21(7), 1973, <https://web.eecs.umich.edu/~fessler/course/100/misc/chowning-73-tso.pdf>.
- [HORTATOR-SFC] Hortator, `firmware/hal/fm1_ble_hal.h`, read on 2026-12-27, <https://github.com/DeadActive/hortator>.
- [IMA] IMA, "Recommended Practices for Enhancing Digital Audio Compatibility in Multimedia Systems", 1992-10-21, <http://www.cs.columbia.edu/~hgs/audio/dvi/IMA_ADPCM.pdf>.
- [ISA-APP] pi32v2-isa, `hw/fm1-2026-10-24-app/README.md`, 2026-10-24, <https://github.com/jvitkauskas/pi32v2-isa>.
- [ISA-APP4] pi32v2-isa, `hw/fm1-2026-10-24-app4/README.md`, at 705af5e, <https://github.com/jvitkauskas/pi32v2-isa>.
- [MATRYOSHKA] matryoshka, `docs/measurements/2026-11-16-fpu.md`, 2026-11-16, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MATRYOSHKA-EMU] matryoshka, "The timing model" in `docs/EMULATOR.md`, and `tools/emu/timing.txt`, at b890d2e, read on 2026-12-23, <https://github.com/glvno/matryoshka>.
- [MC1-SECOND] MC-1, `docs/DUAL_CORE.md` and `firmware/hal/fm1_cpu1.h`, at 10a2240, read on 2026-12-27, <https://github.com/dspaudio/mc-1>.
- [MBOOT-SPEC] M-Bootloader 3.1, `docs/SPEC.md`, the memory map in Section 2 and the flash loader in Section 10, at 6e6aeaa, read on 2026-12-27, <https://github.com/jvitkauskas/m-bootloader>.
- [PLATE] Dattorro, "Effect Design, Part 1: Reverberator and Other Filters", JAES 45(9), 1997, <https://ccrma.stanford.edu/~dattorro/EffectDesignPart1.pdf>.
- [RIFF] Microsoft, "New Multimedia Data Types and Data Techniques", 1994-04-15, <https://www.mmsp.ece.mcgill.ca/Documents/AudioFormats/WAVE/Docs/RIFFNEW.pdf>.
- [SKIFF-CONSOLE] Skiff, `firmware/src/console.c`, at 8df2d05, read on 2026-12-27, <https://github.com/illuminus5/skiff>.
- [STMLIB] Gillet, stmlib, `dsp/polyblep.h`, 2017, MIT, <https://raw.githubusercontent.com/pichenettes/stmlib/master/dsp/polyblep.h>.
- [SVF] Simper, "Solving the continuous SVF equations using trapezoidal integration and equivalent currents", 2013, updated 2016, <https://web.archive.org/web/20250105215829/https://cytomic.com/files/dsp/SvfLinearTrapOptimised2.pdf>.
- [X0X-SECOND] X0X, `docs/plans/2026-10-04-dual-core-and-clock.md` and `firmware/hal/fm1_cpu1.h`, at ce13c53, read on 2026-12-27, <https://github.com/charlesvestal/fm1-x0x>.
