/* Linker script for .anyOS user programs (flat binary at 0x08000000) */
ENTRY(_start)

SECTIONS {
    . = 0x08000000;

    .text : {
        /* Ensure _start is at the very beginning */
        *(.text._start)
        *(.text .text.*)
    }

    /* Code, constants and data lie on pages of their own, so that each has its
       own rights: `anyelf` writes down where they begin. */
    .rodata : ALIGN(4096) {
        *(.rodata .rodata.*)
    }

    . = ALIGN(4096);
    .data : {
        *(.data .data.*)
    }

    .bss : {
        *(.bss .bss.* COMMON)
    }

    /DISCARD/ : {
        *(.eh_frame)
        *(.comment)
        *(.note*)
    }
}
