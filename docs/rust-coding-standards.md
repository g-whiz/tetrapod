# Rust Coding Standards

| Field | Value |
| --- | --- |
| Status | Living document |
| Date | 2026-12-31 |
| Applies to | All Rust code in this repository |

## Abstract

This standard defines how Rust is written for the firmware. Tools enforce what they can, and this document holds the rules that need judgement: interfaces, types, errors, unsafe code, real-time audio, hardware access, tests, and dependencies. Portable crates and hardware crates follow the same rules except where a rule names one kind.

## 1. Introduction

An agent reads the sections for its change before it writes code. A reviewer checks each change against the rules and cites their identifiers. "Workflow" in `AGENTS.md` decides when this review happens.

| Change | Sections |
| --- | --- |
| Any Rust code | 3, 4, 5, 6, and 12 |
| Audio code | 8 |
| Hardware crate | 7, 8, and 9 |
| Tests | 10 |
| Manifests | 11 |

`docs/writing-documentation.md` defines API documentation and comments. Where the two documents disagree on them, that guide prevails.

## 2. Requirements Language

Best Current Practice (BCP) 14 defines the key words in this section.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 [RFC2119] [RFC8174] when, and only when, they appear in all capitals, as shown here.

The rules in the tables are written as statements. A change that breaks one is fixed, unless the reviewer accepts a stated reason. The time of the review (Section 1) decides whether this happens before the merge.

### 2.1. Terminology

- audio path: All code that runs between the start of a block and the moment its samples are ready, on either core, and the audio interrupt.

Section 2 of `docs/design/architecture.md` defines block, portable crate, and hardware crate.

Rule numbers have gaps and are never reused.

## 3. Lints

The root `Cargo.toml` and `clippy.toml` hold the lint configuration, and no document copies it. Each crate of the workspace inherits it with `[lints] workspace = true`. The checks fail on any warning.

The emulator runner in `tools/vave-emulator-runner` is a workspace of its own and cannot inherit, so its `Cargo.toml` holds a copy of the lint tables. A change to one copy is made in both, and `check-lint-tables`, which is part of `just check`, reports every difference.

| Rule | Requirement |
| --- | --- |
| LINT-1 | Each lint exception is an `#[expect(lint, reason = "...")]` on the narrowest scope, with a reason in plain words that cites no project document. |
| LINT-2 | The lint configuration is not weakened to make a check pass. A change to it explains itself in the commit message. |

When a lint fires, fix the code first. An exception is right only when the code is correct and the lint cannot see why.

## 4. Interfaces and Types

| Rule | Requirement |
| --- | --- |
| API-1 | Conversion methods are named `as_`, `to_`, or `into_` by cost and ownership, and getters have no `get_` prefix. |
| API-3 | One name per concept and one word order. |
| API-4 | `From` only for lossless conversions that cannot fail, and `TryFrom` otherwise. |
| API-5 | Constructors follow the standard names, and `Default` exists only when the default is valid. |
| API-7 | Public types implement the common traits that apply. The owner of a resource is never `Copy`. |
| API-9 | `#[non_exhaustive]` on types that describe errors or hold options, and a lint exception on closed types. |
| API-10 | Fields are private, each item has one path, and there are no glob re-exports. |
| TYPE-1 | Validation happens once, in the constructor of a newtype with a private field. |
| TYPE-2 | Enums replace meaningful `bool` values. |
| TYPE-3 | Fields that depend on each other are one enum, and derived data is not stored. |
| TYPE-5 | Integers convert with `From` or `TryFrom`. `as` needs a lint exception that states the range. |
| TYPE-7 | No `_` arm on enums of the same crate. |
| TYPE-8 | Newtypes separate units, such as frames, hertz, and decibels. |
| TYPE-9 | An index or length from outside the crate is read with `get`, a slice pattern, or an iterator. |
| TYPE-10 | The compiler can see that an index or a length is in range, so no code is left for a failure that cannot happen. A loop uses iterators, `zip`, or a slice that is split once, a small fixed range is an enum inside a newtype, and a count is limited where it is read, with a `debug_assert!` if the limit could hide a mistake. |
| OWN-1 | Borrow what is read, and take by value what is stored. |
| OWN-3 | Elide lifetimes where possible. |
| OWN-6 | No `.clone()` to satisfy the borrow checker. |

