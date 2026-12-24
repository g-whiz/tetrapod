//! The sampler, which plays slices of a recording.

mod slice;

use vave_mod::{Patch, Place, TrackModulation, VoiceIndex};
use vave_seq::{NoteEnd, NoteNumber, NoteStart};

use crate::{
    Fault, INSTRUMENT_BYTES, Recording, SAMPLER, SampleFormat, TickBuffer, TrackReport,
    context::{ParameterTable, TickContext, table_size},
    note::note_values,
    voices::{Placement, Previous, Tail, Voices, is_silent},
};
use slice::{Slice, Values, number};

type Table = ParameterTable<{ table_size(&SAMPLER) }>;

/// The state of a sampler with the parameters of [`SAMPLER`](crate::SAMPLER).
///
/// The number of a note selects a slice of the recording. The slices are equally long, and
/// the parameter `Slices` says how many of them a bar has. One slice sounds at a time. The
/// next one replaces it, and it then fades out.
///
/// In each control tick, the caller passes the notes, moves the modulation on, renders the
/// tick, and finishes it, in this order. All functions but [`new`](Self::new) are safe to
/// call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::{
///     SAMPLER, Recording, SampleFormat, TrackReport, sampler::Sampler, context::TickContext,
/// };
/// use vave_mod::{Norm, PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation};
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut data = [0; 384];
/// data[192..194].copy_from_slice(&16_384_i16.to_le_bytes());
/// let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_117.0, 1010, 1)?];
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Instrument, Some(&SAMPLER)))?;
/// for (number, choice, count) in [(0, 1, 65), (1, 1, 7)] {
///     let parameter = modulation.patch().parameter(Place::Instrument, number).unwrap();
///     modulation.apply(&PatchChange::Base(parameter, Norm::for_choice(choice, count)))?;
/// }
/// let mut sampler = Sampler::new(modulation.patch());
///
/// let number = NoteNumber::new(1)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let second_half = NoteStart::new(Frame::new(0)?, NoteId::new(0), number, pitch, 0);
/// sampler.note_on(second_half, &recordings, &mut modulation);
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
    voices: Voices,
    slice: Option<Slice>,
    next: Option<Next>,
    tail: Tail,
}

/// A note that starts in the present tick, and what it plays.
#[derive(Clone, Copy, Debug)]
struct Next {
    note: NoteStart,
    recording: u8,
    first_sample: u32,
}

const _: () = assert!(
    size_of::<Sampler>() <= INSTRUMENT_BYTES,
    "an instrument keeps to its share of the memory of a track"
);

impl Sampler {
    /// Creates a sampler without a sounding slice. `patch` holds
    /// [`SAMPLER`](crate::SAMPLER) as its instrument.
    ///
    /// A parameter that the patch does not declare counts as 0.
    #[must_use]
    pub fn new(patch: &Patch) -> Self {
        Self {
            table: Table::new(patch, Place::Instrument),
            voices: Voices::new(),
            slice: None,
            next: None,
            tail: Tail::new(),
        }
    }

    /// Starts a slice in the next tick that is rendered.
    ///
    /// A sounding slice goes on when the note starts none. While the parameter `Sample` is
    /// `Off`, each note is [silent](Placement::Silent). The note is dropped in these cases:
    ///
    /// - `Sample` selects a recording that is missing in `recordings` or has 4 bits.
    /// - The number of the note is not below the number of slices.
    /// - The sounding slice started less than [`FadeOut::FRAMES`](vave_dsp::FadeOut::FRAMES)
    ///   frames before.
    ///
    /// The next [`TickContext`] has to hold the same recordings.
    pub fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) -> Placement {
        let chosen = self.next_choice(number::SAMPLE, modulation);
        let recording = match chosen.and_then(|choice| choice.checked_sub(1)) {
            Some(recording) if !is_silent(start) => recording,
            _ => return Placement::Silent,
        };
        let chosen = recordings.get(usize::from(recording));
        let slice = chosen.and_then(|chosen| self.find_slice(start.number(), chosen, modulation));
        let Some(first_sample) = slice else {
            return Placement::Dropped;
        };
        let placement = self.voices.start_slice(start);
        if let Placement::Started { voice, previous } = placement {
            if previous != Previous::Nothing {
                modulation.end_voice(voice);
            }
            modulation.note_on(voice, &note_values(start));
            self.next = Some(Next {
                note: start,
                recording,
                first_sample,
            });
        }
        placement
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
    /// [`Fault::SilentRecording`] if the recording of a new slice is gone.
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
        let next = self.next.take();
        if next.is_some()
            && let Some(slice) = self.slice.take()
        {
            slice.fade_out(&mut self.tail);
        }
        self.tail.add(recordings, left, right);

        let Some(voice) = VoiceIndex::all().next() else {
            return;
        };
        if next.is_none() && self.slice.is_none() {
            return;
        }
        let values = Values::read(&self.table, context.modulation(), voice);
        let is_new = next.is_some();
        if let Some(next) = next {
            self.slice = Some(Slice::new(next.note, next.recording, &values));
        }
        let Some(slice) = &mut self.slice else {
            return;
        };
        let recording = recordings.get(usize::from(slice.recording()));
        let is_sounding = recording.is_some_and(|recording| {
            slice.set(&values, recording, context.quarter_notes_per_frame());
            if let Some(next) = next {
                slice.start_at(next.first_sample);
            }
            slice.add(recording, self.voices.frames(voice), left, right)
        });
        if !is_sounding {
            self.slice = None;
            if is_new {
                report.record(Fault::SilentRecording);
            }
        }
    }

    /// Frees the voice if its slice has become silent.
    pub fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        if self.slice.as_ref().is_none_or(Slice::is_over) {
            self.slice = None;
            let voice = self.voices.oldest_first().next();
            if let Some(voice) = voice {
                self.voices.end_voice(voice);
                modulation.end_voice(voice);
            }
        }
        self.voices.finish_tick();
    }

    /// Returns the first sample of the slice that a note plays.
    fn find_slice(
        &self,
        number: NoteNumber,
        recording: &Recording<'_>,
        modulation: &TrackModulation,
    ) -> Option<u32> {
        if recording.format() != SampleFormat::ThreeBit {
            return None;
        }
        let choice = self.next_choice(number::SLICES, modulation)?;
        let slices_per_bar = 1_u32.checked_shl(choice.into())?;
        let count = slices_per_bar.checked_mul(recording.bars().into())?;
        let number = u32::from(number.number());
        (number < count).then(|| first_sample(recording.samples(), number, count))
    }

    fn next_choice(&self, number: u8, modulation: &TrackModulation) -> Option<u8> {
        modulation.next_choice(self.table.get(number)?)
    }
}

/// Returns `samples` x `number` / `count`, rounded down, for a `number` below `count`. The
/// product itself can exceed 32 bits.
const fn first_sample(samples: u32, number: u32, count: u32) -> u32 {
    samples / count * number + samples % count * number / count
}
