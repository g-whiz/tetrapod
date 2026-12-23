# Benchmark

| Field | Value |
| --- | --- |
| Status | Draft |
| Date | 2026-12-23 |
| Applies to | Milestone M4: the first DSP code of `vave-dsp`, the benchmark image, and the decisions that its results settle |

## Abstract

The benchmark measures what the sound engine costs on both cores of the unit. Its kernels are the first reusable DSP code of the firmware, from an oscillator to a reverb. A silent image times them and sends the results over USB, so an agent collects them without a person. This document specifies the kernels with their tests, the image, the report, and the rule that turns each result into a decision.

## 1. Introduction

Everything here is a proposal, except where it cites an owner decision. Section 4 of `docs/design/roadmap.md` asks the questions. OD and PROP numbers refer to `docs/design/architecture.md`, SAFE numbers to `docs/design/device-access.md`, and RT and HW numbers to `docs/rust-coding-standards.md`. The firmware sets 320 MHz at start-up (`docs/design/clock-and-status.md`). `docs/design/flash-gate.md` describes the planned gate and the planned host tool `vave-unit`, which this design extends. The benchmark never writes flash.

## 2. Terminology

- block (128 frames), control tick, insert: As in Section 2 of `docs/design/architecture.md`.
- kernel: A DSP component that the benchmark times. The functions of `vave-kernels`, which `docs/design/device-toolchain.md` also calls kernels, run these components.
- case: One kernel or load with one setting, core, cache state, and activity of the other core.
- timer tick: One count of TIMER4, which runs at 24 MHz. At 320 MHz it is 13.33 CPU cycles (calculated).

## 3. Kernels

### 3.1. Common Rules

- Audio and parameters are `f32` (PROP-7), because the chip adds and multiplies `f32` in about 2 cycles and divides in 3 to 4, and no CPU SIMD is documented (Section 2 of `docs/research/hardware.md`). Phases are `u32`, the decoder uses 32-bit integers, and delay memory holds 16-bit samples to save RAM. No kernel uses `f64` or a 64-bit multiply.
- A kernel processes slices of 1 to 128 frames in place, because control ticks and note events split a block. Inserts take one slice per stereo channel. Parameters are newtypes that refuse NaN and values out of range. The caller lends the delay memory.
- `core` has no `tan`, `exp2`, or `log2` for `f32`, so `vave-dsp` gets its own. Their relative error is at most 0.00001 for `exp2` and 0.0001 for `tan` up to 20 kHz, and the absolute error of `log2` at most 0.0001. `docs/design/modulation.md` plans the same `exp2`, and `vave-dsp` holds the only one. The distortion, the compressor, and the EQ turn decibels into a factor through its `decibels_to_gain`, and the reverb needs `exp2` for its decay time.

### 3.2. Algorithms

All kernels are written from the cited descriptions, and no code is copied. The state is a limit for one instance, without the memory that the caller lends. An interface marked "stereo" is `process(&mut self, left: &mut [f32], right: &mut [f32])`. Section 3.4 lists the parameters.

| Kernel | Algorithm | State | Interface |
| --- | --- | --- | --- |
| Oscillator | Saw and pulse with a two-sample polynomial correction at each step (PolyBLEP) [BLEP] [STMLIB] | 32 bytes | `render(&mut self, shape: Shape, output: &mut [f32])` |
| Filter | State-variable filter with trapezoidal integration, and low, band, and high outputs [SVF] | 64 bytes | Stereo |
| Distortion | Soft clip x - 4x^3/27 up to x = 1.5, and 1 beyond, with first-order antiderivative antialiasing [ADAA]. Below an input step of 0.01 it uses the curve at the midpoint. | 48 bytes | Stereo |
| Compressor | Feedforward, with a soft knee and smoothing in decibels [COMP]. The channels share one gain, computed every 8 frames and ramped. | 64 bytes | Stereo |
| EQ | Low shelf, two peaks, and high shelf, as biquads with the responses of [COOKBOOK]. They use sums of its coefficients, because the rounded coefficients miss the limit of Section 3.3 at 40 Hz. | 160 bytes | Stereo |
| Delay | 16-bit line at half the rate, with a half-band filter, interpolation from 8 points, and feedback | 128 bytes | Stereo, plus `line: &mut [i16]` |
| Reverb | Four all-pass diffusers into a recirculating tank [PLATE], 16-bit at half the rate | 256 bytes, and at most 32 KiB lent | As the delay |
| Decoder | 4-bit mono IMA ADPCM [IMA] in 256-byte blocks of 505 samples [RIFF], with linear interpolation | 32 bytes | `render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError>` |
| FM pair | Phase modulation of one sine by another, with feedback, on `sine` of `vave-dsp` [FM] | 48 bytes | `render(&mut self, output: &mut [f32])` |
| Modulation | `TrackModulation` of the crate `vave-mod` | `docs/design/modulation.md` | The same |

