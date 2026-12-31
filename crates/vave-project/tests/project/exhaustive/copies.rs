use std::sync::LazyLock;

use vave_project::{PLACE_BYTES, PROJECTS, Project};

use super::state::{Copy, HIGHEST, LABELS, Label};
use crate::{
    labels::set_label,
    raw::{Bytes, Image, crc},
};

/// The bytes of a flash place for each copy and each way to read it.
pub(super) static BYTES: LazyLock<Vec<Bytes>> = LazyLock::new(|| {
    let mut all = Vec::new();
    for index in 0..BYTES_COUNT {
        let (index, body) = (index / 2, index % 2 != 0);
        let (index, confirmation) = (index / 2, index % 2 != 0);
        let (index, header) = (index / 2, index % 2 != 0);
        let (index, version) = (index / VERSIONS, index % VERSIONS);
        let (slot, sequence) = (index / SEQUENCES, index % SEQUENCES);
        let mut image = LABELS
            .get(version)
            .map_or(Image::new(Vec::new()), |label| Image::of(project(*label)));
        image.slot = slot.try_into().unwrap();
        image.sequence = sequence.try_into().unwrap();
        let mut bytes = image.bytes();
        for (is_valid, place) in [(header, 0), (confirmation, 256), (body, 512)] {
            if !is_valid {
                bytes[place] ^= 1;
            }
        }
        all.push(bytes);
    }
    all
});

pub(super) const SEQUENCES: usize = HIGHEST as usize + 1;
pub(super) const VERSIONS: usize = LABELS.len() + 1;
pub(super) const BYTES_COUNT: usize = PROJECTS * SEQUENCES * VERSIONS * 8;

pub(super) static BLANK: [u8; PLACE_BYTES] = [0xff; PLACE_BYTES];

pub(super) static ZEROED: [u8; PLACE_BYTES] = [0; PLACE_BYTES];

pub(super) fn bytes_of(copy: Copy) -> &'static [u8; PLACE_BYTES] {
    let version = if copy.is_mark {
        LABELS.len()
    } else {
        LABELS
            .iter()
            .position(|label| *label == copy.label)
            .unwrap()
    };
    let index = usize::from(copy.slot) * SEQUENCES + usize::from(copy.sequence);
    let index = [copy.header, copy.confirmation, copy.body]
        .iter()
        .fold(index * VERSIONS + version, |index, part| {
            index * 2 + usize::from(part.is_valid())
        });
    &BYTES[index]
}

/// The checksum that the store shows for a label.
pub(super) fn checksum(label: Label) -> u32 {
    static CHECKSUMS: LazyLock<[u32; LABELS.len()]> =
        LazyLock::new(|| LABELS.map(|label| crc(&Image::of(project(label)).body)));
    CHECKSUMS[LABELS.iter().position(|other| *other == label).unwrap()]
}

pub(super) fn project(label: Label) -> &'static Project {
    static PROJECTS: LazyLock<Vec<Project>> = LazyLock::new(|| {
        let projects = LABELS.map(|label| {
            let mut project = Project::new();
            let text = match label {
                Label::Kept => "Kept",
                Label::Old => "Old",
                Label::New => "New",
            };
            set_label(&mut project, text);
            project
        });
        projects.into()
    });
    &PROJECTS[LABELS.iter().position(|other| *other == label).unwrap()]
}
