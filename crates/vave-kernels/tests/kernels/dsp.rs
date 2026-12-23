mod compressor;
mod decoder;
mod delay;
mod distortion;
mod envelope;
mod eq;
mod filter;
mod fm;
mod limiter;
mod load;
mod oscillator;
mod reverb;

/// The name, the number of results, and their digest for each kernel of the
/// sound engine, in the order of `Kernel::ALL`.
pub(crate) const KNOWN: [&[(&str, usize, u64)]; 12] = [
    oscillator::KNOWN,
    filter::KNOWN,
    distortion::KNOWN,
    compressor::KNOWN,
    eq::KNOWN,
    delay::KNOWN,
    reverb::KNOWN,
    decoder::KNOWN,
    fm::KNOWN,
    envelope::KNOWN,
    limiter::KNOWN,
    load::KNOWN,
];