The filter computes its coefficients for groups of 8 frames, and only while a parameter moves. An output that does not change has a loop of its own, which leaves out the mix of the three outputs. `process_mono` filters one channel, so a voice pays for one channel only.

The FM pair rounds its phase shift to 1/2,097,152 of a turn, which moves the phase by at most 0.0000015 radians (calculated). The error of `sine` stays below 0.000001.

[PLATE] gives its delay lengths for 29,761 Hz. At 22.05 kHz they take 32.5 KiB (Section 4 of `docs/research/feasibility.md`), so the reverb shortens them by 2% to fit the 32 KiB of the architecture. It gives each delay and each output a loss for its length instead of four decay factors, because a short decay would otherwise not lower the first 150 ms.

This project calculated the half-band filter of the delay and the reverb. It is an elliptic low-pass filter of the ninth order with 60 dB of attenuation from 12,540 Hz. Its passband ripple and its edge are chosen so that all poles lie on the imaginary axis. The filter then splits into two chains of all-pass sections at the lower rate, and the coefficient of each section is the squared magnitude of a pair of poles. The weights of the interpolation come from a linear program that minimizes the largest error up to 8,000 Hz while no gain exceeds 0.01 dB.

Both lines hold samples in a logarithmic 16-bit format with 2,048 steps in each octave down to -84 dBFS, equal steps below, and a largest sample of 4. Linear 16-bit samples rounded towards 0, as [PLATE] recommends, made a quiet sound decay too fast: a sine at -40 dBFS took 5 s instead of 10 s (measured on the host). The format rounds to the nearest step above -84 dBFS, where the loss of each feedback path is larger than the rounding, and towards 0 below, so the sound still ends in exact silence.

The delay line clips at 4 times the full scale, which is +12 dBFS. The output of the reverb is not limited. Full-scale noise at the longest decay gave a peak of 3.1 (measured on the host), so the caller has to scale the send or the output of the reverb.

The decoder reads one code byte with its two samples at a time, because decoding a whole ADPCM block at once would make one audio block cost more than the next (RT-6). It stores its place and the last three samples and has no buffer. A table of 4 KiB in flash gives the step and the next index for each code, so no code needs a branch or a multiplication. The decoder plays at up to 4 times the speed, so it reads at most 512 samples per audio block. A slice that starts inside an ADPCM block adds up to 504 samples to its first audio block, because an ADPCM block can only be decoded from its start.

WaveGraph's effects use Q23, and its sampler uses 64-byte blocks, so it is a model here and not a dependency. Its licence, and that of the STM32F modules of Mutable Instruments, would allow reuse (Section 2 of `docs/research/prior-art.md`). `audio-codec-algorithms` is a development dependency for the tests only, under Apache-2.0, one of its two licences. It reads the block format of [RIFF], but it limits a step index above 88 where the decoder returns an error.

### 3.3. Host Tests

The sample rate is 44,117.647 Hz, and references are computed in `f64`. The limits are targets of this project, and nobody loosens one without reporting it.

The test profile optimizes `vave-dsp`, because some tests run minutes of sound. Checks for overflow stay on, and the optimization does not change the results of `f32` arithmetic.

