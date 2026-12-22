/* SPDX-License-Identifier: MIT
 * Functions the drivers refer to but do not call as long as no program opens
 * their device files: files, vnodes, user mappings, the FreeBSD console and
 * bus code for other devices. Each call is logged with its name and gives 0. */
	.text
.macro absent names:vararg
.irp name, \names
	.globl \name
	.pushsection .rodata.str1.1, "aMS", @progbits, 1
.Lname_\name: .asciz "\name"
	.popsection
	.pushsection .text.\name, "ax", @progbits
\name:
	leaq .Lname_\name(%rip), %rdi
	subq $8, %rsp
	call absent_call
	addq $8, %rsp
	xorl %eax, %eax
	ret
	.popsection
.endr
.endm

	absent AcpiEvaluateObject, AcpiFormatException, AcpiGetName, AcpiOsFree, _epoch_enter_preempt
	absent _epoch_exit_preempt, _falloc_noinstall, _fdrop, _vn_lock, acpi_evaluate_dsm_typed
	absent bus_generic_bind_intr, bus_generic_child_location, bus_generic_child_pnpinfo
	absent bus_generic_child_present, bus_generic_config_intr, bus_generic_describe_intr
	absent bus_generic_driver_added, bus_generic_get_bus_tag, bus_generic_get_cpus
	absent bus_generic_get_device_path, bus_generic_get_dma_tag, bus_generic_get_domain
	absent bus_generic_get_property, bus_generic_map_resource, bus_generic_new_pass
	absent bus_generic_print_child, bus_generic_resume_child, bus_generic_resume_intr
	absent bus_generic_suspend_child, bus_generic_suspend_intr, bus_generic_translate_resource
	absent bus_generic_unmap_resource, bus_null_rescan, cdev_pager_allocate, cfb_copyarea
	absent cfb_fillrect, cfb_imageblit, cloneuio, cnputc, cnputs, copyinstr, dev2udev
	absent eventfd_signal, falloc_caps, fb_deferred_io_mmap, fb_io_read, fb_io_write
	absent fdclose, fget, fget_unlocked, fgetown, finit, finstall, fiodgname_buf_get_ptr
	absent framebuffer_alloc, framebuffer_release, freeuio, fsetown, funsetown, getenv_string
	absent invfo_chmod, invfo_chown, invfo_kqfilter, invfo_rdwr, invfo_sendfile, invfo_truncate
	absent kcmp_cmp, knlist_add, knlist_init, knlist_remove, knote, knote_triv_copy
	absent linux_register_framebuffer, linux_unregister_framebuffer
	absent lkpi_eventfd_ctx_fdget, lkpi_eventfd_ctx_put, lkpi_vmf_insert_pfn_prot_locked
	absent msgbuf_addchar, msgbuf_addstr, msgbuf_clear, msgbuf_copy, msgbuf_lock
	absent msgbuf_peekbytes, msgbuf_reinit, pmap_remove_all, rm_destroy, rm_init_flags
	absent rms_destroy, rms_init, seldrain, selrecord, selwakeup, sess_hold, sess_release
	absent sglist_alloc, sglist_append_phys, sglist_free, subyte, suword64, swi_add, swi_sched
	absent tty_checkoutq, tty_putchar, uiomove, vm_mmap_object
	absent vm_object_set_memattr, vm_page_getfake, vm_page_iter_limit_init, vm_page_replace
	absent vm_page_updatefake, vm_page_valid, vm_pager_allocate, vn_fill_kinfo_vnode, vref, vrele
	absent acpi_target_system_state, debugfs_create_str, lim_cur_proc, vm_fault_disable_pagefaults
	absent vm_fault_enable_pagefaults, vm_map_find, vm_mmap_to_errno, vm_object_reference
	absent vm_page_iter_init, rman_get_end, rman_get_start

/* Address tables in the chipset, only Intel graphics before Gen6 */
	absent intel_gtt_chipset_flush, intel_gtt_clear_range, intel_gtt_get, intel_gtt_install_pte
	absent intel_gtt_read_pte

/* Nothing is mapped into programs yet. */
	.globl lkpi_unmap_mapping_range
lkpi_unmap_mapping_range:
	ret

/* Variables only used by such code, all zero */
	.bss
	.balign 64
.irp name, pageproc, pci_power_names, proctree_lock, initproc, cap_no_rights, net_epoch_preempt, consmsgbuf, constty, cn_mute
	.globl \name
\name:	.skip 64
.endr
.irp name, vop_stat_desc, vop_unlock_desc, devfs_iosize_max, log_open, linuxkpi_skip_ddb
	.globl \name
\name:	.skip 64
.endr
	.section .note.GNU-stack, "", @progbits
