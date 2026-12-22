/* SPDX-License-Identifier: MIT
 * Functions the NVIDIA cores refer to but do not need on a PC with anyOS:
 * Tegra boards, NVLink switches, confidential computing, virtual machine
 * hosts and Linux file sharing. Each call is logged with its name. */
	.text

/* The kernel is built without return trampolines, too. */
.irp reg, rax, rbx, rcx, rdx, rsi, rdi, rbp, r8, r9, r10, r11, r12, r13, r14, r15
	.globl __x86_indirect_thunk_\reg
__x86_indirect_thunk_\reg:
	jmp *%\reg
.endr

.macro same name, target
	.globl \name
\name:	jmp \target
.endm
	same nvlink_malloc, ak_alloc
	same nvlink_free, ak_free
	same nvlink_memcpy, memcpy
	same nvlink_memset, memset
	same nvlink_strlen, strlen
	same nvlink_strcmp, strcmp
	same nvlink_strcpy, os_string_copy
	same nvlink_sleep, os_delay
	same nvlink_get_platform_time, ak_time_ns
	same nvlink_acquireLock, os_acquire_mutex
	same nvlink_releaseLock, os_release_mutex
	same nvlink_freeLock, os_free_mutex
	.globl nvlink_allocLock
nvlink_allocLock:
	movl $1, %edi
	jmp ak_semaphore_new

.macro absent result, names:vararg
.irp name, \names
	.globl \name
	.pushsection .rodata.str1.1, "aMS", @progbits, 1
.Lname_\name: .asciz "\name"
	.popsection
\name:
	movq $.Lname_\name, %rdi
	movl $\result, %esi
	jmp absent_call
.endr
.endm

/* No result, false, null or a count of zero */
	absent 0, nv_control_soc_irqs, nv_disable_clk, nv_dma_get_dev_pagemap, nv_dma_put_dev_pagemap
	absent 0, nv_dma_release_dma_buf, nv_dma_release_sgt, nv_get_disp_smmu_stream_ids
	absent 0, nv_i2c_add_adapter, nv_i2c_del_adapter, nv_i2c_unregister_clients
	absent 0, nv_schedule_uvm_isr, nv_schedule_uvm_resume_p2p, nv_tegra_get_rm_interface_type
	absent 0, nv_unregister_sgt, nv_unregister_user_pages, nvlink_assert, nvlink_is_admin
	absent 0, nvlink_is_fabric_manager, os_close_file, os_count_tail_pages, os_get_page_refcount
	absent 0, os_iommu_sva_unbind
	absent 0, nvswitch_os_add_client_event, nvswitch_os_assert_log, nvswitch_os_free
	absent 0, nvswitch_os_free_contig_memory, nvswitch_os_get_platform_time
	absent 0, nvswitch_os_get_platform_time_epoch, nvswitch_os_is_admin
	absent 0, nvswitch_os_is_fabric_manager, nvswitch_os_is_uuid_in_blacklist
	absent 0, nvswitch_os_malloc_trace, nvswitch_os_mem_read32, nvswitch_os_mem_write32
	absent 0, nvswitch_os_memcpy, nvswitch_os_memset, nvswitch_os_override_platform
	absent 0, nvswitch_os_print, nvswitch_os_report_error, nvswitch_os_sleep
	absent 0, nvswitch_os_snprintf, nvswitch_os_strlen, nvswitch_os_strncmp
	absent 0, nvswitch_os_vsnprintf

/* NV_ERR_NOT_SUPPORTED */
	absent 0x56, nv_acpi_d3cold_dsm_for_upstream_port, nv_acpi_ddc_method, nv_acpi_dod_method
	absent 0x56, nv_acpi_dsm_method, nv_acpi_get_powersource, nv_acpi_mux_method, nv_acpi_rom_method
	absent 0x56, nv_acquire_fabric_mgmt_cap, nv_add_mapping_context_to_file, nv_bpmp_send_mrq
	absent 0x56, nv_dma_import_dma_buf, nv_dma_import_from_fd, nv_dma_import_sgt, nv_enable_clk
	absent 0x56, nv_get_current_irq_priv_data, nv_get_device_memory_config, nv_get_egm_info
	absent 0x56, nv_get_max_freq, nv_get_num_dpaux_instances, nv_get_phys_pages
	absent 0x56, nv_get_syncpoint_aperture, nv_get_tegra_brightness_level, nv_i2c_bus_status
	absent 0x56, nv_i2c_transfer, nv_imp_enable_disable_rfl, nv_imp_get_import_data
	absent 0x56, nv_imp_get_uefi_data, nv_imp_icc_set_bw, nv_register_sgt, nv_register_user_pages
	absent 0x56, nv_schedule_uvm_drain_p2p, nv_set_freq, nv_set_tegra_brightness_level
	absent 0x56, nv_tegra_dce_client_ipc_send_recv, nv_tegra_dce_register_ipc_client
	absent 0x56, nv_tegra_dce_unregister_ipc_client, nvlink_acquire_fabric_mgmt_cap
	absent 0x56, os_alloc_pages_node, os_call_vgpu_vfio, os_device_vm_present
	absent 0x56, os_get_acpi_rsdp_from_uefi, os_get_numa_node_memory_usage, os_get_page
	absent 0x56, os_get_smbios_header, os_get_tegra_platform, os_inject_vgx_msi, os_iommu_sva_bind
	absent 0x56, os_lock_user_pages, os_lookup_user_io_memory, os_match_mmap_offset
	absent 0x56, os_numa_add_gpu_memory, os_numa_memblock_size, os_numa_remove_gpu_memory
	absent 0x56, os_offline_page_at_address, os_open_temporary_file, os_put_page, os_read_file
	absent 0x56, os_tegra_igpu_perf_boost, os_unlock_user_pages, os_write_file
	absent 0x56, nvswitch_os_acquire_fabric_mgmt_cap, nvswitch_os_alloc_contig_memory
	absent 0x56, nvswitch_os_get_os_version, nvswitch_os_get_pid
	absent 0x56, nvswitch_os_get_supported_register_events_params, nvswitch_os_map_dma_region
	absent 0x56, nvswitch_os_notify_client_event, nvswitch_os_read_registry_dword
	absent 0x56, nvswitch_os_remove_client_event, nvswitch_os_set_dma_mask
	absent 0x56, nvswitch_os_sync_dma_region_for_cpu, nvswitch_os_sync_dma_region_for_device
	absent 0x56, nvswitch_os_unmap_dma_region

/* The security protocol library is only used with confidential computing.
 * The build adds one line per missing function here. */
#include "absent-spdm.h"
	.section .note.GNU-stack, "", @progbits
