/* Puts the recorded breaks into a segment of their own, at the first sector behind the
   last byte that the start-up code or the firmware loads from the flash. The packager
   takes them from there. They leave out the last 24 sectors of the application area. */
__breaks_limit = 0x020C0000;
MEMORY {
  breaks (r) : ORIGIN = 0x02000000, LENGTH = __breaks_limit - 0x02000000
}
SECTIONS {
  .fm1_assets ALIGN(__ram_code_load + SIZEOF(.ram_code), 0x1000) : {
    *(.rodata._R*8vave_app3app6BREAKS)
  } > breaks
} INSERT AFTER .ram_code;
ASSERT(SIZEOF(.fm1_assets) == __breaks_bytes, "the image does not hold the breaks as a segment of their own")
