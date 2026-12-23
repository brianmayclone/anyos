/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <sys/cdefs.h>
#define OS_ATOMIC_INLINE static inline __attribute__((__always_inline__, __unused__))
OS_ATOMIC_INLINE int32_t OSAtomicAdd32(int32_t n, volatile int32_t *p) { return __atomic_fetch_add(p, n, 5) + n; }
OS_ATOMIC_INLINE int32_t OSAtomicIncrement32(volatile int32_t *p) { return __atomic_add_fetch(p, 1, 5); }
OS_ATOMIC_INLINE int32_t OSAtomicDecrement32(volatile int32_t *p) { return __atomic_sub_fetch(p, 1, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwap32(int32_t a, int32_t b, volatile int32_t *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE int32_t OSAtomicAdd32Barrier(int32_t n, volatile int32_t *p) { return __atomic_fetch_add(p, n, 5) + n; }
OS_ATOMIC_INLINE int32_t OSAtomicIncrement32Barrier(volatile int32_t *p) { return __atomic_add_fetch(p, 1, 5); }
OS_ATOMIC_INLINE int32_t OSAtomicDecrement32Barrier(volatile int32_t *p) { return __atomic_sub_fetch(p, 1, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwap32Barrier(int32_t a, int32_t b, volatile int32_t *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE int64_t OSAtomicAdd64(int64_t n, volatile int64_t *p) { return __atomic_fetch_add(p, n, 5) + n; }
OS_ATOMIC_INLINE int64_t OSAtomicIncrement64(volatile int64_t *p) { return __atomic_add_fetch(p, 1, 5); }
OS_ATOMIC_INLINE int64_t OSAtomicDecrement64(volatile int64_t *p) { return __atomic_sub_fetch(p, 1, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwap64(int64_t a, int64_t b, volatile int64_t *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE int64_t OSAtomicAdd64Barrier(int64_t n, volatile int64_t *p) { return __atomic_fetch_add(p, n, 5) + n; }
OS_ATOMIC_INLINE int64_t OSAtomicIncrement64Barrier(volatile int64_t *p) { return __atomic_add_fetch(p, 1, 5); }
OS_ATOMIC_INLINE int64_t OSAtomicDecrement64Barrier(volatile int64_t *p) { return __atomic_sub_fetch(p, 1, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwap64Barrier(int64_t a, int64_t b, volatile int64_t *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwapInt(int a, int b, volatile int *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwapLong(long a, long b, volatile long *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwapPtr(void *a, void *b, void *volatile *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwapIntBarrier(int a, int b, volatile int *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwapLongBarrier(long a, long b, volatile long *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE bool OSAtomicCompareAndSwapPtrBarrier(void *a, void *b, void *volatile *p) { return __atomic_compare_exchange_n(p, &a, b, 0, 5, 5); }
OS_ATOMIC_INLINE void OSMemoryBarrier(void) { __atomic_thread_fence(5); }
typedef int32_t OSSpinLock;
#define OS_SPINLOCK_INIT 0
__BEGIN_DECLS
void OSSpinLockLock(volatile OSSpinLock *); void OSSpinLockUnlock(volatile OSSpinLock *); bool OSSpinLockTry(volatile OSSpinLock *);
__END_DECLS
