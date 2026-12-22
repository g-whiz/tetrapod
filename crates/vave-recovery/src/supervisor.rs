use crate::{
    MESSAGE_BYTES, MESSAGE_HEADER, Parameters, Reason, Record, Reports, SysExReader, TICKS_PER_MS,
    interface,
};

const DOWNLOAD_MESSAGE: [u8; MESSAGE_BYTES] = [0xf0, 0x22, 0x24, 0x35, 0x7d, 0xf7];
const KEEP_ALIVE_MESSAGE: [u8; MESSAGE_BYTES] = {
    let [start, manufacturer, v, b] = MESSAGE_HEADER;
    [start, manufacturer, v, b, 0x01, 0xf7]
};

/// The length of the answer to a keep-alive message.
pub const ANSWER_BYTES: usize = 12;

const PROGRESS_LIMIT_MS: u32 = 2000;
const BEGIN_LIMIT_MS: u32 = 5000;
const FEED_INTERVAL_MS: u32 = 250;

/// Whether the serial bridge to the watchdog can take a transfer.
#[expect(
    clippy::exhaustive_enums,
    reason = "the bridge has one owner at a time or none"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bridge {
    /// No transfer is open.
    Idle,
    /// Other code is in the middle of a transfer.
    Busy,
}

/// What the caller must do after a [`Supervisor::tick`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller that overlooks a duty would break the supervision"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Duties {
    /// Feed the watchdog.
    pub feed: bool,
    /// Write this boot record.
    pub record: Option<Record>,
    /// Enter download mode.
    pub enter_download_mode: Option<Reason>,
}

#[derive(Clone, Copy, Debug)]
struct Supervised {
    begun: bool,
    idle_ms: u32,
    ran_since_due: bool,
}

impl Supervised {
    const NEW: Self = Self {
        begun: false,
        idle_ms: 0,
        ran_since_due: false,
    };

    fn advance(&mut self, elapsed_ms: u32, reported: bool, clearing_was_due: bool) {
        self.begun |= reported;
        self.ran_since_due |= reported && clearing_was_due;
        self.idle_ms = if reported {
            0
        } else {
            self.idle_ms.saturating_add(elapsed_ms)
        };
    }

    const fn is_healthy(self, running_ms: u32) -> bool {
        if self.begun || running_ms >= BEGIN_LIMIT_MS {
            self.idle_ms <= PROGRESS_LIMIT_MS
        } else {
            true
        }
    }
}

/// Watches the running firmware and the messages of the host.
///
/// Times are counts of the 24 MHz crystal and may wrap around. The first call of
/// [`tick`](Self::tick) starts every time limit.
#[derive(Clone, Copy, Debug)]
pub struct Supervisor {
    parameters: Parameters,
    record: Record,
    reset_cause: u8,
    system_reset_cause: u32,
    record_failed: bool,
    last_tick: Option<u32>,
    running_ms: u32,
    since_feed_ms: u32,
    since_keep_alive_ms: u32,
    paths: [Supervised; 3],
    reader: SysExReader,
    answer_pending: bool,
    exchanged: bool,
}

impl Supervisor {
    /// Creates a supervisor for a start that wrote `record`, after a reset with
    /// the cause bits `reset_cause` in the power domain and `system_reset_cause`
    /// in the system. The second only goes into the answer.
    #[must_use]
    pub const fn new(
        parameters: Parameters,
        record: Record,
        reset_cause: u8,
        system_reset_cause: u32,
    ) -> Self {
        Self {
            parameters,
            record,
            reset_cause,
            system_reset_cause,
            record_failed: false,
            last_tick: None,
            running_ms: 0,
            since_feed_ms: 0,
            since_keep_alive_ms: 0,
            paths: [Supervised::NEW; 3],
            reader: SysExReader::new(),
            answer_pending: false,
            exchanged: false,
        }
    }