| Kernel | Acceptance limits |
| --- | --- |
| Oscillator | Saw near 1,000 Hz: harmonics up to 5 kHz within 0.5 dB of 1/n, and aliases below the fundamental by at least 60 dB up to 5 kHz and 50 dB up to 10 kHz (calculated from the sinc^2 response of the correction) |
| Filter | Within 0.1 dB of the analytic response above -60 dB, from 20 Hz to 18 kHz, for cutoffs of 100 Hz, 1 kHz, and 8 kHz and Q of 0.5, 2, and 20. For a 440 Hz sine and a cutoff that moves on every control tick, everything from 2 kHz up is at least 60 dB below the sine. |
| Distortion | A small signal keeps its level to 0.1 dB up to 1 kHz. Above, the antialiasing takes treble away: 0.6 dB at 5 kHz and 2.4 dB at 10 kHz, each to 0.1 dB. For a 1,245 Hz sine at 20 dB of drive, the aliases below 10 kHz have at least 10 dB less power than with the plain curve. |
| Compressor | Within 0.1 dB of the static curve of [COMP] for constant inputs from -60 to 0 dBFS, and attack and release times within 5%. The limit applies to the time constant. The gain follows in groups of 8 frames, which may add up to 7 frames (0.16 ms, calculated). |
| EQ | Within 0.1 dB of the analytic response from 20 Hz to 18 kHz, for bands from 40 Hz, Q up to 4, and gains of -18, 0, and 18 dB |
| Delay, reverb | An impulse returns from the delay at the set frame. A repeat at any time, also between two frames, loses at most 1 dB at 8 kHz. For a 1 kHz sine at -6, -26, and -40 dBFS, the level after 30 repeats at a feedback of 0.9 is within 5% of the set fall in decibels, and the decay time of the reverb is within 20% of the setting. After 60 s of noise at the longest decay, the output is finite and then falls to exactly 0. |
| Decoder | Equal to `audio-codec-algorithms`. At least 20 dB signal-to-noise ratio for an encoded 1 kHz sine at -6 dBFS. Truncated data and a step index above 88 return an error. |
| FM pair | Carrier and five sidebands within 0.1 dB of the Bessel functions for indices 0.5, 2, and 5, above -60 dB |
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

### 3.4. Parameters and New Kernels

Each kernel has a public module in `vave-dsp`, such as `vave_dsp::filter`, which holds its parameter types and the kernel. `Frequency` is shared and lies at the root of the crate. The API documentation of each type states its range. A kernel type exists only once it works, because an empty one would look finished.

The constructor `new` takes the parameters in the order of this table. A function `set` takes the same ones and keeps the state, so a change goes on from the current sound. Where a jump would click, the kernel ramps it (RT-8).

| Module | Type | Parameters of `new` and `set` |
| --- | --- | --- |
| `oscillator` | `Oscillator` | `Frequency`. The shape is an argument of `render`. |
| `filter` | `Filter` | `Output`, `Cutoff`, `Resonance` |
| `distortion` | `Distortion` | `Drive` |
| `compressor` | `Compressor` | `Threshold`, `Ratio`, `Knee`, `Attack`, `Release`, `Makeup` |
| `eq` | `Eq` | `Shelf` (low), `Peak`, `Peak`, `Shelf` (high) |
| `delay` | `Delay` | `Time`, `Feedback` |
| `reverb` | `Reverb` | `Decay` |
| `decoder` | `Decoder` | `Speed` |
| `fm` | `FmPair` | `Frequency`, `Ratio`, `Index`, `Feedback` |

`Oscillator` and `FmPair` also have a function `add`, which adds to the output instead of replacing it. `StereoGain`, at the root of the crate, sets the level and the pan of a signal in one pass and ramps both over 32 frames. A voice can therefore stay in one channel until its last step and needs no buffer for each generator.

The delay and the reverb are sends, so they give only the delayed sound. Their caller clears the line before the first call and lends the same one to each call. The two channels share it. The delay time is limited to what the line holds. A line of the delay below 72 samples cannot hold the shortest time of 64 frames, so it gives silence. After the last sample, the decoder gives silence.

A new kernel changes four files, whose names are the same as that of its module:

1. `crates/vave-dsp/src/<module>.rs` gets the kernel type.
2. `crates/vave-dsp/tests/dsp/<module>.rs` gets the acceptance tests of Section 3.3.
3. `crates/vave-kernels/src/dsp/<module>.rs` gets an entry in `KERNELS` for each setting, made with `Kernel::from_blocks` from a function that sets the kernel up and hands it to `drive`. This puts it into `Kernel::ALL`. Its parameters go through `black_box`, so the compiler cannot compute the result in advance.
4. `crates/vave-kernels/tests/kernels/dsp/<module>.rs` gets the name, the number of results, and their digest for each entry. The failing test `every_kernel_emits_its_known_results` prints them.

`just test-host` and `just check-device-dsp` then cover the kernel without another edit.

## 4. Benchmark Image

### 4.1. Build

The image is a test build of `vave-firmware` with a new Cargo feature `benchmark`, which turns on `recovery-test`. It keeps the recovery core, the status message, and the silent output (SAFE-20), and links no flash code. M4 therefore needs no audible build and no safety limiter.

