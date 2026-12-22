use crate::TICKS_PER_MS;

const HOLD_TICKS: u32 = 1000 * TICKS_PER_MS;

/// One reading of a key.
#[expect(clippy::exhaustive_enums, reason = "a key contact has no third state")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    /// The key is released.
    Open,
    /// The key is pressed.
    Closed,
}

/// What the readings so far say about the key.
#[expect(
    clippy::exhaustive_enums,
    reason = "the caller waits in one state and leaves the loop in the others"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldState {
    /// The key needs another reading.
    Undecided,
    /// Two readings in a row showed the key released.
    Released,
    /// Every reading for one second showed the key pressed.
    Held,
}

/// Tells a held key from a released one at a start.
///
/// Times are counts of the 24 MHz crystal and may wrap around.
#[derive(Clone, Copy, Debug)]
pub struct RecHold {
    since: u32,
    last: Option<Contact>,
}

impl RecHold {
    /// Starts to watch the key at the time `now`.
    #[must_use]
    pub const fn new(now: u32) -> Self {
        Self {
            since: now,
            last: None,
        }
    }

    /// Takes a reading made at the time `now`.
    pub fn read(&mut self, contact: Contact, now: u32) -> HoldState {
        let last = self.last.replace(contact);
        if last == Some(Contact::Open) {
            self.since = now;
        }
        match contact {
            Contact::Open if last == Some(Contact::Open) => HoldState::Released,
            Contact::Closed if now.wrapping_sub(self.since) >= HOLD_TICKS => HoldState::Held,
            Contact::Open | Contact::Closed => HoldState::Undecided,
        }
    }
}
