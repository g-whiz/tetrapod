/* Moves the stacks that fm1.ld places: 16 KiB for the main code, and below them
   4 KiB for the interrupts. fm1.ld checks its static data against its own sizes,
   so this file checks it against these. */
__sstack_top = __stack_top - 0x4000;
__interrupt_stack_end = __sstack_top - 0x1000;
ASSERT(__fm1_statics_end <= __interrupt_stack_end, "the static data overlaps the stacks")
