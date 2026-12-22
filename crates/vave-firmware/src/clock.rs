//! The switch of the system clock from 360 MHz to 320 MHz, and the check that
//! the processor then runs at 320 MHz.

/// The clock that the image runs at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    /// Whether the image switched the clock, and did not find it switched.
    pub(crate) switched: bool,
    /// The ticks of the 24 MHz crystal in which the processor made
    /// [`TIMED_ADDITIONS`] additions.
    pub(crate) ticks: u32,
}

const PASSES: u32 = 1024;
const SHORT_LOOP: u32 = 16;
const LONG_LOOP: u32 = 48;

/// The additions that the check of the speed times, one in each cycle: those
/// that the longer of two loops makes more than the shorter one.
pub(crate) const TIMED_ADDITIONS: u32 = (LONG_LOOP - SHORT_LOOP) * PASSES;

#[cfg(target_os = "none")]
pub(crate) use device::set_up;

#[expect(
    unsafe_code,
    clippy::panic,
    reason = "the clock can be set only on the device, where the call is unsafe"
)]
#[cfg(not(target_os = "none"))]
pub(crate) unsafe fn set_up() -> Clock {
    panic!("the clock can be set only on the device");
}

#[cfg(target_os = "none")]
mod device {
    #![expect(
        unsafe_code,
        reason = "a processor instruction and code in RAM have no safe form"
    )]

    use core::arch::asm;

    use fm1::time::Timers;

    use super::{
        Clock, LONG_LOOP, PASSES, SHORT_LOOP,
        word::{RECORD_WORDS, Word, write_record},
    };

    const USE_PLL: u32 = 1 << 8;
    const SOURCE_FIELD: u32 = 0xff;
    const MAIN_PLL_SOURCE: u32 = 0x02;
    const SECOND_PLL_SOURCE: u32 = 0x06;

    // The bits that the sources name. A bootloader may leave the others in any
    // state, and nothing here changes them.
    const DIVIDER_FIELDS: u32 = 0x0003_0700;
    const PATH_FIELDS: u32 = 0x1c2;
    const SECOND_CONTROL_FIELDS: u32 = 0x0fc0_07ff;
    const SECOND_MULTIPLIER_FIELDS: u32 = 0x07f7_ffff;

    const SETTLING_US: u32 = 20;
    const TICKS_PER_US: u32 = Timers::CRYSTAL_HZ / 1_000_000;
    // A poll takes more than one cycle, and the processor runs at 360 MHz at
    // most, so the limit never cuts a wait short.
    const POLLS_PER_US: u32 = 360;

    // One more cycle in each pass of only one loop changes the result by 3.1 %,
    // and 360 MHz changes it by 11 %.
    const TOLERANCE_PERCENT: u32 = 4;

    // What the record says about this start.
    const SWITCHED: u32 = 1;
    const FOUND_SWITCHED: u32 = 2;
    const UNFINISHED: u32 = 3;
    const UNKNOWN_STATE: u32 = 0x10;
    const LOST_WRITE: u32 = 0x20;
    const STOPPED_CRYSTAL: u32 = 0x30;
    const WRONG_STATE: u32 = 0x40;
    const WRONG_SPEED: u32 = 0x50;

    const RECORD_MARKER: u32 = u32::from_le_bytes(*b"VBCK");
    const RECORD_VERSION: u32 = 1;
    const CHECK_SEED: u32 = 0x5aa5_c33c;
    const CHECK_FACTOR: u32 = 0x9e37_79b1;

    /// The ticks of the crystal that the check of the speed must find at
    /// 320 MHz. The emulator runs at a clock of its own and replaces the word.
    #[used]
    #[unsafe(link_section = ".clock_ticks")]
    static EXPECTED_TICKS: u32 = 2458;

    /// Brings the clock from the state in which the V15 bootloader leaves it to
    /// 320 MHz, or finds it there, and measures it. In every other case it stops
    /// for good, and the watchdog resets the chip. It leaves a record of either
    /// end in RAM that keeps its contents over a reset.
    ///
    /// # Safety
    ///
    /// Interrupts are masked, the watchdog runs, TIMER4 counts the crystal, and
    /// no peripheral that the clock drives is in use.
    pub(crate) unsafe fn set_up() -> Clock {
        // SAFETY: The place is a valid word. The read is volatile because the
        // emulator changes the word after the build.
        let expected = unsafe { (&raw const EXPECTED_TICKS).read_volatile() };
        switch_and_measure(expected, expected * TOLERANCE_PERCENT / 100)
    }

    // The clock of the flash changes meanwhile, so all of this code is in RAM
    // and calls nothing outside this function.
    #[inline(never)]
    #[unsafe(link_section = ".data.clock")]
    fn switch_and_measure(expected: u32, tolerance: u32) -> Clock {
        let found = State::read();
        let mut ticks = 0;
        // A switch that stops the processor leaves this record behind.
        store(UNFINISHED, ticks, &found);
        let result = set_up_from(&found, expected, tolerance, &mut ticks);
        let (Ok(number) | Err(number)) = result;
        store(number, ticks, &found);
        if result.is_err() {
            stop();
        }
        Clock {
            switched: number == SWITCHED,
            ticks,
        }
    }

    /// Returns [`SWITCHED`] or [`FOUND_SWITCHED`], or as the error the step that
    /// failed.
    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn set_up_from(
        found: &State,
        expected: u32,
        tolerance: u32,
        ticks: &mut u32,
    ) -> Result<u32, u32> {
        let mut result = FOUND_SWITCHED;
        if found.is(SECOND_PLL_SOURCE, 0x0940_022b, 0x0750_310c) {
            switch()?;
            if !State::read().is(MAIN_PLL_SOURCE, 0, 0) {
                return Err(WRONG_STATE);
            }
            result = SWITCHED;
        } else if !found.is(MAIN_PLL_SOURCE, 0, 0) {
            return Err(UNKNOWN_STATE);
        }
        *ticks = measure();
        if ticks.abs_diff(expected) > tolerance {
            return Err(WRONG_SPEED);
        }
        Ok(result)
    }

    /// The registers that set the clock.
    struct State {
        dividers: u32,
        path: u32,
        source: u32,
        main_control: u32,
        main_multiplier: u32,
        second_control: u32,
        second_multiplier: u32,
    }

    impl State {
        #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
        #[inline(always)]
        fn read() -> Self {
            Self {
                dividers: Word::BUS_DIVIDERS.read(),
                path: Word::CLOCK_PATH.read(),
                source: Word::CLOCK_SOURCE.read(),
                main_control: Word::MAIN_PLL_CONTROL.read(),
                main_multiplier: Word::MAIN_PLL_MULTIPLIER.read(),
                second_control: Word::SECOND_PLL_CONTROL.read(),
                second_multiplier: Word::SECOND_PLL_MULTIPLIER.read(),
            }
        }

        /// Returns whether the clock comes from `source`, with the second PLL set
        /// up in this way and everything else as both bootloaders leave it.
        #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
        #[inline(always)]
        fn is(&self, source: u32, second_control: u32, second_multiplier: u32) -> bool {
            self.source & SOURCE_FIELD == source
                && self.second_control & SECOND_CONTROL_FIELDS == second_control
                && self.second_multiplier & SECOND_MULTIPLIER_FIELDS == second_multiplier
                && self.main_control == 0x4540_0203
                && self.main_multiplier == 0x3f50_3026
                && self.dividers & DIVIDER_FIELDS == 0x0001_0200
                && self.path & PATH_FIELDS == 0x1c0
        }
    }

    /// Runs from the crystal while the source changes, and stops the second PLL
    /// only after nothing uses it any more.
    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn switch() -> Result<(), u32> {
        change(0, Word::CLOCK_PATH, USE_PLL, 0)?;
        settle(0)?;
        change(1, Word::CLOCK_SOURCE, SOURCE_FIELD, MAIN_PLL_SOURCE)?;
        change(2, Word::CLOCK_PATH, USE_PLL, USE_PLL)?;
        settle(1)?;
        change(3, Word::SECOND_PLL_CONTROL, SECOND_CONTROL_FIELDS, 0)?;
        change(4, Word::SECOND_PLL_MULTIPLIER, SECOND_MULTIPLIER_FIELDS, 0)
    }

    /// Sets the bits `fields` of a clock register to `value`, and fails when the
    /// register does not read back.
    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn change(index: u32, word: Word, fields: u32, value: u32) -> Result<(), u32> {
        let value = word.read() & !fields | value;
        word.write(value);
        // SAFETY: The instruction only waits until the write has arrived.
        unsafe { asm!("csync") };
        if word.read() == value {
            Ok(())
        } else {
            Err(LOST_WRITE + index)
        }
    }

    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn settle(index: u32) -> Result<(), u32> {
        let start = Word::CRYSTAL_COUNT.read();
        for _ in 0..SETTLING_US * POLLS_PER_US {
            if Word::CRYSTAL_COUNT.read().wrapping_sub(start) >= SETTLING_US * TICKS_PER_US {
                return Ok(());
            }
        }
        Err(STOPPED_CRYSTAL + index)
    }

    /// Returns the ticks for the additions alone, because what else the two loops
    /// contain cancels out. The first round only warms up.
    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn measure() -> u32 {
        let mut ticks = 0;
        for _ in 0..2 {
            let start = Word::CRYSTAL_COUNT.read();
            add_in_loop::<SHORT_LOOP>();
            let middle = Word::CRYSTAL_COUNT.read();
            add_in_loop::<LONG_LOOP>();
            let end = Word::CRYSTAL_COUNT.read();
            ticks = end
                .wrapping_sub(middle)
                .wrapping_sub(middle.wrapping_sub(start));
        }
        ticks
    }

    // Both loops start at a multiple of 32 bytes, and their lengths differ by a
    // multiple of 32, so the fetch of the branch costs the same in both.
    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn add_in_loop<const ADDITIONS: u32>() {
        // SAFETY: The loop only changes the two registers that it names.
        unsafe {
            asm!(
                ".p2align 5",
                "1:",
                ".rept {additions}",
                "r0 = r0 + 1",
                ".endr",
                "if (--r1 != 0) goto 1b",
                additions = const ADDITIONS,
                inout("r0") 0 => _,
                inout("r1") PASSES => _,
                options(nomem, nostack),
            );
        }
    }

    /// Writes the record for a host that reads the RAM in download mode. The
    /// last word covers the others.
    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn store(result: u32, ticks: u32, found: &State) {
        let mut words: [u32; RECORD_WORDS] = [
            RECORD_MARKER,
            RECORD_VERSION,
            result,
            ticks,
            found.dividers,
            found.path,
            found.source,
            found.main_control,
            found.main_multiplier,
            found.second_control,
            found.second_multiplier,
            0,
        ];
        let [body @ .., last] = &mut words;
        let mut check = CHECK_SEED;
        for word in body {
            let product = (check ^ *word).wrapping_mul(CHECK_FACTOR);
            check = product ^ (product >> 15);
        }
        *last = check;
        write_record(&words);
    }

    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    fn stop() -> ! {
        loop {
            core::hint::spin_loop();
        }
    }
}

