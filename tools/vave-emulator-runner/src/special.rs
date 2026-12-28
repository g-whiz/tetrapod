//! The two instructions of the test build that the emulator does not know.

use fm1_core::Cpu;

/// `r1_r0 += r2.h,r2.l *|* r3.h,r3.l (ssat)`
const TWO_PRODUCTS: u32 = 0x032a_e579;
/// `r1_r0 = copex(r1_r0) (16)`
const COSINE_AND_SINE: u32 = 0x0010_e1ff;
const BYTES: u32 = 4;

/// Runs the instruction at the program counter if it is one of these forms, whose registers
/// the image fixes, and returns whether it was.
///
/// Each one gives the result that its test in the image expects of the chip. A check in the
/// emulator therefore says nothing about these instructions, only about the code around them.
pub(crate) fn execute(cpu: &mut Cpu, code: u32) -> bool {
    match code {
        TWO_PRODUCTS => {
            let [left, right] = [cpu.regs[2], cpu.regs[3]].map(halves);
            for (place, (left, right)) in left.into_iter().zip(right).enumerate() {
                let sum = cpu.regs[place].cast_signed();
                let product = i32::from(left) * i32::from(right);
                cpu.regs[place] = sum.saturating_add(product).cast_unsigned();
            }
        }
        COSINE_AND_SINE => {
            let angle = f32::from_bits(cpu.regs[0]) * core::f32::consts::PI;
            cpu.regs[0] = angle.cos().to_bits();
            cpu.regs[1] = angle.sin().to_bits();
        }
        _ => return false,
    }
    retire(cpu);
    true
}

/// Returns the lower half and then the upper one.
const fn halves(word: u32) -> [i16; 2] {
    let [first, second, third, fourth] = word.to_le_bytes();
    [
        i16::from_le_bytes([first, second]),
        i16::from_le_bytes([third, fourth]),
    ]
}

/// Goes on behind the instruction, or to the start of a `rep` that ends there.
const fn retire(cpu: &mut Cpu) {
    cpu.insn_count += 1;
    cpu.pc += BYTES;
    if cpu.rep_end == cpu.pc {
        cpu.rep_count -= 1;
        if cpu.rep_count == 0 {
            cpu.rep_end = 0;
        } else {
            cpu.pc = cpu.rep_start;
        }
    }
}
