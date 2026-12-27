ENTRY(entry)
SECTIONS {
  . = 0x00579604;
  .entry : { *(.entry) }
  ASSERT(. <= 0x00579700, "trampoline overlaps PKLM")
  . = 0x00579700;
  .mail : { *(.mail) }
  ASSERT(SIZEOF(.mail) == 76, "PKLM size mismatch")
  .text : { *(.text*) *(.rodata*) }
  ASSERT(. <= 0x0057A000, "avatar exceeds RX padding")
  .forbidden : { *(.data*) *(.bss*) *(COMMON) }
  ASSERT(SIZEOF(.forbidden) == 0, "guest variables in RX")
  /DISCARD/ : { *(.ARM.exidx*) *(.comment*) *(.note*) }
}
