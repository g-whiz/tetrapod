//! The slot for an insert effect, which changes its effect while the track plays.

use core::{mem, slice};

use vave_dsp::{Crossfade, spectrum::Ring};
use vave_mod::{
    INSERTS, InsertIndex, ModuleDescriptor, ModuleKind, ParameterIndex, Patch, Place,
    TrackModulation,
};
use vave_seq::TICKS;

use crate::{
    Fault, INSERT_SLOT_BYTES, TickBuffer, TrackReport,
    context::TickContext,
    insert::{Insert, InsertValues, ON},
};

/// One of the places of a track for an insert effect.
///
/// The slot follows the patch of the track. When the patch gets another kind of effect, when
/// [`renew`](Self::renew) announces a new one of the same kind, when a band of an equalizer gets
/// another type, or when `On` changes, the old and the new effect process the same signal, and
/// the output moves from one to the other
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
/// let drive = modulation.patch().parameter(Place::Insert(index), 2);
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
    /// The module that the patch had at the last [`follow`](Self::follow).
    found: SlotModule,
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

/// The module of a slot that the engine knows, with its first parameter, which switches it
/// off.
#[derive(Clone, Copy, Debug)]
struct SlotModule(Option<(&'static ModuleDescriptor, ParameterIndex)>);

#[derive(Clone, Debug)]
struct Leaving {
    insert: Insert,
    /// The ticks until the fade begins.
    waiting: usize,
    fade: Crossfade,
}

impl Leaving {
    /// Fades from this insert to the present one, and returns whether the fade is over.
    #[inline(never)]
    fn fade_to(
        &mut self,
        present: &mut Insert,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) -> bool {
        let mut old = [*left, *right];
        let [old_left, old_right] = &mut old;
        self.insert.process(old_left, old_right);
        present.process(left, right);
        if self.waiting > 0 {
            self.waiting -= 1;
            [*left, *right] = old;
            return false;
        }
        self.fade.process(&old, left, right);
        self.fade.is_over()
    }
}

/// What a slot reads of the patch and of the modulation in a tick.
#[derive(Clone, Copy, Debug)]
struct SlotTick {
    /// The kind and the values of the effect that the patch asks for, or `None` for no effect,
    /// which leaves the memory of the values unwritten.
    wanted: Option<(ModuleKind, InsertValues)>,
    is_renewed: bool,
}

impl SlotTick {
    /// Creates a tick without an effect.
    #[inline]
    const fn empty() -> Self {
        Self {
            wanted: None,
            is_renewed: false,
        }
    }

    fn kind(&self) -> Option<ModuleKind> {
        self.wanted.as_ref().map(|(kind, _)| *kind)
    }

    fn values(&self) -> &InsertValues {
        self.wanted
            .as_ref()
            .map_or(const { &InsertValues::NONE }, |(_, values)| values)
    }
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
            present: Insert::EMPTY,
            leaving: None,
            unknown: None,
            module: Module::First,
            found: SlotModule(None),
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
    ///     let drive_place = modulation.patch().parameter(place, 2).ok_or("no drive")?;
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
            found: self.found,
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
        let mut tick = SlotTick::empty();
        self.follow(context.modulation().patch(), report);
        self.read(context.modulation(), &mut tick);
        self.play(&tick, left, right);
    }

    /// Reads what the slot needs of a tick, for a later call of [`play`](Self::play).
    #[inline]
    fn read(&mut self, modulation: &TrackModulation, tick: &mut SlotTick) {
        tick.is_renewed = mem::take(&mut self.is_renewed);
        tick.wanted = None;
        if let Some((module, switch)) = self.found.0
            && modulation.track_value(switch) < 0.5
            && let Some(values) = modulation.track_values(switch)
        {
            let values = InsertValues::read(values, module.parameters().len());
            tick.wanted = Some((module.kind(), values));
        }
    }

    /// Sends a tick of both channels through the effect.
    fn play(&mut self, tick: &SlotTick, left: &mut TickBuffer, right: &mut TickBuffer) {
        let wanted = tick.kind();
        if wanted.is_none() && self.leaving.is_none() && self.present.is(None) {
            self.module = Module::Known;
            return;
        }
        if tick.is_renewed && self.module != Module::First {
            self.module = Module::New;
        }
        let is_same = self.present.is(wanted)
            && (wanted.is_none() || self.module == Module::Known)
            && self.present.can_follow(tick.values());
        if is_same {
            self.module = Module::Known;
            self.present.set(tick.values());
        } else if self.leaving.is_none() {
            self.change(tick, left, right);
        }
        if let Some(leaving) = &mut self.leaving {
            if leaving.fade_to(&mut self.present, left, right) {
                self.leaving = None;
            }
        } else {
            self.present.process(left, right);
        }
    }

    /// Starts the insert that a tick asks for. This is rare, so the code stays out of that of
    /// each tick.
    #[inline(never)]
    fn change(&mut self, tick: &SlotTick, left: &TickBuffer, right: &TickBuffer) {
        let mut next = Insert::new(tick.kind(), tick.values());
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

    /// Finds the module of the slot in the patch, and counts one that the engine does not know.
    ///
    /// The function stays a call, so that the three slots share its code.
    #[inline(never)]
    fn follow(&mut self, patch: &Patch, report: &mut TrackReport) {
        let place = Place::Insert(self.index);
        let module = patch.module(place);
        let kind = module.map(ModuleDescriptor::kind);
        let unknown = kind.filter(|kind| !Insert::is_known(*kind));
        if unknown.is_some() && unknown != self.unknown {
            report.record(Fault::UnknownModule);
        }
        self.unknown = unknown;
        let known = module.filter(|_| unknown.is_none());
        self.found = SlotModule(known.zip(patch.parameter(place, ON)));
    }
}

/// The insert slots of a track, which process a block in the order of their numbers.
///
/// A track reads the values of every tick while its modulation runs, and then sends the whole
/// block through one slot after another. Only the code of one effect then has to stay in the
/// instruction cache. The result is the same as that of [`InsertSlot::process`] for each slot
/// in each tick.
///
/// # Examples
///
/// ```
/// use vave_engine::{
///     DISTORTION, TrackReport, context::TickContext, slot::{InsertTicks, Inserts},
/// };
/// use vave_mod::{InsertIndex, Norm, PatchChange, Place, SongPosition, TrackModulation};
///
/// let place = Place::Insert(InsertIndex::new(2)?);
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(place, Some(&DISTORTION)))?;
/// let drive = modulation.patch().parameter(place, 2).ok_or("no drive")?;
/// modulation.apply(&PatchChange::Base(drive, Norm::ONE))?;
///
/// let (mut inserts, mut report) = (Inserts::new(), TrackReport::new());
/// inserts.follow(modulation.patch(), &mut report);
/// let mut ticks = InsertTicks::new();
/// for tick in ticks.ticks_mut() {
///     modulation.tick(SongPosition::START);
///     inserts.read(&TickContext::new(&modulation, &[], 0.0), tick);
/// }
/// let (mut left, mut right) = ([[0.1; 32]; 4], [[-0.1; 32]; 4]);
/// inserts.play(&ticks, &mut left, &mut right, None);
/// assert_eq!((left[3][31], right[3][31]), (1.0, -1.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Inserts([InsertSlot; INSERTS]);

/// What the insert slots of a track read in each tick of a block.
#[derive(Clone, Copy, Debug)]
pub struct InsertTicks([InsertTick; TICKS]);

/// What the insert slots of a track read in one tick.
#[derive(Clone, Copy, Debug)]
pub struct InsertTick([SlotTick; INSERTS]);

impl InsertTicks {
    /// Creates a block that has read nothing, in which the inserts leave the sound as it is.
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self([InsertTick([SlotTick::empty(); INSERTS]); TICKS])
    }

    /// Returns the ticks in their order.
    #[inline]
    pub fn ticks_mut(&mut self) -> slice::IterMut<'_, InsertTick> {
        self.0.iter_mut()
    }
}

