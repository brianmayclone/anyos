/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach/mach.h>
/* A port that stands for memory, and what it can be mapped from. */
#define MAP_MEM_NAMED_CREATE 0x20000
#define MAP_MEM_VM_SHARE 0x400000
#define VM_INHERIT_SHARE 0
#define VM_INHERIT_COPY 1
#define VM_INHERIT_NONE 2
typedef __uint64_t memory_object_size_t;
__BEGIN_DECLS
kern_return_t mach_make_memory_entry_64(vm_map_t, memory_object_size_t *, memory_object_size_t, int, mach_port_t *, mach_port_t);
kern_return_t mach_vm_map(vm_map_t, mach_vm_address_t *, mach_vm_size_t, mach_vm_size_t, int, mach_port_t, memory_object_size_t, boolean_t, int, int, unsigned);
kern_return_t mach_vm_read_overwrite(vm_map_t, mach_vm_address_t, mach_vm_size_t, mach_vm_address_t, mach_vm_size_t *);
__END_DECLS
