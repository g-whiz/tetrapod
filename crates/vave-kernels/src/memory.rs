use vave_mod::TrackModulation;
use vave_project::{PLACE_BYTES, PLACES};

use crate::{
    LINE_SAMPLES,
    engine::{self, kit, song},
    load::{DELAY_SAMPLES, FullLoad, Lines},
    project, sequencer,
};

/// Declares the states that share one place of [`States`], one line for each. Every type has
/// a constant function `new`.
macro_rules! states {
    ($place:ident: $any:ident as $all:ident { $($name:ident($state:ty),)+ }) => {
        /// One of the states. A parameter stands for the type of each, so that the lint on
        /// the sizes of variants, whose result would change with each new state, is silent.
        ///
        /// The first variant has the tag 0, so that a new memory consists of zeros and takes
        /// no flash in an image.
        #[derive(Clone, Debug)]
        #[repr(u8)]
        enum $any<$($name),+> {
            Empty,
            $($name($name),)+
        }

        type $all = $any<$($state),+>;

        $(impl Shared for $state {
            fn replace(states: &mut States) {
                const NEW: $all = $all::$name(<$state>::new());
                states.clear();
                states.$place = NEW;
            }

            fn find(states: &mut States) -> Option<&mut Self> {
                if let $all::$name(state) = &mut states.$place {
                    Some(state)
                } else {
                    None
                }
            }
        })+
    };
}

states! {
    large: AnyLarge as Large {
        Load(FullLoad),
        Sequencer(sequencer::State),
        Project(project::State),
        Instruments(engine::State),
        Mixer(engine::mixer::State),
    }
}

states! {
    small: AnySmall as Small {
        Track(TrackModulation),
        Store(project::StoreState),
        Kit(kit::State),
        Inserts(engine::InsertState),
    }
}

/// The places of the states, of which at most one holds a state.
///
/// An image holds a constant for each state, and every one of them is as large as the
/// largest state in its place. States that are much smaller therefore have a place of their
/// own.
#[derive(Clone, Debug)]
struct States {
    large: Large,
    small: Small,
}

impl States {
    const fn new() -> Self {
        Self {
            large: Large::Empty,
            small: Small::Empty,
        }
    }

    fn clear(&mut self) {
        self.large = Large::Empty;
        self.small = Small::Empty;
    }
}

/// A state of a kernel that shares its memory with the others.
trait Shared: Sized + 'static {
    /// Stores a new state of this type in place of the one that is there.
    ///
    /// The new state is a constant that the compiler copies into its place, because it
    /// would take more than the stack of the device.
    fn replace(states: &mut States);

    /// Returns the state if the memory holds one of this type.
    fn find(states: &mut States) -> Option<&mut Self>;
}

/// The flash places of a store that keeps its projects in RAM.
pub(crate) type StorePlaces = [[u8; PLACE_BYTES]; PLACES];

/// What a kernel gets for its run: its own state as new, and the rest empty.
#[derive(Debug)]
pub(crate) struct Lent<'a, S> {
    pub(crate) state: &'a mut S,
    pub(crate) line: &'a mut [i16; LINE_SAMPLES],
    pub(crate) delay: &'a mut [i16; DELAY_SAMPLES],
    pub(crate) places: &'a mut StorePlaces,
}

/// The place of the state of a song.
///
/// The representation gives the empty place a tag of zero. An empty memory then holds only
/// zeros, and an image does not store it in flash.
#[derive(Clone, Debug)]
#[repr(u8)]
#[expect(
    clippy::large_enum_variant,
    reason = "the memory is a static of the device, which has no heap"
)]
enum SongPlace {
    Empty = 0,
    Song(song::State),
}

/// The memory that a caller lends to the kernels.
///
/// Only one kernel runs at a time, so the states of the kernels share their places, which
/// are as large as the largest state in each. Each start of a kernel replaces the whole state
/// and empties the lines and the places of the store.
///
/// The places of the store are no part of a state, because the constant of each state would
/// then hold them. The state of a song is the largest one and has a place of its own for the
/// same reason.
///
/// A device image keeps the memory in a static, because its stack is far smaller and
/// lies above that of the interrupts.
#[derive(Clone, Debug)]
pub struct Memory {
    states: States,
    song: SongPlace,
    line: [i16; LINE_SAMPLES],
    delay: [i16; DELAY_SAMPLES],
    places: StorePlaces,
}

