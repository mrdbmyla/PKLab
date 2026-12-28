ENTRY(entry)
SECTIONS {
  . = PAGE;
  .entry : { *(.entry) }
  ASSERT(. <= PAGE + 0x100, "trampoline overlaps PKLM")
  . = PAGE + 0x100;
  .mail : { *(.mail) }
  ASSERT(SIZEOF(.mail) == 76, "PKLM size mismatch")
  .text : { *(.text*) *(.rodata*) }
  ASSERT(. <= PAGE + 0x1000, "avatar exceeds its page")
  .forbidden : { *(.data*) *(.bss*) *(COMMON) }
  ASSERT(SIZEOF(.forbidden) == 0, "guest variables in RX")
  /DISCARD/ : { *(.ARM.exidx*) *(.comment*) *(.note*) }
}