    /// Notes for the answer message that the boot record did not read back as it
    /// was written.
    pub const fn note_record_failure(&mut self) {
        self.record_failed = true;
    }

    /// Takes one received byte, and returns the reason to enter download mode
    /// when it completes the message that asks for it.
    pub fn receive(&mut self, byte: u8) -> Option<Reason> {
        match self.reader.push(byte)? {
            DOWNLOAD_MESSAGE => Some(Reason::Message),
            KEEP_ALIVE_MESSAGE => {
                self.since_keep_alive_ms = 0;
                self.answer_pending = true;
                None
            }
            _ => None,
        }
    }

    /// Returns the answer to a keep-alive message until
    /// [`note_answer_sent`](Self::note_answer_sent) is called.
    #[must_use]
    pub fn answer(&self) -> Option<[u8; ANSWER_BYTES]> {
        let [start, manufacturer, v, b] = MESSAGE_HEADER;
        let seven_bits = |word: u32| word.to_le_bytes()[0] & 0x7f;
        self.answer_pending.then(|| {
            [
                start,
                manufacturer,
                v,
                b,
                0x02,
                seven_bits(interface::VERSION),
                self.reset_cause & 0x7f,
                seven_bits(self.system_reset_cause),
                seven_bits(self.record.count()),
                seven_bits(self.record.reason()),
                u8::from(self.record_failed),
                0xf7,
            ]
        })
    }

    /// Notes that the whole answer is on its way, which completes an exchange
    /// with the host.
    pub const fn note_answer_sent(&mut self) {
        if self.answer_pending {
            self.answer_pending = false;
            self.exchanged = true;
        }
    }

    /// Takes the time and the reports since the last call, and decides what has
    /// to happen now.
    #[must_use]
    pub fn tick(&mut self, now: u32, reports: Reports, bridge: Bridge) -> Duties {
        let clearing_was_due = self.clearing_is_due();
        let elapsed_ms = self.advance_clock(now);
        self.running_ms = self.running_ms.saturating_add(elapsed_ms);
        self.since_feed_ms = self.since_feed_ms.saturating_add(elapsed_ms);
        self.since_keep_alive_ms = self.since_keep_alive_ms.saturating_add(elapsed_ms);
        for (path, reported) in self.paths.iter_mut().zip(reports.as_array()) {
            path.advance(elapsed_ms, reported, clearing_was_due);
        }

        Duties {
            feed: self.feeds(bridge),
            record: self.clears(),
            enter_download_mode: self
                .parameters
                .keep_alive_ms()
                .is_some_and(|limit| self.since_keep_alive_ms >= limit)
                .then_some(Reason::KeepAlive),
        }
    }

    fn advance_clock(&mut self, now: u32) -> u32 {
        let last = self.last_tick.unwrap_or(now);
        let elapsed_ms = now.wrapping_sub(last) / TICKS_PER_MS;
        self.last_tick = Some(last.wrapping_add(elapsed_ms * TICKS_PER_MS));
        elapsed_ms
    }

    const fn clearing_is_due(&self) -> bool {
        self.running_ms >= self.parameters.clear_after_ms()
    }

    fn all_paths_are_healthy(&self) -> bool {
        self.paths
            .iter()
            .all(|path| path.is_healthy(self.running_ms))
    }

    fn feeds(&mut self, bridge: Bridge) -> bool {
        let feeds = self.since_feed_ms >= FEED_INTERVAL_MS
            && bridge == Bridge::Idle
            && self.all_paths_are_healthy();
        if feeds {
            self.since_feed_ms = 0;
        }
        feeds
    }

    fn clears(&mut self) -> Option<Record> {
        let clears = self.record.count() > 0
            && self.paths.iter().all(|path| path.ran_since_due)
            && self.all_paths_are_healthy()
            && (self.exchanged || !self.parameters.clear_needs_exchange());
        clears.then(|| {
            self.record = self.record.cleared();
            self.record
        })
    }
}
