/* Places the finished recovery core and its parameters between the start-up code
   and the rest of the firmware. */
SECTIONS {
  .recovery_parameters __recovery_parameters : {
    KEEP(*(.recovery_parameters))
  } > flash
  .recovery_core __recovery_core : {
    KEEP(*(.recovery_core))
    __recovery_core_size = . - __recovery_core;
    . = __recovery_core_end;
  } > flash
} INSERT AFTER .entry;
ASSERT(SIZEOF(.recovery_parameters) == 12, "the parameters of the recovery core are three words")
ASSERT(__recovery_core_size > 0, "the image holds no recovery core")
ASSERT(__recovery_parameters + SIZEOF(.recovery_parameters) <= __recovery_core, "the parameters overlap the recovery core")