The kernel list, statistics, and record format are portable code in `vave-kernels`, so the host computes the expected digests from the same source. `Kernel::blocks` gives a kernel that its caller runs block by block, so the image times the code that `just check-device-dsp` compares.

The caller lends 32 KiB of delay memory from a static, because the main stack holds 8 KiB and lies above that of the interrupts. The state of the kernel lives only until the caller returns, so on CPU0 the caller does the work of the main loop between slices (Section 4.4). Hardware code goes into `crates/vave-firmware/src/benchmark/`.

The first bootstrap session does not wait for the benchmark. It uses the recovery test build as it is now, because its results on the clock, the watchdog, and the RAM that is kept over a reset shape the benchmark. The benchmark then needs a second session, because it changes files on the dependency list of the recovery core.

All of the following is merged as one change, so that later kernels need no further session:

- `main.rs` starts CPU1 and calls one function of the benchmark.
- `service.rs` sends the records from a buffer. The file of that buffer joins the list, because `scripts/recovery-hashes` refuses a listed file that uses an unlisted module.
- `image.ld` and `scripts/device-build` get the new images.
- The manifest of `vave-firmware` gets the feature `benchmark`, which turns on `cpu1-probe` of `fm1`. The dependency hash covers the features too.

None of these files names a single kernel. A new kernel changes only `vave-dsp` and `vave-kernels`, which are not on the list.

`docs/design/flash-gate.md` accepts two image names, and the names of the benchmark images have to be added there. A portable crate cannot place a function in RAM, because that attribute counts as unsafe code. The linker script is therefore to place the kernels in flash for one image and in RAM for a second.

### 4.2. CPU1

fm1-rust offers a start of CPU1 in its feature `cpu1-probe`, which this project does not enable today [BSP-CPU1]. `start()` releases a fixed worker in RAM and waits at most 20 ms for its answer. The worker has a stack of 1,024 bytes, keeps interrupts masked, and never enters a critical section, which would park it. An example exchanges audio jobs on separate 32-byte lines with `csync` barriers. The project reports nine successful starts on one unit and names no CPU clock.

The source shows three facts that affect the recovery functions [BSP-CPU1]:

- Order: `start()` is documented to run with interrupts masked, before TIMER4 and the board are set up. It resets TIMER4 and leaves it stopped. The recovery core has already started that timer.
- Exception vector: both cores share vector 1. `start()` puts its own entry there and leaves it while the worker runs. The glue of this project later replaces it.
- Bus dividers: `start()` sets bit 3 of `0x10008` and then restores the old value. Section 5.2 of `docs/design/clock-and-status.md` does not allow this write yet.

The proposed place is between the clock switch and `Board::from_reset()`, which starts TIMER4 again. Nothing may wait on TIMER4 between the two calls. `healthy()` may miss a fault on CPU1 after the glue has replaced the vector, so CPU0 puts a time limit on every job.

The start of CPU1 must not weaken a recovery function. Before any flash of an image that starts CPU1, reading the source and running the emulator have to show that the order, the shared vector, and the write to `0x10008` leave every recovery function working. Without that answer, no such image is flashed.

It is unknown whether CPU1 starts under M-Bootloader 3.1 at 320 MHz, whether each core has its own caches, and whether the memory order between the cores suffices. If CPU1 does not start, the image runs the cases of CPU0 and reports the reason.

### 4.3. Measurement

The firmware plays blocks of 256 frames today, and the architecture proposes 128 (PROP-1). The benchmark measures 128 frames, and also 256 for comparison if that costs little.

Both cores can read TIMER4, so a case times single blocks with it and subtracts an empty case. It first runs 64 blocks without timing them, and then reports the smallest, median, and largest time of 1,024 blocks. The median is the smallest time that half of the blocks did not exceed. A timer tick is 0.7% of a kernel that takes 2,000 cycles (calculated). The service interrupt stays on, and a case of its own measures what it adds on CPU0.

TIMER4 is the base method. fm1-rust offers no cycle counter, but the core has one, with counters of stalls for fetches, reads, and writes (Section 8 of `docs/research/hardware.md`). They would show how much of a time is waiting for memory. They run only while bits 0 to 2 of `DBG_CON` are set, and nobody knows whether that is safe while the firmware runs, because the bits may arm fault exceptions. They are therefore proposed as an extra measurement, which needs a safety check of its own first.

