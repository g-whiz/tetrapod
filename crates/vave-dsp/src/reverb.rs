//! The parameter of a reverb, which imitates the echoes of a room.

use crate::parameter::parameter;

parameter! {
    /// The time in which the sound of a reverb falls by 60 dB at 1,000 Hz, from
    /// 0.2 to 20 s.
    Decay as seconds from 0.2 to 20.0
}
