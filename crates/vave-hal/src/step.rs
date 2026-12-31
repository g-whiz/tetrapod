//! Which byte the chip expects next, for the routine that writes.
//!
//! One word in RAM holds the step while the chip is selected, and each byte moves it on. A
//! processor that jumps by itself into another transfer thus finds a step that does not fit,
//! and sends nothing. A command goes out only if its code fits, too. The three bytes of an
//! address are added to the step behind them, so that the next transfer sees whether the chip
//! has the right one.
//!
//! The words have nothing in common with each other or with other numbers of the routine. No
//! difference between two of them is a byte. Only the methods of the registers that use a word
//! have it in a register, and none of them leaves it there, because a jump behind the load of
//! another one could use it a second time.

/// The chip is not selected, or it has no byte yet.
pub(crate) const COMMAND: u32 = 0x012d_2ab7;
/// The chip has a whole command, and may answer.
pub(crate) const ANSWER: u32 = 0x0219_104a;
/// The chip is selected for an erase.
pub(crate) const ERASE_READY: u32 = 0x0336_3cd5;
/// The chip is selected for a program.
pub(crate) const PROGRAM_READY: u32 = 0x0407_4692;
/// The chip may be at work, is not selected, or has no byte yet. Only the identifier of the chip,
/// which it does not tell while it works, leads from here to [`COMMAND`].
pub(crate) const WORKING: u32 = 0x052a_171e;
/// The chip has a whole command and may be at work, or begins as soon as it is no longer
/// selected.
pub(crate) const TOLD: u32 = 0x0611_31e3;
/// The bytes of the address of an erase.
pub(crate) const ERASE: [u32; 3] = [0x073c_24a1, 0x0823_1b6c, 0x0905_385f];
/// The bytes of the address of a program.
pub(crate) const PROGRAM: [u32; 3] = [0x0a31_4ac8, 0x0b0e_0f3d, 0x0c1f_40f6];
pub(crate) const CONTENTS: u32 = 0x0d28_130b;
/// The steps behind the first and the second byte of the identifier, if both were right.
pub(crate) const IDENTITY: [u32; 2] = [0x0e13_26d1, 0x0f3b_0c57];

/// Is added to the next step as long as the byte in front of it is on its way.
pub(crate) const ON_ITS_WAY: u32 = 0x4035_23c9;
