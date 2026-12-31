//! The sampler, which plays chops of recordings.

mod stretch;
mod voice;

use vave_dsp::RingDown;
use vave_mod::{Patch, Place, TrackModulation, VOICES, VoiceIndex};
use vave_seq::{NoteEnd, NoteStart};

use crate::{
    Fault, INSTRUMENT_BYTES, Recording, SAMPLER, SAMPLER_VOICES, SampleFormat, TickBuffer,
    TrackReport,
    chops::{Chop, ChopSettings, Chops},
    context::{ParameterTable, TickContext, table_size},
    note::note_values,
    overload::{Cycles, TrackPlan, VoiceLoad},
    voices::{LastTicks, Placement, Previous, Tail, Voices, is_silent},
};
use voice::{Shifts, Values, Voice};

type Table = ParameterTable<{ table_size(&SAMPLER) }>;

/// The state of a sampler with the parameters of [`SAMPLER`].
///
/// The number of a note selects a chop, from 0 to 15. At most [`SAMPLER_VOICES`] chops sound at a
/// time. A chop that starts ends the sounding one with the same number and those in its
/// [choke group](crate::chops::ChopSettings::choke_group). If both voices still sound then, the
/// quieter chop ends, and the older one of two that are equally loud. An ended chop fades out, or
/// goes on in a [`RingDown`] while the end of another chop fades out. A chop that reaches its end
/// fades out before it, over up to [`FadeOut::FRAMES`](vave_dsp::FadeOut::FRAMES) frames, so what
/// follows in the recording is never heard. The [settings](crate::chops::ChopSettings) of the chop say how it
/// sounds until then, and a change of them reaches a chop that sounds already.
///
/// In each control tick, the caller passes the notes, moves the modulation on, renders the
/// tick, and finishes it, in this order. All functions but [`new`](Self::new) are safe to
/// call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::{
///     SAMPLER, Recording, SampleFormat, TrackReport, chops::Chop, context::TickContext,
///     sampler::Sampler,
/// };
/// use vave_mod::{PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation};
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut data = [0; 384];
/// data[192..194].copy_from_slice(&16_384_i16.to_le_bytes());
/// let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_117.0, 1010, 1)?];
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Instrument, Some(&SAMPLER)))?;
/// let mut sampler = Sampler::new(modulation.patch());
/// sampler.chops_mut().set(1, Some(Chop::new(0, 505, 1010)?))?;
///
/// let number = NoteNumber::new(1)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let note = NoteStart::new(Frame::new(0)?, NoteId::new(0), number, pitch, 0);
/// sampler.note_on(note, &recordings, &mut modulation);
///
/// modulation.tick(SongPosition::START);
/// let mut report = TrackReport::new();
/// let (mut left, mut right) = ([0.0; TICK_FRAMES as usize], [0.0; TICK_FRAMES as usize]);
/// let context = TickContext::new(&modulation, &recordings, 0.0);
/// sampler.render(&context, &mut report, &mut left, &mut right);
/// sampler.finish_tick(&mut modulation);
/// assert!(left.iter().all(|sample| *sample > 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Sampler {
    table: Table,
    chops: Chops,
    voices: Voices,
    /// How many chops may sound at once.
    limit: u8,
    slots: [Slot; SAMPLER_VOICES],
    tail: Tail,
    /// The place of the older one of the last two ticks of each voice.
    older: usize,
    ring_down: RingDown,
}

/// The state of a voice.
#[derive(Clone, Debug)]
struct Slot {
    voice: Option<Voice>,
    next: Option<Next>,
    last_ticks: LastTicks,
}

impl Slot {
    const FREE: Self = Self {
        voice: None,
        next: None,
        last_ticks: LastTicks::SILENT,
    };

    /// Returns the settings of the chop that sounds or starts, as they were in the last tick.
    fn settings(&self) -> Option<ChopSettings> {
        let next = self.next.map(|next| next.chop);
        let chop = next.or_else(|| self.voice.as_ref().map(Voice::chop))?;
        Some(chop.settings())
    }

    /// Ends the chop of the slot, which goes on in `ring_down`.
    fn stop(&mut self, older: usize, ring_down: &mut RingDown) {
        if let Some(voice) = self.voice.take() {
            ring_down.stop(self.last_ticks.in_order(older), &voice.gain());
        }
    }

