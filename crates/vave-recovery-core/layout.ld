/* The fixed places of the recovery core and of its parameters in the flash
   window. The start-up code of the image comes before them. The rest of the
   firmware comes after the whole place of the core, so it does not move when the
   core changes its size. */
__recovery_parameters = 0x02000300;
__recovery_core = 0x02000400;
__recovery_core_end = 0x02001400;
