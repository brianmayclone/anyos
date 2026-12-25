/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach/exception_types.h>
#include <mach/kern_return.h>
#include <mach/port.h>
#include <sys/cdefs.h>
typedef int thread_state_flavor_t; typedef __uint32_t *thread_state_t; typedef thread_state_flavor_t *exception_flavor_array_t;
#if defined(__x86_64__)
#define THREAD_STATE_NONE 13
#define x86_THREAD_STATE64 4
#define x86_FLOAT_STATE64 5
#else
#define THREAD_STATE_NONE 5
#define ARM_THREAD_STATE64 6
#define ARM_NEON_STATE64 17
#endif
__BEGIN_DECLS
kern_return_t thread_get_state(mach_port_t, thread_state_flavor_t, thread_state_t, __uint32_t *); kern_return_t thread_set_state(mach_port_t, thread_state_flavor_t, thread_state_t, __uint32_t);
kern_return_t thread_set_exception_ports(mach_port_t, exception_mask_t, mach_port_t, exception_behavior_t, thread_state_flavor_t);
kern_return_t thread_get_exception_ports(mach_port_t, exception_mask_t, exception_mask_array_t, __uint32_t *, exception_port_array_t, exception_behavior_array_t, exception_flavor_array_t);
__END_DECLS
