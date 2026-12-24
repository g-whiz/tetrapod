/* Gives the two routines that run while the flash window is off an address in RAM.
   The start-up code copies neither of them, so RAM holds no code that writes flash
   until the driver copies it there. */
SECTIONS {
  .vave_look : ALIGN(32) {
    __vave_look_start = .;
    *(.vave_look)
    . = ALIGN(4);
    __vave_look_end = .;
  } > ram AT> flash
  .vave_write : ALIGN(32) {
    __vave_write_start = .;
    *(.vave_write)
    . = ALIGN(4);
    __vave_write_end = .;
  } > ram AT> flash
} INSERT AFTER .data;
__vave_look_load = LOADADDR(.vave_look);
__vave_write_load = LOADADDR(.vave_write);

NOCROSSREFS_TO(.entry .vave_look)
NOCROSSREFS_TO(.text .vave_look)
NOCROSSREFS_TO(.data .vave_look)
NOCROSSREFS_TO(.entry .vave_write)
NOCROSSREFS_TO(.text .vave_write)
NOCROSSREFS_TO(.data .vave_write)

/* The first byte of the store as the window shows it. The largest end of all contents in
   flash is that of the last section that has any there. */
ASSERT(LOADADDR(.vave_write) + SIZEOF(.vave_write) <= 0x020C4000, "the image reaches into the store")
ASSERT((__vave_look_load & 3) == 0 && (__vave_write_load & 3) == 0, "unaligned routine")