    fn loudness(&self) -> f32 {
        self.voice.as_ref().map_or(0.0, Voice::loudness)
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a sampler has few voices")]
const LIMIT: u8 = SAMPLER_VOICES as u8;

/// A note that starts in the present tick, and what it plays.
#[derive(Clone, Copy, Debug)]
struct Next {
    note: NoteStart,
    chop: Chop,
}

const _: () = assert!(
    size_of::<Sampler>() <= INSTRUMENT_BYTES,
    "an instrument keeps to its share of the memory of a track"
);

impl Sampler {
    /// Creates a sampler in which no chop is set or sounds. `patch` holds [`SAMPLER`] as its
    /// instrument.
    ///
    /// A parameter that the patch does not declare counts as 0.
    #[must_use]
    pub fn new(patch: &Patch) -> Self {
        Self {
            table: Table::new(patch, Place::Instrument),
            chops: Chops::new(),
            voices: Voices::new(),
            limit: LIMIT,
            slots: [Slot::FREE; SAMPLER_VOICES],
            tail: Tail::new(),
            older: 0,
            ring_down: RingDown::new(),
        }
    }

    /// Returns the chops, for a change of one or of all of them.
    ///
    /// A sounding chop keeps the recording, the start, and the end that it had when its note
    /// started, but follows its settings. The function is safe to call in the audio path.
    pub const fn chops_mut(&mut self) -> &mut Chops {
        &mut self.chops
    }

    /// Starts a chop in the next tick that is rendered.
    ///
    /// A sounding chop goes on when the note starts none. The note of a chop that is not set
    /// is [silent](Placement::Silent). The note is dropped in these cases:
    ///
    /// - The number of the note is not below [`Chops::COUNT`].
    /// - The recording of the chop is missing in `recordings`, has 4 bits, or ends before
    ///   the chop starts.
    /// - A chop that it would end started less than
    ///   [`FadeOut::FRAMES`](vave_dsp::FadeOut::FRAMES) frames before.
    /// - The [plan](Self::follow_plan) of the block leaves the note out.
    ///
    /// The next [`TickContext`] has to hold the same recordings.
    pub fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) -> Placement {
        if self.is_silent(start) {
            return Placement::Silent;
        }
        if self.voices.skips_next() {
            return Placement::Dropped;
        }
        let Some(chop) = self.chops.get(start.number().number()) else {
            return Placement::Dropped;
        };
        let recording = recordings.get(usize::from(chop.recording()));
        let can_play = recording.is_some_and(|recording| {
            recording.format() == SampleFormat::ThreeBit && chop.start() < recording.samples()
        });
        if !can_play {
            return Placement::Dropped;
        }
        let group = chop.settings().choke_group();
        let mut gives_way = [false; SAMPLER_VOICES];
        for ((voice, slot), gives_way) in VoiceIndex::all().zip(&self.slots).zip(&mut gives_way) {
            let other = slot.settings().and_then(ChopSettings::choke_group);
            let is_same = self.voices.number(voice) == Some(start.number());
            *gives_way = is_same || group.is_some() && other == group;
        }
        let ends = |voice: VoiceIndex| gives_way.get(usize::from(voice.number())) == Some(&true);
        let slots = &self.slots;
        let loudness = |voice| loudness(slots, voice);
        let placement = self.voices.start_chop(start, self.limit, ends, loudness);
        let Placement::Started { voice, previous } = placement else {
            return placement;
        };
        for other in VoiceIndex::all() {
            if other != voice && ends(other) {
                self.end_chop(other);
                self.voices.end_voice(other);
                modulation.end_voice(other);
            }
        }
        if previous != Previous::Nothing {
            self.end_chop(voice);
            modulation.end_voice(voice);
        }
        modulation.note_on(voice, &note_values(start));
        if let Some(slot) = self.slots.get_mut(usize::from(voice.number())) {
            slot.next = Some(Next { note: start, chop });
        }
        placement
    }

    /// Lets a chop fade out in the tail. If that still holds the end of another chop, the ring-down
    /// takes this one.
    fn end_chop(&mut self, voice: VoiceIndex) {
        let Some(slot) = self.slots.get_mut(usize::from(voice.number())) else {
            return;
        };
        if self.tail.is_sounding() {
            slot.stop(self.older, &mut self.ring_down);
        } else if let Some(voice) = slot.voice.take() {
            voice.fade_out(&mut self.tail);
        }
    }

    /// Returns whether a note is [silent](Placement::Silent), so that a plan does not count
    /// it. It has the level 0, or its chop is not set.
    #[must_use]
    pub fn is_silent(&self, start: NoteStart) -> bool {
        let number = start.number().number();
        let is_unset = usize::from(number) < Chops::COUNT && self.chops.get(number).is_none();
        is_unset || is_silent(start)
    }

    /// Releases a note. The end of a note that no longer sounds does nothing.
    pub fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        if let Some(voice) = self.voices.note_off(end) {
            modulation.note_off(voice);
        }
    }