| Axis | Values |
| --- | --- |
| Core, placement | CPU0 or CPU1, with the kernels in flash or in RAM |
| Input | Full scale, silence, and a decaying tail (RT-6) |
| Cache | Warm: the block before ran the same code. Cold: 64 KiB each of filler code and filler data ran in between, because fm1-rust has no public function that empties the caches. A control case with half the filler must give the same time, or 64 KiB is not enough. |
| Other core | Idle, full load (Section 5.1), or random reads of 64-byte lines from flash |

The list of cases is `vave_kernels::cases`, which the image and the host tool share. The number of a case is its place in the list of the commit, and record 0 names the commit. Not every combination has a case:

- The control case and the work of the other core run with noise only.
- Kernels of the full load and of the modulation make their own input, so they count as full scale.
- `load-cpu0` and `load-cpu1` are the shares of Section 5.1, and each has cases on its core only.
- `load` beside the full load means that both cores share it. Its result is that of one core.
- The modulation has no case beside the full load, because it uses the same memory.

Two more groups of cases settle what Section 2.1 of `docs/research/hardware.md` leaves open:

- One branch that repeats in a loop, with taken, alternating, and random patterns. Equal costs mean that the core predicts no branch.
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

The full load renders 4 tracks: 2 break voices, 8 drum hits, and twice 4 synthesizer voices of 2 oscillators and a filter. It adds the modulation of these 18 voices, a distortion, a compressor, and an EQ on each track, both sends, and an EQ and two compressors as the master chain. One of these compressors stands in for the limiter. It runs with a cold cache, flash reads, and all notes starting in one control tick.

`vave_kernels::load` holds this load. The modulation gives every parameter that it reaches a target on each control tick. Some targets, such as those from a step pattern, often repeat, and their ramps then rest. All notes start again every 4 blocks. The start of a break voice decodes a whole ADPCM block. Amplitude envelopes, note effects, and the sequencer are missing.

The proposed split gives the track with the break voices to CPU0. CPU1 renders the other three tracks and then runs the sends and the master chain, once all tracks are ready. The tracks share no state, so the result does not depend on the split.

The rules use the largest time, because the slowest block decides. A block has about 928,000 cycles at 320 MHz, and the 80% of PROP-5 are 742,400 (calculated). Rendering on CPU0 may use 40% of a block, which is 371,200 cycles. This is an assumption, because nobody has measured the interface, USB, and the sequencer.

### 5.2. Rules

| Question of the roadmap | Measured by | Rule |
| --- | --- | --- |
| 1. Kernel cost | Timing run | A kernel that is more than 10% faster in RAM is a candidate for the 64 KiB of RAM code, best gain per byte first. |
| 2. Tracks | Full load | 4 tracks with 3 inserts fit if CPU1 alone stays within 742,400 cycles, or if a fixed split keeps CPU1 within 742,400 and CPU0 within 371,200. 4 tracks are also the maximum (OD-4). If they do not fit, Section 5.3 applies. |
| 3. Two cores | Exchange run: 60 minutes of numbered jobs with check words, and compared digests | No error: PROP-4 stands. Errors that every check word catches: the owner decides. A wrong digest, a fault, or a failed start: CPU0 renders alone, within 371,200 cycles and with fewer voices (PROP-6). A test at 360 MHz needs the owner's approval (SAFE-13), a changed clock switch, and therefore a new bootstrap session. |
| 4. Flash reads | Reads of constants of the image, in order and at random, while the other core runs code from flash | The decoder reads flash directly if the full load fits that way. Otherwise a RAM buffer is filled one ADPCM block ahead, and the load is measured again. |
| 5. FFT | A driver of this project, because fm1-rust has none, from the registers in Section 3 of `docs/research/hardware.md`, on CPU0, with a wait of at most 1 ms | At most 5% of a block (46,400 cycles): the test for time-stretch goes ahead (PROP-11). Slower: spectrum display only. A result that differs from a software FFT by more than its rounding: unused. |
| 6. Image size | `just device-size`, and the size of each kernel in the linked file | The kernels are compared with the 528 KiB for code. The rest of the firmware is missing, so CI goes on reporting the size. |
| 7. 64-bit multiplies | Multiply run: 60 minutes each, inlined beside 16-bit loads, inlined beside 32-bit loads, and not inlined, checked with 16-bit parts. A reset counts as an error. | An error in an inlined form: a check of the linked image refuses it. No error: audio code still uses only the form that is not inlined, because a test proves no absence. An error in that form: no 64-bit multiply in device code. |
| 8. Modulation | `TrackModulation` with several counts of each item, to fit a cost per item | Section 5.4 |

