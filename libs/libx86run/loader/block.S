#ifdef __ELF__
    .section .rodata
#else
    .section .rdata,"dr"
#endif
    .global x86_block_file
    .balign 4096
x86_block_file:
    .incbin "x86run.elf"
#ifdef __ELF__
    .section .note.GNU-stack,"",%progbits
#endif
