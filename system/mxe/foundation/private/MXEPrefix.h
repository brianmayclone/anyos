// Included before every file of CoreFoundation: what an SDK brings along by
// accident, and a few private functions that MXE does not need.
#pragma once
#include <alloca.h>
#include <fcntl.h>
#include <mach/mach.h>
#include <strings.h>
#include <sys/ioctl.h>
#include <sys/param.h>
#include <sys/resource.h>
#include <sys/time.h>
typedef struct { int unused; } voucher_mach_msg_state_t;
#define VOUCHER_MACH_MSG_STATE_UNCHANGED ((voucher_mach_msg_state_t){0})
static inline void voucher_mach_msg_revert(voucher_mach_msg_state_t s) { (void)s; }
static inline voucher_mach_msg_state_t voucher_mach_msg_adopt(mach_msg_header_t *m) { (void)m; return VOUCHER_MACH_MSG_STATE_UNCHANGED; }
#include <pthread.h>
#include <unistd.h>
typedef pthread_t _CFThreadRef; typedef pthread_key_t _CFThreadSpecificKey;
extern int _CFThreadSetName(pthread_t, const char *);
#define KERN_INVALID_MEMORY_CONTROL 26
#define VM_FLAGS_PURGABLE 0
#define VM_PURGABLE_SET_STATE 0
#define VM_PURGABLE_NONVOLATILE 0
#define VM_PURGABLE_VOLATILE 1
#define VM_PURGABLE_EMPTY 2
static inline kern_return_t vm_purgable_control(vm_map_t t, vm_address_t a, int c, int *state) { *state = VM_PURGABLE_NONVOLATILE; return KERN_SUCCESS; }
static inline int pthread_getugid_np(uid_t *u, gid_t *g) { *u = geteuid(); *g = getegid(); return 0; }