### 5.3. Order of Cuts

The estimate of Section 5.5 is so far above the limits that steps 1 and 2 alone do not close the gap.

Depth of sound design comes first (OD-5). If 4 tracks do not fit, the full load is measured again after each step:

1. A control tick of 64 frames instead of 32. This changes a proposal (PROP-2) and removes no feature.
2. Synthesizer voices, from 4 per track to 3 and then to 2. The owner put voices first.
3. Anything else is the owner's decision. No agent removes an insert slot.

### 5.4. Modulation

Section 6 of `docs/design/modulation.md` gives the counted instructions of each item, which are not measured cycles. The full load has 88 modulators, 352 connections, 514 targets and lanes, and 16 common phases per control tick, and 4 control ticks per block. With the measured average costs m, c, t, and p and the cost e of an empty track, a block takes 4 x (88m + 352c + 514t + 16p + 4e) cycles. Cases of their own time each modulator type and an exponential target.

One more case times the first control tick after a change to modules, slots, or connections, which also prepares the targets and connections. It reports the largest time for a track with all 35 targets and 8 lanes active, and `docs/design/modulation.md` gets the result.

A scene can change the clips of all 4 tracks (OD-37, OD-38) in one tick, which prepares the lanes of all tracks at once. This change stays in one tick, because the clips have to start together. A case of its own times the whole block with 8 new lanes and segments on each track, for both rows of this table:

| Voices | Change | Counted instructions per block | Estimated cycles per block (Section 5.5) | Part of a block |
| --- | --- | --- | --- | --- |
| 18, as in the full load | None | 224,476 | 604,000 to 667,000 | 65 to 72% |
| 18, as in the full load | New clips | 267,412 | 725,000 to 806,000 | 78 to 87% |
| 8 on each of 4 tracks | None | 325,192 | 871,000 to 960,000 | 94 to 103% |
| 8 on each of 4 tracks | New clips | 368,128 | 992,000 to 1,099,000 | 107 to 118% |

The figures are those of the kernels `mod-load`, `mod-load-scene`, `mod-dense`, and `mod-dense-scene` at `opt-level = "s"`. They leave out the start of notes in that tick. At `opt-level = 3`, the four estimates are 26 to 31% lower.

An earlier version of this rule allowed the modulation 225,000 cycles, which is 1 cycle for each instruction. The sources show that this is too low, so the rule now judges the modulation only as a part of the full load:

- If the full load fits, 8 slots and 32 connections per track (OD-43) stand, and `docs/design/modulation.md` gets the measured costs.
- Otherwise Section 5.3 applies. Fewer slots come after fewer voices, and the owner decides on them.

### 5.5. Estimate Before the Measurement

`just device-cost` runs the full load in the emulator, one instruction at a time, and weights each instruction with its cost from Section 2.1 of `docs/research/hardware.md`. The low and the high value use the lower and the higher figure of the sources, and both include the waits for a result. These are estimates from executed instructions and not measured cycles. They leave out cache misses, flash, and the other core, which add to them.

The high value takes 10 cycles for each taken branch, and the low value 7.1 or 7.5. If the core predicts loops that repeat, which is open, its cost can lie below the low value.

The table shows the slowest block in thousands of cycles, for the profile of the firmware (`opt-level = "s"`) and for a trial with `opt-level = 3` for `vave-dsp` and `vave-mod`:

| Part | Instructions at `"s"`, in thousands | Estimate at `"s"` | Estimate at 3 | Limit |
| --- | --- | --- | --- | --- |
| Full load on one core | 919 | 2,198 to 2,470 | 1,563 to 1,775 | 742 |
| Share of CPU1 | 795 | 1,911 to 2,148 | 1,338 to 1,520 | 742 |
| Share of CPU0 | 125 | 290 to 325 | 227 to 258 | 371 |
| Modulation, with the start of the notes | 259 | 681 to 756 | 479 to 544 | |
| Reverb | 122 | 306 to 348 | 133 to 152 | |
| EQ of 4 tracks | 100 | 255 to 291 | 204 to 232 | |
| Drums, 8 hits | 117 | 234 to 258 | 226 to 252 | |
| Delay | 105 | 229 to 258 | 111 to 127 | |
| Synthesizer, 8 voices | 73 | 158 to 179 | 137 to 154 | |
| Distortion of 4 tracks | 32 | 96 to 107 | 51 to 59 | |
| Breaks, 2 voices | 41 | 70 to 78 | 68 to 76 | |
| Master chain | 23 | 55 to 63 | 51 to 58 | |
| Sum of the tracks and the sends | 19 | 48 to 56 | 48 to 56 | |
| Compressor of 4 tracks | 21 | 45 to 51 | 35 to 41 | |
| Level and pan of 4 tracks | 9 | 23 to 25 | 21 to 23 | |

