//! The parameters of a compressor, which turns loud passages down.

use crate::parameter::parameter;

parameter! {
    /// The level above which a compressor turns the signal down, from -60 to 0
    /// dBFS, which are decibels relative to full scale.
    Threshold as decibels from -60.0 to 0.0
}

parameter! {
    /// The number of decibels by which the input rises above the threshold for
    /// each decibel at the output, from 1 to 20.
    ///
    /// At 1, the compressor changes nothing.
    Ratio as value from 1.0 to 20.0
}

parameter! {
    /// The width of the range around the threshold in which the ratio sets in
    /// gradually, from 0 to 24 dB.
    Knee as decibels from 0.0 to 24.0
}

parameter! {
    /// The time constant with which the gain falls, from 1 to 200 ms.
    ///
    /// After this time, 63% of a sudden change has taken effect.
    Attack as milliseconds from 1.0 to 200.0
}

parameter! {
    /// The time constant with which the gain recovers, from 10 to 2,000 ms.
    ///
    /// After this time, 63% of a sudden change has taken effect.
    Release as milliseconds from 10.0 to 2_000.0
}

parameter! {
    /// The gain after the compression, from 0 to 24 dB.
    Makeup as decibels from 0.0 to 24.0
}