impl Default for InsertTicks {
    fn default() -> Self {
        Self::new()
    }
}

/// The slots of a track before the first tick.
const NEW_SLOTS: [InsertSlot; INSERTS] = [new_slot::<0>(), new_slot::<1>(), new_slot::<2>()];

const fn new_slot<const INDEX: u8>() -> InsertSlot {
    const {
        match InsertIndex::new(INDEX) {
            Ok(index) => InsertSlot::new(index),
            Err(_) => panic!("a track has no such slot"),
        }
    }
}

impl Default for Inserts {
    fn default() -> Self {
        Self::new()
    }
}

impl Inserts {
    /// Creates slots that take the effects of the patch in their first tick.
    #[must_use]
    pub const fn new() -> Self {
        Self(NEW_SLOTS)
    }

    /// Makes a slot change to a new effect, as [`InsertSlot::renew`] does.
    pub fn renew(&mut self, index: InsertIndex) {
        if let Some(slot) = self.0.get_mut(usize::from(index.number())) {
            slot.renew();
        }
    }

    /// Forgets every effect and takes those of the patch in the next tick, like new slots.
    pub(crate) fn restart(&mut self) {
        self.0.iter_mut().for_each(InsertSlot::restart);
    }

    /// Finds the modules of the slots in the patch.
    ///
    /// A caller uses this after a module of an insert has changed, or after another patch was
    /// loaded. New values and connections need no call. A module of a kind that the engine does
    /// not know counts one [`Fault::UnknownModule`]. The function is safe to call in the audio
    /// path.
    pub fn follow(&mut self, patch: &Patch, report: &mut TrackReport) {
        for slot in &mut self.0 {
            slot.follow(patch, report);
        }
    }

    /// Reads what the slots need of the present tick of the modulation in `context`.
    ///
    /// The modules are those of the last call of [`follow`](Self::follow). The function is safe
    /// to call in the audio path.
    #[inline]
    pub fn read(&mut self, context: &TickContext<'_>, tick: &mut InsertTick) {
        for (slot, tick) in self.0.iter_mut().zip(&mut tick.0) {
            slot.read(context.modulation(), tick);
        }
    }

    /// Sends a block of both channels through the slots, with the values that
    /// [`read`](Self::read) found for each tick. The ring of `tap` gets what comes out of its slot.
    ///
    /// The samples have to be finite. The function is safe to call in the audio path.
    pub fn play(
        &mut self,
        ticks: &InsertTicks,
        left: &mut [TickBuffer; TICKS],
        right: &mut [TickBuffer; TICKS],
        tap: Option<(InsertIndex, &Ring)>,
    ) {
        for (index, slot) in self.0.iter_mut().enumerate() {
            let channels = left.iter_mut().zip(&mut *right);
            for (InsertTick(tick), (left, right)) in ticks.0.iter().zip(channels) {
                if let Some(tick) = tick.get(index) {
                    slot.play(tick, left, right);
                }
            }
            if let Some((tapped, ring)) = tap
                && usize::from(tapped.number()) == index
            {
                ring.add(left.as_flattened(), right.as_flattened());
            }
        }
    }
}
