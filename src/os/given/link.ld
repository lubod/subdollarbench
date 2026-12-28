/* The layout of the kernel. QEMU loads it at 0x80200000 and OpenSBI jumps
   there in supervisor mode with paging off. */
OUTPUT_ARCH(riscv)
ENTRY(_start)
SECTIONS {
  . = 0x80200000;
  .text : { *(.text.entry) *(.text .text.*) }
  .rodata : ALIGN(4096) { *(.rodata .rodata.* .srodata .srodata.*) }
  .data : ALIGN(4096) { *(.data .data.* .sdata .sdata.*) }
  .bss : ALIGN(4096) { _bss = .; *(.bss .bss.* .sbss .sbss.* COMMON) . = ALIGN(8); _ebss = .; }
  . = ALIGN(4096);
  . += 0x10000;
  _stack = .;
  _end = .;
}
