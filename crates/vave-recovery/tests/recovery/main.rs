//! Integration tests of `vave-recovery` through its public interface.

#[cfg(test)]
mod connection;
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
mod supervisor;
#[cfg(test)]
mod sysex;
