// Reads the retained RAM of a unit in download mode, for the command
// m-flasher run-ram ram-reader.bin --addr 0x01C30000 --read 0x01C7F000:LENGTH.

#define WINDOW_START 0x01C7F000
#define WINDOW_BYTES 0x800
#define READ_RAM 0xFD61
#define PART_BYTES 512

// Offsets in the USB command block of 31 bytes. The command starts at 15 and is
// big-endian. The block has no alignment, and a misaligned word load faults in
// the emulator, so the fields are read as bytes.
#define OPCODE 15
#define ADDRESS 17
#define LENGTH 21

// The ROM calls the first byte of the image with r0 pointing to three words: its
// send function, its receive function, and the address of the place that holds
// the handler of commands. A return value of 0 is known to work.
    .text
    .globl ram_reader
ram_reader:
    r1 = [r0+0]
    r2 = send_function
    [r2+0] = r1
    r3 = [r0+8]
    r1 = handler
    // Known loaders put csync on both sides of this store. Whether the ROM needs
    // it is not known.
    csync
    [r3+0] = r1
    csync
    r0 = 0
    rts

// The ROM calls this for every command, with r0 pointing to the command block.
// It returns 1 after it has answered, and 0 to leave the command to the ROM. A
// return of 1 without an answer would leave the host waiting for data.
handler:
    r2 = b[r0+OPCODE] (u)
    r3 = b[r0+OPCODE+1] (u)
    r2 = r2 << 8
    r2 |= r3
    r3 = READ_RAM
    if (r2 != r3) goto leave_to_rom

    r2 = b[r0+ADDRESS] (u)
    r3 = b[r0+ADDRESS+1] (u)
    r2 = r2 << 8
    r2 |= r3
    r3 = b[r0+ADDRESS+2] (u)
    r2 = r2 << 8
    r2 |= r3
    r3 = b[r0+ADDRESS+3] (u)
    r2 = r2 << 8
    r2 |= r3

    r1 = b[r0+LENGTH] (u)
    r3 = b[r0+LENGTH+1] (u)
    r1 = r1 << 8
    r1 |= r3

    // An address below the window wraps to a large offset. The length is then
    // compared with the bytes that are left, so no sum can overflow.
    r3 = WINDOW_START
    r0 = r2 - r3
    r3 = WINDOW_BYTES
    if (r0 >= r3) goto leave_to_rom
    if (r1 == 0) goto leave_to_rom
    r3 = r3 - r0
    if (r1 > r3) goto leave_to_rom

    [--sp] = {rets, r7-r4}
    r4 = r2
    r5 = r1
next_part:
    r6 = PART_BYTES
    if (r5 >= r6) goto send_part
    r6 = r5
send_part:
    r0 = r4
    r1 = r6
    r2 = send_function
    r2 = [r2+0]
    call r2
    r4 = r4 + r6
    r5 = r5 - r6
    if (r5 != 0) goto next_part
    r0 = 1
    {pc, r7-r4} = [sp++]

leave_to_rom:
    r0 = 0
    rts

    .p2align 2
send_function:
    .4byte 0
