macro_rules! refusals {
    ($($(#[$doc:meta])* $name:ident = $code:literal, $text:literal;)*) => {
        /// The reason why the driver did not begin an operation. The flash holds what it held
        /// before.
        #[non_exhaustive]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u32)]
        pub enum Refusal {
            $($(#[$doc])* $name = $code,)*
        }

        impl Refusal {
            /// Returns the refusal with a code that a routine has returned.
            pub(crate) const fn from_code(code: u32) -> Option<Self> {
                match code {
                    $($code => Some(Self::$name),)*
                    _ => None,
                }
            }
        }

        impl core::fmt::Display for Refusal {
            fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                formatter.write_str(match self {
                    $(Self::$name => $text,)*
                })
            }
        }
    };
}

refusals! {
    /// The caller has not opened the flash.
    Closed = 1, "flash not opened";
    /// The code does not run on the first processor.
    Processor = 2, "wrong processor";
    /// The second processor is neither held nor waits in RAM.
    SecondProcessor = 3, "second processor not stopped";
    /// The memory-copy unit is at work.
    CopyUnit = 4, "memory-copy unit busy";
    /// The entry of exceptions does not lie in RAM, or is not the expected one.
    ExceptionEntry = 5, "wrong entry of exceptions";
    /// The last feed of the watchdog is too old.
    Watchdog = 6, "watchdog not fed";
    /// The audio buffer holds a sound, or lies outside RAM.
    Sound = 7, "sound in the audio buffer";
    /// The main loop, the audio path, or the USB poll has not reported in time.
    Reports = 8, "a path has stopped";
    /// The controller of the window has another setting than expected.
    Controller = 9, "unexpected flash controller";
    /// The cache or the controller of the window does not come to rest.
    Busy = 10, "flash controller busy";
    /// SPI0 does not finish a byte. The driver stays off until the next start.
    Bus = 11, "no answer on the flash bus";
    /// The place, the sector, or the page does not exist.
    Address = 12, "address outside the store";
    /// The status registers of the chip hold other values than expected.
    Status = 13, "unexpected status of the flash chip";
    /// The chip has another identifier than expected.
    Chip = 14, "unknown flash chip";
    /// The installed application reaches into the store, or has no valid header.
    Application = 15, "application in the way";
    /// The counter that every time limit depends on stands still.
    Timer = 16, "timer stopped";
    /// The window shows other bytes than the chip holds.
    Window = 17, "window shows other bytes";
    /// The routine in RAM differs from its original, or the image holds none.
    Routine = 18, "no intact routine in ram";
    /// A read without the window gives other bytes than the window shows at the same address.
    Addresses = 19, "wrong address on the flash bus";
    /// The caller has found no count of the battery or one that is too low. The driver itself
    /// does not know it.
    Battery = 20, "battery low";
    /// A caller that writes one sector has found a project in its place. The driver itself does
    /// not look for one.
    Project = 21, "project in the way";
    /// A reset has ended the last erase or page before the chip had finished it. The caller
    /// learns that at the start, and the driver itself does not know it.
    Interrupted = 22, "reset during a write";
}

impl core::error::Error for Refusal {}
