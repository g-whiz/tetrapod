/* The program with everything that it uses: code, data, results, and stack. The
   ROM clears nothing, so the file holds the zeros too. The program ends below
   0x01C7F000, where the firmware keeps records over a restart. */
ENTRY(ram_timing_entry)
SECTIONS {
  .entry 0x01c31000 : {
    KEEP(*(.entry))
    . = ALIGN(0x80);
    . += 0x78;
    LONG(__data_start)
    LONG(__stack_start)
  }
  .results 0x01c31100 : { KEEP(*(.results)) . = ALIGN(8); }
  .text : ALIGN(8) { *(.text*) . = ALIGN(8); }
  .rodata : ALIGN(8) { *(.rodata*) . = ALIGN(8); }
  .data : ALIGN(8) {
    __data_start = .;
    *(.data*) *(.bss*) *(COMMON)
    . = ALIGN(8);
    __stack_start = .;
    . += 0x4000;
    __stack_end = .;
    LONG(0)
  }
  /DISCARD/ : { *(.eh_frame*) *(.comment) }
}
ASSERT(ram_timing_entry == 0x01c31000, "the ROM calls the first byte of the program")
ASSERT(SIZEOF(.entry) == 0x100, "the entry exceeds its place")
ASSERT(__stack_end + 4 <= 0x01c7f000, "the program reaches the records of the firmware")
