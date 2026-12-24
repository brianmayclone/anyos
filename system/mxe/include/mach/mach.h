/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach/clock_types.h>
#include <mach/kern_return.h>
#include <mach/mach_error.h>
#include <mach/machine.h>
#include <mach/mach_time.h>
#include <mach/message.h>
#include <mach/port.h>
#include <mach/vm_types.h>
#define VM_PROT_NONE 0
#define VM_PROT_READ 1
#define VM_PROT_WRITE 2
#define VM_PROT_EXECUTE 4
#define VM_FLAGS_FIXED 0
#define VM_FLAGS_ANYWHERE 1
#define VM_MAKE_TAG(t) ((t) << 24)
#define VM_MEMORY_FOUNDATION 41
#define SYNC_POLICY_FIFO 0
#define MACH_NOTIFY_FIRST 0x40
#define MACH_NOTIFY_NO_SENDERS 0x46
#define MACH_NOTIFY_SEND_ONCE 0x47
#define MACH_NOTIFY_DEAD_NAME 0x48
#define MACH_NOTIFY_LAST 0x55
__BEGIN_DECLS
extern mach_port_t mach_task_self_, bootstrap_port; extern vm_size_t vm_page_size;
#define round_page(x) (((vm_offset_t)(x) + 4095) & ~(vm_offset_t)4095)
#define trunc_page(x) ((vm_offset_t)(x) & ~(vm_offset_t)4095)
#define mach_task_self() mach_task_self_
mach_port_t mach_thread_self(void); mach_port_t mach_host_self(void); mach_port_t mach_reply_port(void);
kern_return_t mach_port_allocate(ipc_space_t, mach_port_right_t, mach_port_name_t *); kern_return_t mach_port_construct(ipc_space_t, mach_port_options_t *, mach_port_context_t, mach_port_name_t *);
kern_return_t mach_port_destruct(ipc_space_t, mach_port_name_t, mach_port_delta_t, mach_port_context_t); kern_return_t mach_port_destroy(ipc_space_t, mach_port_name_t);
kern_return_t mach_port_deallocate(ipc_space_t, mach_port_name_t); kern_return_t mach_port_mod_refs(ipc_space_t, mach_port_name_t, mach_port_right_t, mach_port_delta_t);
kern_return_t mach_port_insert_right(ipc_space_t, mach_port_name_t, mach_port_t, mach_msg_type_name_t); kern_return_t mach_port_insert_member(ipc_space_t, mach_port_name_t, mach_port_name_t);
kern_return_t mach_port_extract_member(ipc_space_t, mach_port_name_t, mach_port_name_t); kern_return_t mach_port_type(ipc_space_t, mach_port_name_t, mach_port_type_t *);
typedef int *mach_port_info_t; kern_return_t mach_port_extract_right(ipc_space_t, mach_port_name_t, mach_msg_type_name_t, mach_port_t *, mach_msg_type_name_t *);
kern_return_t mach_port_get_refs(ipc_space_t, mach_port_name_t, mach_port_right_t, __uint32_t *); kern_return_t mach_port_set_attributes(ipc_space_t, mach_port_name_t, int, int *, __uint32_t);
kern_return_t mach_vm_allocate(vm_map_t, mach_vm_address_t *, mach_vm_size_t, int); kern_return_t mach_vm_deallocate(vm_map_t, mach_vm_address_t, mach_vm_size_t);
kern_return_t vm_allocate(vm_map_t, vm_address_t *, vm_size_t, int); kern_return_t vm_deallocate(vm_map_t, vm_address_t, vm_size_t);
kern_return_t vm_copy(vm_map_t, vm_address_t, vm_size_t, vm_address_t); kern_return_t vm_protect(vm_map_t, vm_address_t, vm_size_t, int, vm_prot_t);
kern_return_t semaphore_create(task_t, semaphore_t *, int, int); kern_return_t semaphore_destroy(task_t, semaphore_t); kern_return_t semaphore_signal(semaphore_t);
kern_return_t semaphore_wait(semaphore_t); kern_return_t semaphore_timedwait(semaphore_t, mach_timespec_t);
mach_port_t mk_timer_create(void); kern_return_t mk_timer_destroy(mach_port_t); kern_return_t mk_timer_arm(mach_port_t, __uint64_t); 
kern_return_t bootstrap_look_up(mach_port_t, const char *, mach_port_t *); kern_return_t bootstrap_check_in(mach_port_t, const char *, mach_port_t *); kern_return_t bootstrap_register(mach_port_t, char *, mach_port_t);
__END_DECLS
