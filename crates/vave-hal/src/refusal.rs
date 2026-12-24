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
    /// The second processor is not held.
    SecondProcessor = 3, "second processor not held";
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
    /// The write-protect pin or the hold pin of the chip is not driven high.
    Pins = 14, "flash pins not driven";
    /// The chip did not take over the protection of the boot area.
    Protection = 15, "boot area not protected";
    /// The chip has another identifier than expected.
    Chip = 16, "unknown flash chip";
    /// The installed application reaches into the store, or has no valid header.
    Application = 17, "application in the way";
    /// The counter that every time limit depends on stands still.
    Timer = 18, "timer stopped";
    /// The window shows other bytes than the chip holds.
    Window = 19, "window shows other bytes";
    /// The routine in RAM differs from its original, or the image holds none.
    Routine = 20, "no intact routine in ram";
}

impl core::error::Error for Refusal {}