/// The words at fixed addresses that the switch uses. No other code can make a
/// [`Word`](word::Word), so no safe call reaches another address.
#[cfg(target_os = "none")]
mod word {
    #![expect(
        unsafe_code,
        reason = "registers and RAM outside the memory of Rust need volatile access"
    )]

    use core::ptr::{with_exposed_provenance, with_exposed_provenance_mut};

    pub(super) const RECORD_WORDS: usize = 12;
    // Above the memory that the linker assigns, between the boot record and what
    // the test build keeps.
    const RECORD: usize = 0x01c7_f080;

    #[derive(Clone, Copy)]
    pub(super) struct Word(usize);

    impl Word {
        pub(super) const BUS_DIVIDERS: Self = Self(0x1_0008);
        pub(super) const CLOCK_PATH: Self = Self(0x1_000c);
        pub(super) const CLOCK_SOURCE: Self = Self(0x1_0014);
        pub(super) const CRYSTAL_COUNT: Self = Self(0x1_0804);
        pub(super) const MAIN_PLL_CONTROL: Self = Self(0x1_19a0);
        pub(super) const MAIN_PLL_MULTIPLIER: Self = Self(0x1_19a4);
        pub(super) const SECOND_PLL_CONTROL: Self = Self(0x1_19a8);
        pub(super) const SECOND_PLL_MULTIPLIER: Self = Self(0x1_19ac);

        #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
        #[inline(always)]
        pub(super) fn read(self) -> u32 {
            // SAFETY: Every value is a constant above, which names an aligned
            // register of the chip. Reading it has no effect.
            unsafe { with_exposed_provenance::<u32>(self.0).read_volatile() }
        }

        #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
        #[inline(always)]
        pub(super) fn write(self, value: u32) {
            // SAFETY: As for `read`. No register above changes the memory of Rust.
            unsafe { with_exposed_provenance_mut::<u32>(self.0).write_volatile(value) };
        }
    }

    #[expect(clippy::inline_always, reason = "code in RAM must not call flash")]
    #[inline(always)]
    pub(super) fn write_record(words: &[u32; RECORD_WORDS]) {
        let mut address = RECORD;
        for &word in words {
            // SAFETY: The linker leaves this aligned RAM free, and only this
            // function uses it.
            unsafe { with_exposed_provenance_mut::<u32>(address).write_volatile(word) };
            address += size_of::<u32>();
        }
    }
}
