//! The slot for an insert effect, which changes its effect while the track plays.

use core::mem;

use vave_dsp::Crossfade;
use vave_mod::{INSERT_PARAMETERS, InsertIndex, ModuleDescriptor, ModuleKind, Place};

use crate::{
    Fault, INSERT_SLOT_BYTES, TickBuffer, TrackReport,
    context::TickContext,
    insert::{Insert, InsertValues, ON},
};

/// One of the places of a track for an insert effect.
///
/// The slot follows the patch of the track. When the patch gets another kind of effect, when
/// [`renew`](Self::renew) announces a new one of the same kind, or when `On` changes, the old
/// and the new effect process the same signal, and the output moves from one to the other
/// over [`Crossfade::FRAMES`] frames. A new equalizer first processes the signal for as many
/// frames without being heard. The old effect keeps the parameters that it had. A change
/// during this time waits until it is over, and then only the newest one counts. An effect
/// that is off costs nothing.
///
/// # Examples
///
/// ```
/// use vave_engine::{DISTORTION, TrackReport, context::TickContext, slot::InsertSlot};
/// use vave_mod::{InsertIndex, Norm, PatchChange, Place, SongPosition, TrackModulation};
///
/// let index = InsertIndex::new(0)?;
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Insert(index), Some(&DISTORTION)))?;
/// let drive = modulation.patch().parameter(Place::Insert(index), 1);
/// modulation.apply(&PatchChange::Base(drive.ok_or("no drive")?, Norm::ONE))?;
/// modulation.tick(SongPosition::START);
///
/// let mut slot = InsertSlot::new(index);
/// let mut report = TrackReport::new();
/// let context = TickContext::new(&modulation, &[], 0.0);
/// let (mut left, mut right) = ([0.1; 32], [-0.1; 32]);
/// slot.process(&context, &mut report, &mut left, &mut right);
/// assert_eq!((left[31], right[31]), (1.0, -1.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct InsertSlot {
    index: InsertIndex,
    present: Insert,
    leaving: Option<Leaving>,
    /// The kind of the module in the patch, if the engine does not know it.
    unknown: Option<ModuleKind>,
    module: Module,
    /// Whether a module has entered the patch since the last tick.
    is_renewed: bool,
}

/// What the slot knows about the module in the patch, beside its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Module {
    /// The slot has processed nothing yet.
    First,
    /// The present effect belongs to this module, if both have the same kind.
    Known,
    /// The module entered the patch after the present effect began.
    New,
}

#[derive(Clone, Debug)]
struct Leaving {
    insert: Insert,
    /// The ticks until the fade begins.
    waiting: usize,
    fade: Crossfade,
}

const NO_VALUES: [f32; INSERT_PARAMETERS] = [0.0; INSERT_PARAMETERS];

/// What a slot reads of the patch and of the modulation in a tick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotTick {
    /// The kind of the effect that the patch asks for, or `None` for no effect.
    wanted: Option<ModuleKind>,
    is_renewed: bool,
    values: [f32; INSERT_PARAMETERS],
}

impl SlotTick {
    pub(crate) const EMPTY: Self = Self {
        wanted: None,
        is_renewed: false,
        values: NO_VALUES,
    };
}

const _: () = assert!(
    size_of::<InsertSlot>() <= INSERT_SLOT_BYTES,
    "a slot keeps to its share of the memory of a track"
);

impl InsertSlot {
    /// Creates a slot that takes the effect of the patch in its first tick, without a
    /// change from the plain signal.
    #[must_use]
    pub const fn new(index: InsertIndex) -> Self {
        Self {
            index,
            present: Insert::Empty,
            leaving: None,
            unknown: None,
            module: Module::First,
            is_renewed: false,
        }
    }

    /// Makes the slot change to a new effect in the next tick, even if it has the same kind.
    ///
    /// A caller uses this when a module enters the patch, which the slot cannot tell from new
    /// values of the module that was there. The new values can lie far from the old ones, and
    /// moving there within a tick would click. A slot that has processed nothing yet still
    /// takes its first effect at once. The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_engine::{DISTORTION, TrackReport, context::TickContext, slot::InsertSlot};
    /// use vave_mod::{InsertIndex, Norm, PatchChange, Place, SongPosition, TrackModulation};
    ///
    /// let index = InsertIndex::new(0)?;
    /// let place = Place::Insert(index);
    /// let mut modulation = TrackModulation::new();
    /// let mut slot = InsertSlot::new(index);
    /// let mut last = [0.0; 2];
    /// for (output, drive) in last.iter_mut().zip([Norm::ZERO, Norm::ONE]) {
    ///     modulation.apply(&PatchChange::Module(place, Some(&DISTORTION)))?;
    ///     slot.renew();
    ///     let drive_place = modulation.patch().parameter(place, 1).ok_or("no drive")?;
    ///     modulation.apply(&PatchChange::Base(drive_place, drive))?;
    ///     modulation.tick(SongPosition::START);
    ///
    ///     let context = TickContext::new(&modulation, &[], 0.0);
    ///     let (mut left, mut right) = ([0.1; 32], [0.1; 32]);
    ///     slot.process(&context, &mut TrackReport::new(), &mut left, &mut right);
    ///     *output = left[31];
    /// }
    /// assert!(last[1] < 0.2, "the first tick of the change is almost the old sound");
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub const fn renew(&mut self) {
        self.is_renewed = true;
    }

