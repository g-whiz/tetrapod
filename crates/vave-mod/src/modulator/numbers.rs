//! The numbers of the parameters of each kind of modulator, which are also their places in the
//! table of the kind.

/// The parameters of a low-frequency oscillator.
pub mod lfo {
    /// `Shape`
    pub const SHAPE: u8 = 0;
    /// `Rate`
    pub const RATE: u8 = 1;
    /// `Division`
    pub const DIVISION: u8 = 2;
    /// `Phase`
    pub const PHASE: u8 = 3;
    /// `Skew`
    pub const SKEW: u8 = 4;
    /// `Restart`
    pub const RESTART: u8 = 5;
    /// `Polarity`
    pub const POLARITY: u8 = 6;
}

/// The parameters of an envelope.
pub mod envelope {
    /// `Attack`
    pub const ATTACK: u8 = 0;
    /// `Hold`
    pub const HOLD: u8 = 1;
    /// `Decay`
    pub const DECAY: u8 = 2;
    /// `Sustain`
    pub const SUSTAIN: u8 = 3;
    /// `Release`
    pub const RELEASE: u8 = 4;
    /// `Bend`
    pub const BEND: u8 = 5;
    /// `Polarity`
    pub const POLARITY: u8 = 6;
}

/// The parameters of a step sequence.
pub mod steps {
    /// `Length`
    pub const LENGTH: u8 = 0;
    /// `Rate`
    pub const RATE: u8 = 1;
    /// `Division`
    pub const DIVISION: u8 = 2;
    /// `Slew`
    pub const SLEW: u8 = 3;
    /// `Restart`
    pub const RESTART: u8 = 4;
    /// `Polarity`
    pub const POLARITY: u8 = 5;
}

/// The parameters of a random source.
pub mod random {
    /// `Rate`
    pub const RATE: u8 = 0;
    /// `Division`
    pub const DIVISION: u8 = 1;
    /// `Smoothness`
    pub const SMOOTHNESS: u8 = 2;
    /// `Range`
    pub const RANGE: u8 = 3;
    /// `Step`
    pub const STEP: u8 = 4;
    /// `Restart`
    pub const RESTART: u8 = 5;
    /// `Polarity`
    pub const POLARITY: u8 = 6;
    /// `Repeat`
    pub const REPEAT: u8 = 7;
}
