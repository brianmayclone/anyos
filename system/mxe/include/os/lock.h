/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <sys/cdefs.h>
typedef struct os_unfair_lock_s { uint32_t _os_unfair_lock_opaque; } os_unfair_lock, *os_unfair_lock_t;
#define OS_UNFAIR_LOCK_INIT ((os_unfair_lock){0})
__BEGIN_DECLS
void os_unfair_lock_lock(os_unfair_lock_t); bool os_unfair_lock_trylock(os_unfair_lock_t); void os_unfair_lock_unlock(os_unfair_lock_t);
void os_unfair_lock_assert_owner(const os_unfair_lock *); void os_unfair_lock_assert_not_owner(const os_unfair_lock *);
__END_DECLS