    /// Forgets every effect and takes that of the patch in the next tick, like a new slot.
    ///
    /// A module that the engine does not know is not counted again.
    pub(crate) const fn restart(&mut self) {
        *self = Self {
            unknown: self.unknown,
            ..Self::new(self.index)
        };
    }

    /// Sends the next tick of both channels through the effect.
    ///
    /// `context` holds the modulation after its tick. The samples have to be finite. A
    /// module of a kind that the engine does not know has no effect and counts one
    /// [`Fault::UnknownModule`]. The function is safe to call in the audio path.
    pub fn process(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        let is_renewed = mem::take(&mut self.is_renewed);
        let (kind, values) = self.wanted(context, report).unzip();
        let values = InsertValues(values.unwrap_or(&NO_VALUES));
        self.run(kind, is_renewed, values, left, right);
    }

    /// Writes what the slot needs of a tick into `tick`, which is empty, for a later call of
    /// [`play`](Self::play).
    ///
    /// A caller can read several ticks, one after another, before it plays the first of them.
    pub(crate) fn read(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        tick: &mut SlotTick,
    ) {
        tick.is_renewed = mem::take(&mut self.is_renewed);
        if let Some((kind, values)) = self.wanted(context, report) {
            tick.wanted = Some(kind);
            for (target, value) in tick.values.iter_mut().zip(values) {
                *target = *value;
            }
        }
    }

    /// Sends a tick of both channels through the effect, like [`process`](Self::process).
    pub(crate) fn play(&mut self, tick: &SlotTick, left: &mut TickBuffer, right: &mut TickBuffer) {
        let values = InsertValues(&tick.values);
        self.run(tick.wanted, tick.is_renewed, values, left, right);
    }

    fn run(
        &mut self,
        wanted: Option<ModuleKind>,
        is_renewed: bool,
        values: InsertValues<'_>,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        if wanted.is_none() && self.leaving.is_none() && self.present.is(None) {
            self.module = Module::Known;
            return;
        }
        if is_renewed && self.module != Module::First {
            self.module = Module::New;
        }
        let is_same = self.present.is(wanted) && (wanted.is_none() || self.module == Module::Known);
        if is_same {
            self.module = Module::Known;
            self.present.set(values);
        } else if self.leaving.is_none() {
            let mut next = Insert::new(wanted, values);
            next.start_from(left, right);
            let warm_up = next.warm_up_ticks();
            let last = mem::replace(&mut self.present, next);
            if self.module != Module::First {
                self.leaving = Some(Leaving {
                    insert: last,
                    waiting: warm_up,
                    fade: Crossfade::new(),
                });
            }
            self.module = Module::Known;
        }
        let Some(Leaving {
            insert,
            waiting,
            fade,
        }) = &mut self.leaving
        else {
            self.present.process(left, right);
            return;
        };
        let mut old = [*left, *right];
        let [old_left, old_right] = &mut old;
        insert.process(old_left, old_right);
        self.present.process(left, right);
        if *waiting > 0 {
            *waiting -= 1;
            [*left, *right] = old;
            return;
        }
        fade.process(&old, left, right);
        if fade.is_over() {
            self.leaving = None;
        }
    }

    /// Returns the kind of the effect that the patch asks for with the values of its
    /// parameters, or `None` for no effect.
    fn wanted<'a>(
        &mut self,
        context: &TickContext<'a>,
        report: &mut TrackReport,
    ) -> Option<(ModuleKind, &'a [f32; INSERT_PARAMETERS])> {
        let (patch, place) = (context.modulation().patch(), Place::Insert(self.index));
        let kind = patch.module(place).map(ModuleDescriptor::kind);
        let unknown = kind.filter(|kind| !Insert::is_known(*kind));
        if unknown.is_some() && unknown != self.unknown {
            report.record(Fault::UnknownModule);
        }
        self.unknown = unknown;
        if unknown.is_some() {
            return None;
        }
        let switch = patch.parameter(place, ON)?;
        let is_on = context.modulation().track_value(switch) < 0.5;
        let values = context.modulation().track_values(switch);
        is_on.then_some((kind?, values.unwrap_or(&NO_VALUES)))
    }
}
