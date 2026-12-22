/* Places the finished recovery core, its parameters, and the word that the check
   of the clock compares with between the start-up code and the rest of the
   firmware. */
__clock_ticks = 0x02000310;
SECTIONS {
  .recovery_parameters __recovery_parameters : {
    KEEP(*(.recovery_parameters))
  } > flash
  .clock_ticks __clock_ticks : {
    KEEP(*(.clock_ticks))
  } > flash
  .recovery_core __recovery_core : {
    KEEP(*(.recovery_core))
    __recovery_core_size = . - __recovery_core;
    . = __recovery_core_end;
  } > flash
} INSERT AFTER .entry;
ASSERT(SIZEOF(.recovery_parameters) == 12, "the parameters of the recovery core are three words")
ASSERT(__recovery_core_size > 0, "the image holds no recovery core")
ASSERT(SIZEOF(.clock_ticks) == 4, "the expected ticks are one word")
ASSERT(__recovery_parameters + SIZEOF(.recovery_parameters) <= __clock_ticks, "the parameters overlap the expected ticks")
ASSERT(__clock_ticks + SIZEOF(.clock_ticks) <= __recovery_core, "the expected ticks overlap the recovery core")
