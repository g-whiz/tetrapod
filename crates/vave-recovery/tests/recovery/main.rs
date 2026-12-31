//! Integration tests of `vave-recovery` through its public interface.

#[cfg(test)]
mod clock_record;
#[cfg(test)]
mod code_windows;
#[cfg(test)]
mod connection;
#[cfg(test)]
mod crash_mark;
#[cfg(test)]
mod failing_starts;
#[cfg(test)]
mod load_report;
#[cfg(test)]
mod message;
#[cfg(test)]
mod packet_queue;
#[cfg(test)]
mod progress;
#[cfg(test)]
mod random;
#[cfg(test)]
mod rec_hold;
#[cfg(test)]
mod record;
#[cfg(test)]
mod second_core;
#[cfg(test)]
mod sector_mark;
#[cfg(test)]
mod status_report;
#[cfg(test)]
mod supervisor;
#[cfg(test)]
mod sysex;
#[cfg(test)]
mod words;
