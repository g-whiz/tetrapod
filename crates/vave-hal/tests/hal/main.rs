//! Integration tests of `vave-hal` with a simulated device.

#[cfg(test)]
mod addresses;
#[cfg(test)]
mod device;
#[cfg(test)]
mod faults;
#[cfg(test)]
mod operations;
#[cfg(test)]
mod refusals;
#[cfg(test)]
mod reports;
#[cfg(all(test, feature = "flash-sector", not(feature = "flash-store")))]
mod sector;
#[cfg(test)]
mod store_range;
#[cfg(test)]
mod unit;
#[cfg(test)]
mod zeros;
