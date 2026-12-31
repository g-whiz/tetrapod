use crate::{
    Amount, Norm, VOICES, VoiceIndex,
    counts::{NOTE_VALUES, VOICE_TARGETS},
    source::VoiceSources,
};

const MIDDLE_PITCH: f32 = 60.0;

/// The values that a note brings to its voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteValues {
    count: u32,
    pitch: f32,
    level: Norm,
    pan: Amount,
    engine: Amount,
}

impl NoteValues {
    /// Creates the values of a note with `pitch` in semitones after tuning, where
    /// 60 is middle C.
    ///
    /// The random values of the note depend on `count`, so equal counts give equal
    /// values. For a note of a clip, the caller makes it from the place of the note
    /// in the clip and the pass, so that notes played by hand change nothing in the
    /// clip. Those count for themselves.
    #[must_use]
    pub const fn new(count: u32, pitch: f32, level: Norm) -> Self {
        Self {
            count,
            pitch,
            level,
            pan: Amount::ZERO,
            engine: Amount::ZERO,
        }
    }

    /// Sets the position between left at -1 and right at 1.
    #[must_use]
    pub const fn with_pan(self, pan: Amount) -> Self {
        Self { pan, ..self }
    }

    /// Sets the value whose meaning depends on the engine.
    #[must_use]
    pub const fn with_engine_value(self, engine: Amount) -> Self {
        Self { engine, ..self }
    }

    pub(crate) const fn count(&self) -> u32 {
        self.count
    }

    /// Returns the values that connections read, except the random one.
    pub(crate) fn sources(&self) -> (f32, f32) {
        (self.level.to_f32(), key_tracking(self.pitch))
    }

    /// Returns what the note adds to its parameters, in the order of
    /// `NoteValue::ALL`. A full level leaves its parameter as it is, and a level of
    /// 0 brings it to 0.
    pub(crate) fn offsets(&self) -> [f32; NOTE_VALUES] {
        [
            self.level.to_f32() - 1.0,
            self.pan.to_f32(),
            self.engine.to_f32(),
        ]
    }
}

fn key_tracking(pitch: f32) -> f32 {
    let key = (pitch - MIDDLE_PITCH) / MIDDLE_PITCH;
    if key.is_nan() {
        0.0
    } else {
        key.clamp(-1.0, 1.0)
    }
}

/// The place of a voice in the tables of [`Voices`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Column(u8);

impl Column {
    #[inline]
    pub(crate) const fn position(self) -> usize {
        self.0 as usize % VOICES
    }
}

/// The values of one parameter that differ between the voices of a track.
#[derive(Clone, Copy, Debug)]
pub struct VoiceRow<'a> {
    pub(crate) values: &'a [f32; VOICES],
    pub(crate) voices: &'a Voices,
}

impl VoiceRow<'_> {
    /// Returns the value for a voice, like
    /// [`voice_value`](crate::TrackModulation::voice_value).
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    #[must_use]
    pub fn of(&self, voice: VoiceIndex) -> f32 {
        self.values[self.voices.column(voice).position()]
    }
}

/// Exchanges two columns of a table.
pub(crate) fn exchange<T, const ROWS: usize>(
    table: &mut [[T; VOICES]; ROWS],
    first: Column,
    second: Column,
) {
    for row in table {
        row.swap(first.position(), second.position());
    }
}

/// The state of all voices, with one column for each.
///
/// The voices that sound have the first columns. Work for all of them is then a
/// loop over the start of a row, which has nothing to decide for each voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Voices {
    count: u8,
    columns: [Column; VOICES],
    pub(crate) sources: VoiceSources,
    pub(crate) values: [[f32; VOICES]; VOICE_TARGETS],
}

impl Voices {
    pub(crate) const IDLE: Self = {
        let mut columns = [Column(0); VOICES];
        let mut column = 0;
        while column < VOICES {
            #[expect(clippy::cast_possible_truncation, reason = "a track has 4 voices")]
            {
                columns[column] = Column(column as u8);
            }
            column += 1;
        }
        Self {
            count: 0,
            columns,
            sources: VoiceSources::INITIAL,
            values: [[0.0; VOICES]; VOICE_TARGETS],
        }
    };

    /// Returns the number of voices that sound.
    #[inline]
    pub(crate) fn count(&self) -> usize {
        usize::from(self.count)
    }

    #[inline]
    pub(crate) fn column(&self, voice: VoiceIndex) -> Column {
        self.columns[voice.position() % VOICES]
    }

    /// Returns the column of a voice if it sounds.
    pub(crate) fn sounding(&self, voice: VoiceIndex) -> Option<Column> {
        let column = self.column(voice);
        (column.0 < self.count).then_some(column)
    }

    /// Gives a silent voice a column among those that sound, and returns it.
    pub(crate) fn start(&mut self, voice: VoiceIndex) -> Column {
        let column = Column(self.count);
        self.exchange(self.column(voice), column);
        self.count += 1;
        column
    }

    /// Takes a voice out of those that sound.
    pub(crate) fn end(&mut self, voice: VoiceIndex) {
        if let Some(column) = self.sounding(voice) {
            self.count -= 1;
            self.exchange(column, Column(self.count));
        }
    }

    /// Takes every voice out of those that sound and forgets their values.
    pub(crate) fn end_all(&mut self) {
        self.count = 0;
        self.values = [[0.0; VOICES]; VOICE_TARGETS];
    }

    fn exchange(&mut self, first: Column, second: Column) {
        if first == second {
            return;
        }
        for column in &mut self.columns {
            if *column == first {
                *column = second;
            } else if *column == second {
                *column = first;
            }
        }
        self.sources.exchange(first, second);
        exchange(&mut self.values, first, second);
    }
}
