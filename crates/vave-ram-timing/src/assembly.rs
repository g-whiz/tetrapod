#![expect(unsafe_code, reason = "the entry and the calibrations are in assembly")]

core::arch::global_asm!(include_str!("entry.S"), options(raw));
core::arch::global_asm!(include_str!("calibration.S"), options(raw));
