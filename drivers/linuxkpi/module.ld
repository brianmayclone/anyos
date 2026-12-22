/* Relocatable link that keeps the start-up lists and joins the sections. */
SECTIONS
{
	.text : { *(.text .text.*) }
	.rodata : { *(.rodata .rodata.*) }
	.data : {
		*(.data .data.* .data.rel.ro .data.rel.ro.*)
		. = ALIGN(8);
		__start_set_sysinit_set = .;
		KEEP(*(set_sysinit_set))
		__stop_set_sysinit_set = .;
		. = ALIGN(64);
		__start_set_pcpu = .;
		*(set_pcpu)
		. = ALIGN(64);
		__stop_set_pcpu = .;
	}
	.bss : { *(.bss .bss.* COMMON) }
	/DISCARD/ : { *(.comment .note .note.* .eh_frame .llvm_addrsig set_sys* set_mod* set_cons* set_db* set_sdt* set_kdb* set_vnet) }
}
