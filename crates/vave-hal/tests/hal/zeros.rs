use core::{mem, num::NonZeroU32};

use vave_mod::Patch;
use vave_project::{CATALOGUE, PLACE_BYTES, Project, StoredCopy, write_copy};

use crate::unit::{project, slot};

fn bytes_of(project: &Project) -> Box<[u8; PLACE_BYTES]> {
    let mut bytes = Box::new([0; PLACE_BYTES]);
    assert!(write_copy(project, slot(0), NonZeroU32::MIN, &mut bytes));
    bytes
}

/// The firmware keeps the memory for a project as zeros, which take no room in the flash.
#[test]
fn a_project_of_zeros_is_an_empty_one_after_it_was_cleared() {
    #[expect(unsafe_code, reason = "Rust has no safe form of a value of zeros")]
    // SAFETY: The function panics for a type that does not allow zeros.
    let mut cleared: Box<Project> = Box::new(unsafe { mem::zeroed() });
    cleared.clear();
    assert_eq!(bytes_of(&cleared), bytes_of(&Project::new()));

    let full = bytes_of(&project("Full", 512));
    let copy = StoredCopy::read(&full).unwrap();
    let mut scratch = Patch::new();
    copy.load(&CATALOGUE, &mut scratch, &mut cleared).unwrap();
    assert_eq!(bytes_of(&cleared), full);
    cleared.clear();
    assert_eq!(bytes_of(&cleared), bytes_of(&Project::new()));
}