impl Memory {
    /// Creates the memory.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a device image calls this only for a static, and a host thread has a far larger stack"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            states: States::new(),
            song: SongPlace::Empty,
            line: [0; LINE_SAMPLES],
            delay: [0; DELAY_SAMPLES],
            places: [[0; PLACE_BYTES]; PLACES],
        }
    }

    /// Lends the parts that the kernels of blocks and of the module [`load`](crate::load)
    /// use. Everything that the memory held before is gone.
    pub fn engine(&mut self) -> EngineMemory<'_> {
        let Lent {
            state, line, delay, ..
        } = self.start();
        EngineMemory::new(state, line, delay)
    }

    /// Replaces the state of the last kernel with a new one of the type `S`.
    #[expect(
        private_bounds,
        reason = "only the table of this module says which types share the memory"
    )]
    pub(crate) fn start<S: Shared>(&mut self) -> Lent<'_, S> {
        S::replace(&mut self.states);
        self.song = SongPlace::Empty;
        clear(&mut self.line);
        clear(&mut self.delay);
        for place in &mut self.places {
            place.fill(0);
        }
        #[expect(
            clippy::unreachable,
            reason = "the table gives each type one variant, which the line above stored"
        )]
        let Some(state) = S::find(&mut self.states) else {
            unreachable!("the state is not the one that was stored");
        };
        Lent {
            state,
            line: &mut self.line,
            delay: &mut self.delay,
            places: &mut self.places,
        }
    }

    /// Replaces the state of the last kernel with a new engine and its sequencer.
    pub(crate) fn start_song(&mut self) -> Lent<'_, song::State> {
        #[expect(
            clippy::large_const_arrays,
            reason = "moving a copy out of a static would take more than the stack"
        )]
        const NEW: SongPlace = SongPlace::Song(song::State::new());
        self.states.clear();
        self.song = NEW;
        clear(&mut self.line);
        clear(&mut self.delay);
        for place in &mut self.places {
            place.fill(0);
        }
        #[expect(clippy::unreachable, reason = "the constant holds a state")]
        let SongPlace::Song(state) = &mut self.song else {
            unreachable!("the state is not the one that was stored");
        };
        Lent {
            state,
            line: &mut self.line,
            delay: &mut self.delay,
            places: &mut self.places,
        }
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

/// What the kernels of blocks and of the module [`load`](crate::load) need, borrowed from
/// a [`Memory`] or from statics of a program without room for the rest.
#[derive(Debug)]
pub struct EngineMemory<'a> {
    load: &'a mut FullLoad,
    line: &'a mut [i16; LINE_SAMPLES],
    delay: &'a mut [i16; DELAY_SAMPLES],
}

impl<'a> EngineMemory<'a> {
    /// Combines the parts. What they hold has no effect.
    pub const fn new(
        load: &'a mut FullLoad,
        line: &'a mut [i16; LINE_SAMPLES],
        delay: &'a mut [i16; DELAY_SAMPLES],
    ) -> Self {
        Self { load, line, delay }
    }

    /// Returns the line for a [`BlockKernel`](crate::BlockKernel), which is empty.
    pub fn empty_line(&mut self) -> &mut [i16; LINE_SAMPLES] {
        clear(self.line);
        self.line
    }

    /// Returns the full load and the memory of its shared effects, which is empty.
    ///
    /// [`FullLoad::start`] sets the load up.
    pub fn full_load(&mut self) -> (&mut FullLoad, Lines<'_>) {
        clear(self.delay);
        clear(self.line);
        self.full_load_as_it_is()
    }

    /// Returns the full load and the memory of its shared effects with their content.
    pub(crate) const fn full_load_as_it_is(&mut self) -> (&mut FullLoad, Lines<'_>) {
        (self.load, Lines::new(self.delay, self.line))
    }
}

/// Fills a line with silence.
///
/// The function stays a call for each line. The compiler would otherwise join them
/// into sizes that a check of a program takes for addresses of registers.
#[inline(never)]
fn clear(line: &mut [i16]) {
    line.fill(0);
}
