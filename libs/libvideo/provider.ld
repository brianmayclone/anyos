/* The anyOS loader expects two load segments, with virtual addresses
 * equal to file offsets up to the start of the BSS. */
PHDRS {
    rx PT_LOAD FILEHDR PHDRS FLAGS(5);
    rw PT_LOAD FLAGS(6);
    dyn PT_DYNAMIC FLAGS(6);
}
SECTIONS {
    . = SIZEOF_HEADERS;
    .text : { *(.text .text.* .plt .plt.*) } :rx
    .rodata : { *(.rodata .rodata.*) } :rx
    .dynsym : { *(.dynsym) } :rx
    .dynstr : { *(.dynstr) } :rx
    .hash : { *(.hash) } :rx
    .rela.dyn : { *(.rela.dyn) } :rx
    . = ALIGN(4096);
    .data : { *(.data .data.* .got .got.*) } :rw
    .dynamic : { *(.dynamic) } :rw :dyn
    .pad : { BYTE(0); . = ALIGN(4096); } :rw
    .bss (NOLOAD) : { *(.bss .bss.* COMMON) } :rw
    /DISCARD/ : { *(.comment .eh_frame .eh_frame_hdr .note.*) }
}
