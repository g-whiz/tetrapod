//! The writes that an edit shares with an undo and a redo.
//!
//! Each function that writes a value returns whether the place had another one.

use vave_mod::LaneIndex;

use super::{Chunk, Chunks, Pages, Song, clip_mut, release_page, replace};
use crate::{
    ClipId, ClipIndex, ClipSettings, Key, LaneSettings, Launch, Mode, NOTES_PER_CHUNK, Note,
    SceneIndex, TrackIndex, TuningOffset, UserTuningIndex,
    clip::{Clip, Lane, Page},
    pool::PoolIndex,
};

impl Song {
    /// Gives a clip another revision, so that a track that plays it reads its settings and
    /// lanes again.
    pub(super) fn revise(&mut self, id: ClipId) {
        if let Some(revision) = clip_mut(&mut self.revisions, id) {
            *revision = revision.wrapping_add(1);
        }
    }

    pub(super) fn revise_track(&mut self, track: TrackIndex) {
        for clip in ClipIndex::all() {
            self.revise(ClipId::new(track, clip));
        }
    }

    pub(super) fn write_settings(&mut self, id: ClipId, settings: ClipSettings) -> bool {
        clip_mut(&mut self.clips, id).is_some_and(|clip| replace(&mut clip.settings, settings))
    }

    /// Writes the settings of a lane, which keeps its pages, or removes the lane with
    /// them.
    pub(super) fn write_lane(
        &mut self,
        id: ClipId,
        index: LaneIndex,
        settings: Option<LaneSettings>,
    ) -> bool {
        let Some(entry) = clip_mut(&mut self.clips, id).and_then(|clip| clip.lane_mut(index))
        else {
            return false;
        };
        let has_changed = entry.map(|lane| lane.settings) != settings;
        let pages = entry.map_or_default(|lane| lane.pages);
        if settings.is_none() {
            for page in pages {
                release_page(&mut self.pages, page);
            }
        }
        *entry = settings.map(|settings| Lane { settings, pages });
        has_changed
    }

    pub(super) fn write_launch(
        &mut self,
        scene: SceneIndex,
        track: TrackIndex,
        launch: Launch,
    ) -> bool {
        self.scenes
            .get_mut(scene.position())
            .and_then(|scene| scene.launches.get_mut(track.position()))
            .is_some_and(|entry| replace(entry, launch))
    }

    pub(super) fn write_scene_mode(
        &mut self,
        scene: SceneIndex,
        mode: Option<(Key, Mode)>,
    ) -> bool {
        self.scenes
            .get_mut(scene.position())
            .is_some_and(|scene| replace(&mut scene.mode, mode))
    }

    /// Writes the offsets of a tuning from the semitone `first` on.
    pub(super) fn write_offsets<const N: usize>(
        &mut self,
        index: UserTuningIndex,
        first: usize,
        offsets: [TuningOffset; N],
    ) -> bool {
        self.tunings
            .get_mut(index.position())
            .and_then(|tuning| tuning.offsets_mut().get_mut(first..)?.first_chunk_mut())
            .is_some_and(|entry| replace(entry, offsets))
    }

    pub(super) fn write_seed(&mut self, seed: u32) -> bool {
        replace(&mut self.seed, seed)
    }
}

impl Chunk {
    /// Exchanges a note with the one in its place, whose age becomes `age` unless that is
    /// `None`.
    #[inline]
    pub(super) fn exchange(&mut self, place: usize, note: &mut Note, age: Option<u8>) {
        if let Some(entry) = self.notes.get_mut(place % NOTES_PER_CHUNK) {
            core::mem::swap(entry, note);
        }
        if let Some(age) = age {
            self.ages.set(place, age);
        }
    }
}

/// Returns the chunk of a clip for a place, and takes one if the clip has none there.
pub(super) fn take_chunk(chunks: &mut Chunks, clip: &mut Clip, place: usize) -> Option<PoolIndex> {
    let entry = clip.chunks.get_mut(place / NOTES_PER_CHUNK)?;
    if entry.is_none() {
        *entry = chunks.take(Chunk::EMPTY);
    }
    *entry
}

/// Releases the chunk of a place if the clip has no notes in it any more.
pub(super) fn release_unused_chunk(chunks: &mut Chunks, clip: &mut Clip, place: usize) {
    let number = place / NOTES_PER_CHUNK;
    if number * NOTES_PER_CHUNK >= usize::from(clip.note_count)
        && let Some(chunk) = clip.chunks.get_mut(number).and_then(Option::take)
    {
        chunks.release(chunk);
    }
}

/// Returns the page with the number `number` of a lane, and takes one if the lane has none
/// there.
pub(super) fn take_page(pages: &mut Pages, lane: &mut Lane, number: usize) -> Option<PoolIndex> {
    let entry = lane.pages.get_mut(number)?;
    if entry.is_none() {
        *entry = pages.take(Page::EMPTY);
    }
    *entry
}

/// Releases a page of a lane if it has no value any more.
pub(super) fn release_empty_page(pages: &mut Pages, lane: &mut Lane, number: usize) {
    let page = lane
        .pages
        .get_mut(number)
        .and_then(|entry| entry.take_if(|page| pages.get(*page).is_some_and(Page::is_empty)));
    release_page(pages, page);
}