## 5. Errors and Panics

| Rule | Requirement |
| --- | --- |
| ERR-1 | A fallible function returns an error type of its own crate, which implements `core::error::Error`. |
| ERR-2 | No foreign error types in the public interface of a crate. |
| ERR-4 | `Display` text is lowercase and short. |
| ERR-5 | Errors cover everything outside the crate's control. Panics are only for the crate's own bugs. |
| ERR-6 | Each `expect` states an invariant, under a lint exception. |
| ERR-7 | Firmware handles a failed peripheral by going on without it where it can. It never waits forever. |

A panic on the unit ends in a reset, so it stops the music. RT-4 forbids it in the audio path.

## 6. Dependencies Between Code and Documents

Section 7.1 of `docs/writing-documentation.md` forbids citations of project documents in code. When a reason is needed, the code states it in plain words.

## 7. Unsafe Code

The workspace denies `unsafe_code`. A portable crate also sets `#![forbid(unsafe_code)]`, because the owner decided that portable crates hold none (OD-22 in Section 3 of `docs/design/architecture.md`).

A hardware crate may opt out only after its design document has recorded the reason. The preferred form is an `#[expect]` on the one item that needs unsafe code, as in `vave-firmware`, because the rest of the crate then stays under the lint:

```rust
#[expect(unsafe_code, reason = "register access needs volatile reads and writes")]
```

A crate may instead opt out at its root, with the same attribute written as `#![expect(...)]`.

| Rule | Requirement |
| --- | --- |
| UNS-1 | `unsafe` only for register access, inline assembly, memory shared between cores or with DMA, linker symbols, foreign functions, and constants whose bytes are all zeros. The compiler evaluates such a constant and refuses a type that zeros do not fit. Its start value then takes no room in the flash. |
| UNS-2 | Unsafe code sits in the smallest module, with each invariant in one private helper. |
| UNS-3 | A safe function is sound for every input. |
| UNS-4 | Soundness never depends on a destructor running. |
| UNS-6 | Each unsafe block has a `// SAFETY:` comment, and each `Send` or `Sync` implementation says why it holds with two cores. |
| UNS-7 | A raw pointer becomes a reference only when it is non-null, aligned, valid, and not aliased. Memory that DMA or the other core writes is never behind a reference. |

## 8. Real-Time Audio

A block lasts 2.9 ms, and a late block is an audible fault. The slowest block matters, not the average.

| Rule | Requirement |
| --- | --- |
| RT-1 | The audio path allocates nothing. All buffers have a fixed size. |
| RT-2 | The audio path takes no lock and waits for nothing except the block exchange between the cores. |
| RT-3 | The audio path writes no flash and does no logging. It raises counters that other code reads. |
| RT-4 | The audio path does not panic. It uses iterators, checked access, and arithmetic with a known range. |
| RT-5 | Every loop in the audio path has a bound that does not depend on user data beyond a stated limit. |
| RT-6 | The cost of an effect does not jump with its input. Subnormal numbers and silence are tested. |
| RT-7 | `f64` does not appear in the audio path, because the chip computes it in software. |
| RT-8 | A parameter change that would click is ramped. |
| RT-9 | A filter or feedback path stays finite for every parameter value, and recovers after an extreme input. |
| RT-10 | A claim about speed names the build, the clock, and the place of measurement. An emulator figure is called an estimate. |

## 9. Hardware Access