The full load does not fit:

- The share of CPU0 is within its limit, but that of CPU1 is above it, by a factor of 2.6 to 2.9 at `"s"` and of 1.8 to 2.0 at 3.
- The estimate at `opt-level = "s"` is 2.0 to 2.2 times what both cores together may use, which is 1,114 thousand cycles, and at 3 it is 1.4 to 1.6 times that. Another split cannot help, because the sum is too large.
- If a taken branch cost only 1 cycle, the low estimate at `"s"` would still be about 1,980 thousand cycles (calculated).
- A block in which no note starts is not much cheaper, with 2,096 to 2,352 thousand cycles.
- Steps 1 and 2 of Section 5.3 remove at most half of the modulation and half of the synthesizer, which are 419 to 468 thousand cycles at `"s"` and 308 to 349 at 3 (calculated).

The ramps of many voice parameters rest in this load. In a trial in which the ramps of the filter shape, the FM depths, and the level and pan of each voice moved on every tick, the full load took 3% more.

At `"s"`, jumps and the registers that they save take 37% of the low estimate. Two patterns dominate:

- Calls of small functions for each frame. A block makes 18,600 calls. The most frequent functions are `unpack` and `pack` of the half-rate lines with 4,700 calls, `Curve::apply` with 2,100, the sum of the connections with 1,900, and the step of the distortion with 1,000.
- Short loops whose branch costs more than their body: the sections of the EQ with 4,600 passes and `memcpy` with 5,500, most of them in the reverb.

The generators avoid both. Their functions for each frame are inlined, and their loops handle 2 or 4 frames in each pass.

With `opt-level = 3`, the compiler inlines most of the small functions. A block makes 3,900 calls, jumps fall to 25%, and the low estimate falls by 29%. The code of `vave-dsp-check` grows from 69,524 to 98,516 bytes, and the results stay the same bit for bit. With the same setting for `vave-kernels`, which here stands in for the engine, the low estimate falls by another 2% and the code grows by another 17 KB.

The proposal is `opt-level = 3` for `vave-dsp` and `vave-mod`. The profile belongs to the dependency list of the recovery core, so this change has to wait for the next bootstrap session. The code would still have to become 1.4 to 1.6 times as fast.

## 6. What Each Level Shows

| Level | Shows | Does not show |
| --- | --- | --- |
| Host | Section 3.3, the statistics, and the record format | Target code |
| Emulator | Equal digests, all commands and records, slices within the limits, silence, no flash write, and recovery during a run | Speed, caches, misread RAM, the multiply fault, and exact FFT results. Its times are never reported as results (RT-10), and the figures of Section 5.5 are estimates. Whether the runner can run code on CPU1 is unconfirmed. |
| Unit | Times, both cores under load, flash speed, and the arithmetic of the chip | Other units |

## 7. Parts for Parallel Work

Part A is merged first. It fixes the interfaces and gives each kernel its own source and test file, so parts B to F edit no `lib.rs`, no list of kernels, no manifest, and no file on the dependency list. Its hooks of Section 4.1 are a separate change that follows the first bootstrap session, and parts B to F do not wait for it. Parts B to K run side by side.

| Part | Content | Files |
| --- | --- | --- |
| A | Parameters, `tan`, `log2`, test helpers, kernel list, records, and the hooks of Section 4.1 | Shared files of the three crates |
| B to F | Oscillator and FM pair, filter and EQ, distortion and compressor, delay and reverb, decoder with a test encoder | The four files of Section 3.4 for each kernel |
| G, H, I | CPU1 worker and mailbox, timing with filler, statistics, and long runs, FFT driver | `cpu1.rs`, `timing.rs`, and `fft.rs` in `benchmark/`, and for H one new module in `vave-kernels` with the statistics and the input signals |
| J, K | Emulator scenarios, and the command of the host tool, which needs `vave-unit` | One new file in the runner, one in `vave-unit` |
| L, M | Modulation cases, which need `vave-mod`. Then the full load, which needs all other parts, the runs on the unit after the second bootstrap session, and the results. | One file each in `vave-kernels`, and the research document |

