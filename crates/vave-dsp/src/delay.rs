//! The parameters of a delay, which repeats a signal.

use crate::parameter::parameter;

parameter! {
    /// The time until a delay repeats its input, from 64 to 44,100 frames, which
    /// is almost 1 s.
    ///
    /// The time may lie between two frames.
    Time as frames from 64.0 to 44_100.0
}

parameter! {
    /// The gain from one repeat to the next, from 0 to 0.95.
    ///
    /// At 0, the delay repeats its input once.
    Feedback as value from 0.0 to 0.95
}