    /// Writes the next tick over both channels.
    ///
    /// `context` holds the modulation after its tick. The report counts a
    /// [`Fault::SilentRecording`] if the recording of a new chop is gone.
    #[inline(never)]
    pub fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        left.fill(0.0);
        right.fill(0.0);
        let recordings = context.recordings();
        self.tail.add(recordings, left, right);
        self.ring_down.add(left, right);
        for (index, slot) in VoiceIndex::all().zip(&mut self.slots) {
            let next = slot.next.take();
            if next.is_none() && slot.voice.is_none() {
                continue;
            }
            let values = Values::read(self.table, context.modulation(), index);
            if let Some(next) = next {
                slot.voice = Some(Voice::new(next.note, next.chop, &values));
                let [last, _] = slot.last_ticks.parts_mut(self.older);
                last.fill(0.0);
            }
            let Some(voice) = &mut slot.voice else {
                continue;
            };
            let number = self.voices.number(index);
            if let Some(chop) = number.and_then(|number| self.chops.get(number.number())) {
                voice.follow(chop.settings());
            }
            let chop = voice.chop();
            let recording = recordings.get(usize::from(chop.recording()));
            let is_sounding = recording.is_some_and(|recording| {
                let is_stretched = chop.settings().speed().is_stretched();
                let shifts =
                    is_stretched.then(|| Shifts::read(self.table, context.modulation(), index));
                let quarter_notes = context.quarter_notes_per_frame();
                let speeds = voice.wanted_speeds(&values, shifts, recording, quarter_notes);
                let recording = recording.up_to(chop.end());
                let frames_left = voice.set_speeds(speeds, &recording);
                voice.set_gains(&values, &recording);
                let frames = self.voices.frames(index);
                let [_, samples] = slot.last_ticks.parts_mut(self.older);
                voice.add(&recording, frames_left, frames, samples, [left, right])
            });
            if !is_sounding {
                slot.voice = None;
                if next.is_some() {
                    report.record(Fault::SilentRecording);
                }
            }
        }
        self.older = 1 - self.older;
    }

    /// Frees the voices whose chops have become silent.
    pub fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        for (index, slot) in VoiceIndex::all().zip(&mut self.slots) {
            if slot.voice.as_ref().is_none_or(Voice::is_over) {
                slot.voice = None;
                if self.voices.number(index).is_some() {
                    self.voices.end_voice(index);
                    modulation.end_voice(index);
                }
            }
        }
        self.voices.finish_tick();
    }

    /// Carries out the plan for the next block.
    ///
    /// The caller uses the function before the first tick of the block and before its
    /// notes. A chop that the plan ends stops at once in a [`RingDown`]. The notes that the
    /// plan leaves out never start. They are counted in the order of the calls of
    /// [`note_on`](Self::note_on), without those that are [silent](Self::is_silent).
    pub fn follow_plan(&mut self, plan: TrackPlan, modulation: &mut TrackModulation) {
        self.voices.follow(plan);
        loop {
            let slots = &self.slots;
            let loudness = |voice| loudness(slots, voice);
            let Some(index) = self.voices.next_to_end(self.limit, loudness) else {
                return;
            };
            if let Some(slot) = self.slots.get_mut(usize::from(index.number())) {
                slot.stop(self.older, &mut self.ring_down);
            }
            modulation.end_voice(index);
        }
    }

    /// Gives up the second voice if two chops sound, and returns whether it did.
    ///
    /// The quieter chop stops at once in a [`RingDown`], which costs less than a [`Tail`]. From
    /// then on, a new note ends the sounding chop, whatever their choke groups are. The caller
    /// uses the function between two blocks. It is safe to call in the audio path.
    pub fn drop_voice(&mut self, modulation: &mut TrackModulation) -> bool {
        let slots = &self.slots;
        let loudness = |voice| loudness(slots, voice);
        let Some(index) = self.voices.surplus_chop(1, loudness) else {
            return false;
        };
        self.limit = 1;
        if let Some(slot) = self.slots.get_mut(usize::from(index.number())) {
            slot.stop(self.older, &mut self.ring_down);
        }
        modulation.end_voice(index);
        true
    }

    /// Describes the voices for the plan of the next block, if a chop costs `cost` in a
    /// block. The caller uses the function between two blocks.
    #[must_use]
    pub fn voice_loads(&self, cost: Cycles) -> [Option<VoiceLoad>; VOICES] {
        self.voices.loads(|_| cost)
    }

    /// Returns whether a replaced chop still fades out in its [`Tail`].
    ///
    /// It then costs up to [`TAIL`](crate::overload::costs::TAIL) in the next block.
    #[must_use]
    pub const fn has_tail(&self) -> bool {
        self.tail.is_sounding()
    }

    /// Returns whether a chop that a plan has ended still rings down.
    #[must_use]
    pub const fn is_ringing_down(&self) -> bool {
        !self.ring_down.is_silent()
    }
}

fn loudness(slots: &[Slot; SAMPLER_VOICES], voice: VoiceIndex) -> f32 {
    let slot = slots.get(usize::from(voice.number()));
    slot.map_or(0.0, Slot::loudness)
}
