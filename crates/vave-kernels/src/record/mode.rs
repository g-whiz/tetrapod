use super::FieldError;

macro_rules! axis {
    ($(#[$doc:meta])* $name:ident { $($(#[$case_doc:meta])* $case:ident = $number:literal,)+ }) => {
        $(#[$doc])*
        #[expect(
            clippy::exhaustive_enums,
            reason = "a new condition has to be handled wherever a case is chosen or read"
        )]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($(#[$case_doc])* $case,)+
        }

        impl $name {
            const fn number(self) -> u16 {
                match self {
                    $(Self::$case => $number,)+
                }
            }

            const fn from_number(number: u16) -> Result<Self, FieldError> {
                match number {
                    $($number => Ok(Self::$case),)+
                    _ => Err(FieldError),
                }
            }
        }
    };
}

axis! {
    /// The processor core that runs a case.
    Core {
        /// The core that also serves the interrupts of the firmware.
        Cpu0 = 0,
        /// The core that only renders audio.
        Cpu1 = 1,
    }
}

axis! {
    /// The memory that holds the code of a case.
    Placement {
        /// The flash, which the core reads through its cache.
        Flash = 0,
        /// The RAM.
        Ram = 1,
    }
}

axis! {
    /// The input of a kernel.
    Input {
        /// Noise at full scale.
        FullScale = 0,
        /// Silence from the start.
        Silence = 1,
        /// Silence after noise, while the output of the kernel decays.
        Tail = 2,
    }
}

axis! {
    /// What the caches hold when a block starts.
    Cache {
        /// The code and the data of the block before, which ran the same kernel.
        Warm = 0,
        /// Code and data that have nothing to do with the kernel.
        Cold = 1,
        /// Half as much of them as in [`Cold`](Self::Cold). The same time as there
        /// shows that a cold cache holds nothing of the kernel.
        HalfCold = 2,
    }
}

axis! {
    /// What the other core does during a case.
    OtherCore {
        /// Nothing.
        Idle = 0,
        /// It renders its share of all tracks.
        FullLoad = 1,
        /// It reads from random places in flash.
        FlashReads = 2,
    }
}

/// The conditions under which a case ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    core: Core,
    placement: Placement,
    input: Input,
    cache: Cache,
    other_core: OtherCore,
}

impl Mode {
    /// Creates a mode from its conditions.
    #[must_use]
    pub const fn new(
        core: Core,
        placement: Placement,
        input: Input,
        cache: Cache,
        other_core: OtherCore,
    ) -> Self {
        Self {
            core,
            placement,
            input,
            cache,
            other_core,
        }
    }

    /// Returns the core that ran the case.
    #[must_use]
    pub const fn core(self) -> Core {
        self.core
    }

    /// Returns the memory that held the code.
    #[must_use]
    pub const fn placement(self) -> Placement {
        self.placement
    }

    /// Returns the input of the kernel.
    #[must_use]
    pub const fn input(self) -> Input {
        self.input
    }

    /// Returns what the caches held.
    #[must_use]
    pub const fn cache(self) -> Cache {
        self.cache
    }

    /// Returns what the other core did.
    #[must_use]
    pub const fn other_core(self) -> OtherCore {
        self.other_core
    }

    pub(super) const fn bits(self) -> u16 {
        self.core.number()
            | self.placement.number() << 1
            | self.input.number() << 2
            | self.cache.number() << 4
            | self.other_core.number() << 6
    }

    pub(super) fn from_bits(bits: u16) -> Result<Self, FieldError> {
        if bits >> 8 != 0 {
            return Err(FieldError);
        }
        Ok(Self {
            core: Core::from_number(bits & 1)?,
            placement: Placement::from_number(bits >> 1 & 1)?,
            input: Input::from_number(bits >> 2 & 3)?,
            cache: Cache::from_number(bits >> 4 & 3)?,
            other_core: OtherCore::from_number(bits >> 6 & 3)?,
        })
    }
}
