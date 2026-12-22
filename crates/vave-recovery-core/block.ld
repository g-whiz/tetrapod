/* Links the recovery core on its own. A reference to anything outside it, or
   any static data, fails the link. */
ENTRY(RECOVERY_TABLE)
SECTIONS {
  .recovery_core __recovery_core : {
    KEEP(*(.recovery_table))
    *(.text*)
    *(.rodata*)
    . = ALIGN(4);
  }
  .static_data : { *(.data*) *(.bss*) *(COMMON) }
}
ASSERT(RECOVERY_TABLE == __recovery_core, "the table must come first in the recovery core")
ASSERT(SIZEOF(.static_data) == 0, "the recovery core must hold no static data")
ASSERT(__recovery_core + SIZEOF(.recovery_core) <= __recovery_core_end, "the recovery core exceeds its place")
