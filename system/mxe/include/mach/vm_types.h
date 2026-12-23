/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
typedef __UINT64_TYPE__ mach_vm_address_t, mach_vm_offset_t, mach_vm_size_t; typedef unsigned long vm_address_t, vm_offset_t, vm_size_t; typedef unsigned natural_t; typedef int integer_t; typedef __UINT32_TYPE__ vm_map_t, task_t, thread_t, host_t, ipc_space_t, semaphore_t; typedef int vm_prot_t, vm_inherit_t; typedef unsigned boolean_t;