## 8. Open Questions

1. Does the owner accept 40% for rendering on CPU0, and the longer control tick as the first cut? (Owner)
2. Is `start()` of fm1-rust safe after the recovery core has started, and how is a fault on CPU1 reported? Section 4.2 requires the answer before a flash that starts CPU1.
3. Can the linker script select the kernels after link-time optimization? If not, wrappers in `vave-firmware` place them in RAM.
4. How long does the battery last? The long runs take 4 hours, so the exchange run and the multiply run have commands of their own.
5. Does the distortion need a compensation in the treble? Its antialiasing dampens quiet signals by 0.6 dB at 5 kHz and by 2.4 dB at 10 kHz (calculated). The first listening test decides. (Owner)

## 9. Security Considerations

The threat is a faulty build, and physical access is out of scope. USB messages and sample data are untrusted input. Commands carry no address, length, or other data, so they cannot make the image read or write flash. Records hold no identifier of the unit.

Unsafe code stays in `vave-firmware`, for CPU1, the mailbox, and the FFT unit. Each register needs a source (HW-2). The FFT unit writes to RAM by address, so its driver uses only fixed buffers. The remaining risk is a hang of both cores. The watchdog resets the unit, and the recovery core holds CPU1 before it enters download mode.

## 10. References

- All pages were read on 2026-12-22.
- [ADAA] Parker, Zavalishin, Le Bivic, "Reducing the aliasing of nonlinear waveshaping using continuous-time convolution", DAFx-16, 2016, <https://dafx16.vut.cz/dafxpapers/20-DAFx-16_paper_41-PN.pdf>.
- [BLEP] Valimaki, Pekonen, Nam, "Perceptually informed synthesis of bandlimited classical waveforms using integrated polynomial interpolation", JASA 131(1), 2012, <https://doi.org/10.1121/1.3651227>. Not accessible, so its text was not read.
- [BSP-CPU1] fm1-rust, `fm1/src/cpu1.rs`, `fm1/src/cpu1/boot.rs`, `fm1/README.md`, and the example `rticx-cpu1-audio`, at d498a7d, <https://github.com/fm1-rust/fm1-rust>.
- [COMP] Giannoulis, Massberg, Reiss, "Digital Dynamic Range Compressor Design - A Tutorial and Analysis", JAES 60(6), 2012, <https://web.archive.org/web/20240119011141/https://www.eecs.qmul.ac.uk/~josh/documents/2012/GiannoulisMassbergReiss-dynamicrangecompression-JAES2012.pdf>.
- [COOKBOOK] Bristow-Johnson, "Audio EQ Cookbook", W3C Note, 2021-06-08, <https://www.w3.org/TR/audio-eq-cookbook/>.
- [FM] Chowning, "The Synthesis of Complex Audio Spectra by Means of Frequency Modulation", JAES 21(7), 1973, <https://web.eecs.umich.edu/~fessler/course/100/misc/chowning-73-tso.pdf>.
- [IMA] IMA, "Recommended Practices for Enhancing Digital Audio Compatibility in Multimedia Systems", 1992-10-21, <http://www.cs.columbia.edu/~hgs/audio/dvi/IMA_ADPCM.pdf>.
- [PLATE] Dattorro, "Effect Design, Part 1: Reverberator and Other Filters", JAES 45(9), 1997, <https://ccrma.stanford.edu/~dattorro/EffectDesignPart1.pdf>.
- [RIFF] Microsoft, "New Multimedia Data Types and Data Techniques", 1994-04-15, <https://www.mmsp.ece.mcgill.ca/Documents/AudioFormats/WAVE/Docs/RIFFNEW.pdf>.
- [STMLIB] Gillet, stmlib, `dsp/polyblep.h`, 2017, MIT, <https://raw.githubusercontent.com/pichenettes/stmlib/master/dsp/polyblep.h>.
- [SVF] Simper, "Solving the continuous SVF equations using trapezoidal integration and equivalent currents", 2013, updated 2016, <https://web.archive.org/web/20250105215829/https://cytomic.com/files/dsp/SvfLinearTrapOptimised2.pdf>.
