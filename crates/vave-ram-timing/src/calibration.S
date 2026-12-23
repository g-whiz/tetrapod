/* Most functions run one instruction COPIES times in a row, or a loop
   for as many passes. They use only registers that a callee may change. */
    .equ COPIES, 256

    .macro function name
    .section .text.calibrate.\name,"ax",@progbits
    .p2align 3
    .globl calibrate_\name
calibrate_\name:
    .endm

    function empty
    rts

    function add
    r2 = 0
    .rept COPIES
    r2 = r2 + 1
    .endr
    rts

    function constant
    .rept COPIES
    r2 = 0x12345678
    .endr
    rts

    function empty_loop
    r2 = COPIES
    .p2align 2
1:
    r2 = r2 + -1
    if (r2 != 0) goto 1b
    rts

    function counted_loop
    r2 = COPIES
    .p2align 2
1:
    if (--r2 != 0) goto 1b
    rts

    function branch_not_taken
    r2 = 0
    .rept COPIES
    if (r2 != 0) goto 1f
1:
    .endr
    rts

    function branch_taken
    r2 = 1
    .rept COPIES
    if (r2 != 0) goto 1f
    nop
1:
    .endr
    rts

    function load_word
    r3 = calibration_word
    .rept COPIES
    r2 = [r3+0]
    .endr
    rts

    function load_and_use
    r3 = calibration_word
    .rept COPIES
    r2 = [r3+0]
    r1 = r2 + 1
    .endr
    rts

    function load_and_other
    r3 = calibration_word
    r0 = 0
    .rept COPIES
    r2 = [r3+0]
    r1 = r0 + 1
    .endr
    rts

    function store
    r3 = calibration_word
    r2 = 0
    .rept COPIES
    [r3+0] = r2
    .endr
    rts

    function float_add
    r1 = 0
    r2 = 0x3f800000
    .rept COPIES
    r1 = r1 + r2 (f)
    .endr
    rts

    function float_multiply
    r1 = 0x3f800000
    r2 = 0x3f800000
    .rept COPIES
    r1 = r1 * r2 (f)
    .endr
    rts

    function float_multiply_add
    r1 = 0
    r2 = 0x3f800000
    r3 = 0x3f800000
    .rept COPIES
    r1 += r2 * r3 (f)
    .endr
    rts

    function float_divide
    r1 = 0x3f800000
    r2 = 0x3f800000
    .rept COPIES
    r1 = r1 / r2 (f)
    .endr
    rts

    function call
    r1 = rets
    .rept COPIES
    call calibrate_empty
    .endr
    rets = r1
    rts

    /* Each pass loads the direction of its first branch, which jumps over one
       instruction or not. Only the list of directions differs between the cases. */
    .macro branch_pattern name
    function \name
    r3 = directions_\name
    r2 = COPIES
    .p2align 2
1:
    r1 = b[r3++=1] (u)
    if (r1 != 0) goto 2f
    nop
2:
    if (--r2 != 0) goto 1b
    rts
    .endm

    branch_pattern branch_always
    branch_pattern branch_never
    branch_pattern branch_alternating
    branch_pattern branch_random

    /* 2 + PASSES * (4 * COPIES) + (PASSES - 1) * 6 + 1 cycles, if an addition takes
       1 cycle, a loop 6 for each pass, and a branch that is not taken 1. */
    .equ PASSES, 233

    function known_cycles
    r3 = 0
    r2 = PASSES
    .p2align 2
1:
    .rept 4 * COPIES
    r3 = r3 + 1
    .endr
    if (--r2 != 0) goto 1b
    rts

    .section .rodata.directions,"a",@progbits
directions_branch_always:
    .fill COPIES, 1, 1
directions_branch_never:
    .fill COPIES, 1, 0
directions_branch_alternating:
    .rept COPIES / 2
    .byte 0, 1
    .endr
/* The alternating directions, shuffled with a xorshift generator. */
directions_branch_random:
    .byte 0, 1, 0, 0, 0, 1, 1, 1, 1, 0, 0, 1, 0, 0, 0, 1
    .byte 0, 1, 1, 0, 0, 0, 0, 1, 1, 0, 1, 0, 1, 1, 1, 0
    .byte 1, 1, 0, 1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 1, 0, 1
    .byte 0, 1, 1, 1, 0, 0, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1
    .byte 0, 0, 1, 1, 0, 1, 0, 1, 1, 1, 1, 0, 1, 0, 0, 1
    .byte 1, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0
    .byte 1, 1, 0, 0, 0, 1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0
    .byte 1, 1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 1, 1, 0, 1, 0
    .byte 1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 1, 0, 0, 0, 0, 1
    .byte 1, 1, 0, 0, 1, 0, 1, 0, 1, 1, 1, 0, 0, 0, 1, 0
    .byte 0, 0, 0, 0, 1, 0, 1, 1, 0, 1, 0, 0, 1, 0, 0, 1
    .byte 1, 1, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 1, 1, 1, 0
    .byte 0, 0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 1, 1
    .byte 1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 0, 0, 1, 1, 0
    .byte 0, 0, 1, 1, 1, 1, 0, 1, 0, 1, 1, 0, 0, 0, 0, 1
    .byte 0, 0, 0, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 0

    .section .data.calibration,"aw",@progbits
    .p2align 2
calibration_word:
    .4byte 0
