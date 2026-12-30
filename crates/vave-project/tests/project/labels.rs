use vave_project::Project;
use vave_seq::{Edit, Tuning, TuningOffset, UserTuningIndex};

fn place() -> UserTuningIndex {
    UserTuningIndex::new(0).unwrap()
}

/// Marks a project with a text of at most 12 characters, which its first tuning holds.
pub(crate) fn set_label(project: &mut Project, label: &str) {
    let mut offsets = [TuningOffset::ZERO; 12];
    assert!(label.len() <= offsets.len() && label.is_ascii());
    for (offset, byte) in offsets.iter_mut().zip(label.bytes()) {
        *offset = TuningOffset::new(byte.into()).unwrap();
    }
    let edit = Edit::Tuning(place(), Tuning::new(offsets));
    project.edit_song(&edit).unwrap();
}

/// Returns the text that [`set_label`] has put into a project.
pub(crate) fn label(project: &Project) -> String {
    let offsets = project.song().tuning(place()).offsets().iter();
    let bytes = offsets.map(|offset| u8::try_from(offset.tenths()).unwrap());
    bytes
        .take_while(|byte| *byte != 0)
        .map(char::from)
        .collect()
}
