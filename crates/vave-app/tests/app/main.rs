//! Integration tests of `vave-app` through its public interface.

#[cfg(test)]
mod app;
#[cfg(test)]
mod input;
#[cfg(test)]
mod lights;
#[cfg(test)]
mod limit;
#[cfg(test)]
#[cfg(feature = "measurement")]
mod measurement;