| Rule | Requirement |
| --- | --- |
| HW-1 | Hardware access stays in hardware crates, behind safe functions. |
| HW-2 | A register address or a bit has a source, which the design document of the crate names. An address that no source describes is not written. |
| HW-3 | Each wait on hardware has a timeout. |
| HW-4 | Every erase and write of the flash goes through one function that checks the whole range of addresses against the allow-list of the store. |
| HW-5 | Code that runs during a flash erase or write, and the data it uses, is in RAM. |
| HW-6 | Data for the other core carries a job number and a check word. |
| HW-7 | Memory order between the cores is not established by any source, so an exchange uses the one reviewed mailbox. |
| HW-8 | The audio output starts muted. |

A hardware crate MAY contain ordinary `//` comments once `scripts/rust-comment-exceptions.txt` lists it. A reviewer MUST check each one against Section 7.2 of `docs/writing-documentation.md`, because the checker accepts any comment in a listed crate.

## 10. Tests

| Rule | Requirement |
| --- | --- |
| TEST-1 | Test names describe the behaviour. |
| TEST-4 | Every bug fix comes with a regression test. |
| TEST-6 | Failure paths are tested. |
| TEST-9 | Tests do not restate the implementation. Formats have property tests for round trips. |
| TEST-10 | One integration-test binary per crate, with a module per subject. Its root is `crates/vave-<name>/tests/<name>/main.rs`, or `tools/<name>/tests/<short name>/main.rs` for a tool, such as `tools/vave-emulator-runner/tests/runner/main.rs`. |
| TEST-13 | Floating-point results are compared with a stated tolerance, and bit for bit only where the two values must be equal. |
| TEST-16 | DSP code is tested for silence, full scale, extreme parameters, and a long run. |
| TEST-17 | Logic of a hardware crate that needs no hardware moves to a portable crate, where it is tested on the host. |
| TEST-18 | A parser of project, sample, or MIDI data is tested with truncated and corrupt input. |

The recipes with `host` in their name compile and run on the development computer. `just test-host` runs the tests of the crates that a change affects, and `just test-host all` those of every crate.

## 11. Dependencies

| Rule | Requirement |
| --- | --- |
| DEP-1 | Cargo features are additive and named after what they enable. The `# Features` section of the crate documentation lists them all. |
| DEP-2 | Dependencies are few and declared once in the workspace. |
| DEP-4 | Portable crates build on stable Rust from the `rust-version` in `Cargo.toml`. |
| DEP-5 | The device toolchain is pinned by version and checksum, and changes only in a commit of its own. |
| DEP-6 | A new dependency has a licence that the owner allows, confirmed in its licence file, and an entry in `deny.toml` where one is needed. |
| DEP-7 | Reused source files keep their licence notice, and the commit names the source and its revision. |
| DEP-8 | A dependency of a portable crate works with `no_std` and needs no allocator. |

`deny.toml` allows GPL-3.0-or-later for every crate, and any other licence only for the crates that its `exceptions` list names. The change that adds a crate under MIT, Apache-2.0, or MPL-2.0 also adds an exception for that crate. The emulator runner has its own `deny.toml`, which follows the same rule.

## 12. Simplicity

| Rule | Requirement |
| --- | --- |
| SIMP-1 | Concrete types first. An abstraction needs two implementations that exist now. |
| SIMP-3 | The example of a new interface is written first. |
| SIMP-4 | Plain code over macros, and optimization only after measurement. |

## 13. Extending the Standard

A new rule that a tool can check goes into the tool configuration and not into this document. Another rule gets the next free number in its table, with a reason where the reason is not plain.

## 14. Security Considerations

Project files, samples, and MIDI messages come from outside. TYPE-9, ERR-5, and TEST-18 keep bad data from becoming a fault. Unsafe code and flash writes can damage more than the running program, which is why UNS-1 and HW-4 confine them.

## 15. References

- [RFC2119] Bradner, S., "Key words for use in RFCs to Indicate Requirement Levels", BCP 14, RFC 2119, March 1997, <https://www.rfc-editor.org/info/rfc2119>.
- [RFC8174] Leiba, B., "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", BCP 14, RFC 8174, May 2017, <https://www.rfc-editor.org/info/rfc8174>.
