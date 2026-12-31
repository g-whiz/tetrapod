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
NOCROSSREFS_TO(.far_text .vave_look)
NOCROSSREFS_TO(.data .vave_look)
NOCROSSREFS_TO(.entry .vave_write)
NOCROSSREFS_TO(.text .vave_write)
NOCROSSREFS_TO(.far_text .vave_write)
NOCROSSREFS_TO(.data .vave_write)

/* The packager takes nothing that reaches 0xE0000 of the flash, which the window shows at this
   address. The data of the unit and the store follow behind it. After these two routines, the flash
   holds the code that runs from RAM and the assets, so the end of each one counts. */
ASSERT(LOADADDR(.vave_write) + SIZEOF(.vave_write) <= 0x020DC000, "the image does not fit in a package")
ASSERT(SIZEOF(.ram_code) == 0 ? 1 : LOADADDR(.ram_code) + SIZEOF(.ram_code) <= 0x020DC000, "the code for RAM does not fit in a package")
ASSERT(SIZEOF(.fm1_assets) == 0 ? 1 : LOADADDR(.fm1_assets) + SIZEOF(.fm1_assets) <= 0x020DC000, "the assets do not fit in a package")
ASSERT((__vave_look_load & 3) == 0 && (__vave_write_load & 3) == 0, "unaligned routine")
