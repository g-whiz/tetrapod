use vave_kernels::LOG_REGISTER;

#[expect(
    unsafe_code,
    reason = "the emulator takes its log from a volatile write to a register"
)]
pub(crate) fn write_word(word: u32) {
    if cfg!(target_os = "none") {
        let register = core::ptr::with_exposed_provenance_mut::<u32>(LOG_REGISTER);
        // SAFETY: Only an image for the emulator contains this function, and on
        // the host the condition above keeps it from writing. The emulator
        // appends each aligned word that is written to this address to its log,
        // and the address is outside all memory that Rust manages.
        unsafe { register.write_volatile(word) };
    }
}

pub(crate) fn write_line(text: &str) {
    let mut word = [0; 4];
    let mut used = 0;
    for byte in text.bytes().chain(*b"\n") {
        word[used] = byte;
        used += 1;
        if used == word.len() {
            write_word(u32::from_le_bytes(word));
            word = [0; 4];
            used = 0;
        }
    }
    if used > 0 {
        write_word(u32::from_le_bytes(word));
    }
}
