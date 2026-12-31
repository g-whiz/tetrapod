/* Puts the table that the small cases read into a segment of its own, at the first sector
   behind the last byte that the start-up code or the firmware loads from the flash. The
   packager takes it from there. It leaves out the
   last 24 sectors of the application area, as the breaks of the release build do. */
__table_limit = 0x020C0000;
MEMORY {
  table (r) : ORIGIN = 0x02000000, LENGTH = __table_limit - 0x02000000
}
SECTIONS {
  .fm1_assets ALIGN(__ram_code_load + SIZEOF(.ram_code), 0x1000) : {
    *(.rodata._R*12vave_kernels5probe5table5TABLE)
  } > table
} INSERT AFTER .ram_code;
ASSERT(SIZEOF(.fm1_assets) > 0, "the image does not hold the table as a segment of its own")
/* Puts code that neither calls the code in RAM nor is called by it behind the constants.
   A call reaches 4 MiB, so all other code then lies lower and stays in reach for longer.
   Only the small cases and the drawing of shapes are large enough to matter. A call that
   reaches too far still fails the link. */
SECTIONS {
  .far_text : {
    *(.text._R*12vave_kernels5probe4code*)
    *(.text._R*12vave_kernels5probe12instructions*)
    *(.text._R*12vave_kernels5probe5mixed*)
    *(.text._R*11vave_canvas*)
    . = ALIGN(4);
  } > flash
} INSERT AFTER .text;
ASSERT(SIZEOF(.far_text) > 0, "no function fits the names of the code that lies behind the constants")
