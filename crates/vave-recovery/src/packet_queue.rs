use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Carries USB MIDI event packets from the interrupt that receives them to the
/// main loop, in order and unchanged.
///
/// One side only pushes and the other only pops. Both run on the same core. A
/// packet that finds the queue full is dropped, so the interrupt never waits.
///
/// # Examples
///
/// ```
/// use vave_recovery::PacketQueue;
///
/// let queue: PacketQueue<4> = PacketQueue::new();
/// assert!(queue.push([0x0f, 0xf8, 0, 0]));
/// assert_eq!(queue.pop(), Some([0x0f, 0xf8, 0, 0]));
/// assert_eq!(queue.pop(), None);
/// ```
#[derive(Debug)]
pub struct PacketQueue<const CAPACITY: usize> {
    slots: [AtomicU32; CAPACITY],
    pushed: AtomicUsize,
    popped: AtomicUsize,
}

impl<const CAPACITY: usize> PacketQueue<CAPACITY> {
    const IS_POWER_OF_TWO: () = assert!(CAPACITY.is_power_of_two());

    /// Creates an empty queue. `CAPACITY` must be a power of two, or the code
    /// does not compile.
    #[must_use]
    pub const fn new() -> Self {
        let () = Self::IS_POWER_OF_TWO;
        Self {
            slots: [const { AtomicU32::new(0) }; CAPACITY],
            pushed: AtomicUsize::new(0),
            popped: AtomicUsize::new(0),
        }
    }

    /// Appends `packet`, or drops it when the queue is full. Returns whether there was room.
    pub fn push(&self, packet: [u8; 4]) -> bool {
        let pushed = self.pushed.load(Ordering::Relaxed);
        let waiting = pushed.wrapping_sub(self.popped.load(Ordering::Acquire));
        if waiting >= CAPACITY {
            return false;
        }
        let Some(slot) = self.slots.get(pushed % CAPACITY) else {
            return false;
        };
        slot.store(u32::from_le_bytes(packet), Ordering::Relaxed);
        self.pushed.store(pushed.wrapping_add(1), Ordering::Release);
        true
    }

    /// Removes the oldest packet.
    pub fn pop(&self) -> Option<[u8; 4]> {
        let popped = self.popped.load(Ordering::Relaxed);
        if popped == self.pushed.load(Ordering::Acquire) {
            return None;
        }
        let packet = self.slots.get(popped % CAPACITY)?.load(Ordering::Relaxed);
        self.popped.store(popped.wrapping_add(1), Ordering::Release);
        Some(packet.to_le_bytes())
    }
}

impl<const CAPACITY: usize> Default for PacketQueue<CAPACITY> {
    fn default() -> Self {
        Self::new()
    }
}
