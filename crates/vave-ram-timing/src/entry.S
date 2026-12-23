/* The ROM calls the first byte of the image with r0 pointing to three words: its
   send function, its receive function, and the address of the place that holds
   the handler of commands. */
    .section .entry,"ax",@progbits
    .globl ram_timing_entry
    .type handler,@function
ram_timing_entry:
    r1 = [r0+0]
    r2 = send_function
    [r2+0] = r1
    r3 = [r0+8]
    r1 = handler
    csync
    [r3+0] = r1
    csync
    r0 = 0
    rts

/* The ROM calls this for every command, with r0 pointing to the command block and
   r1 to 16 bytes for an answer. Rust runs on the stack of the program, because
   the size of that of the ROM is not known. The ROM's own function runs on the
   stack of the ROM. */
handler:
    [--sp] = {rets, r7-r4}
    r4 = sp
    r3 = __stack_end
    sp = r3
    r2 = reply
    call ram_timing_handle
    sp = r4
    r7 = r0
    r3 = reply
    r4 = [r3+0]
    r5 = [r3+4]
next_part:
    if (r5 == 0) goto done
    r6 = 512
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
    goto next_part
done:
    r0 = r7
    {pc, r7-r4} = [sp++]

    .section .data.entry,"aw",@progbits
    .p2align 2
send_function:
    .4byte 0
reply:
    .4byte 0, 0
