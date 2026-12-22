extern crate alloc;

use alloc::collections::VecDeque;
use core::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use std::{thread, time::Instant};

use vave_recovery::PacketQueue;

use crate::random::Random;

#[test]
fn a_queue_keeps_packets_in_order_and_drops_only_what_does_not_fit() {
    let queue: PacketQueue<8> = PacketQueue::new();
    let mut model = VecDeque::new();
    let mut random = Random::new(7);
    for _ in 0..100_000 {
        if random.below(2) == 0 {
            let packet = random.word().to_le_bytes();
            queue.push(packet);
            if model.len() < 8 {
                model.push_back(packet);
            }
        } else {
            assert_eq!(queue.pop(), model.pop_front());
        }
    }
}

#[test]
fn every_packet_reaches_another_thread_unchanged() {
    const PACKETS: u32 = 20_000;
    let deadline = Instant::now() + Duration::from_secs(60);
    let wait = || {
        assert!(Instant::now() < deadline, "the other thread has stopped");
        thread::yield_now();
    };
    let queue: PacketQueue<64> = PacketQueue::new();
    let credits = AtomicU32::new(0);
    thread::scope(|scope| {
        scope.spawn(|| {
            for number in 0..PACKETS {
                while number - credits.load(Ordering::Acquire) >= 64 {
                    wait();
                }
                queue.push(number.to_le_bytes());
            }
        });
        for number in 0..PACKETS {
            let packet = loop {
                if let Some(packet) = queue.pop() {
                    break packet;
                }
                wait();
            };
            assert_eq!(packet, number.to_le_bytes());
            credits.store(number + 1, Ordering::Release);
        }
    });
}
