// SPDX-License-Identifier: MIT
// A Win32 SRW lock is a single opaque DWORD, zero when it is free. Bits 0 to 30
// count the readers, all of them set mean exclusive access. Bit 31 says that
// threads sleep. msvcrt.asm has the same for PE32+.
#include "runtime.h"
#include "word_wait.h"
enum { SRW_SPINS = 128 };
#define SRW_EXCLUSIVE 0x7fffffffu
#define SRW_SLEEPERS 0x80000000u
static void srw_wait(u32 *lock, u32 *spins) {
    if (*spins) {
        --*spins;
        __asm__ volatile ("pause");
        return;
    }
    u32 old = __atomic_load_n(lock, __ATOMIC_RELAXED);
    if (!(old & SRW_EXCLUSIVE)) return;
    if (!(old & SRW_SLEEPERS) &&
        !__atomic_compare_exchange_n(lock, &old, old | SRW_SLEEPERS, 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED))
        return;
    word_wait(lock, old | SRW_SLEEPERS, UINT32_MAX);
    *spins = SRW_SPINS;
}
void WIN(InitializeSRWLock, 4) InitializeSRWLock(u32 *lock) { __atomic_store_n(lock, 0, __ATOMIC_RELAXED); }
int WIN(TryAcquireSRWLockExclusive, 4) TryAcquireSRWLockExclusive(u32 *lock) {
    u32 old = __atomic_load_n(lock, __ATOMIC_RELAXED);
    while (!(old & SRW_EXCLUSIVE)) {
        if (__atomic_compare_exchange_n(lock, &old, old | SRW_EXCLUSIVE, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return 1;
    }
    return 0;
}
void WIN(AcquireSRWLockExclusive, 4) AcquireSRWLockExclusive(u32 *lock) {
    u32 spins = SRW_SPINS;
    while (!TryAcquireSRWLockExclusive(lock)) srw_wait(lock, &spins);
}
void WIN(ReleaseSRWLockExclusive, 4) ReleaseSRWLockExclusive(u32 *lock) {
    // Only the address is used after this: another thread may free the lock.
    if (__atomic_exchange_n(lock, 0, __ATOMIC_SEQ_CST) & SRW_SLEEPERS) word_wake(lock, UINT32_MAX);
}
int WIN(TryAcquireSRWLockShared, 4) TryAcquireSRWLockShared(u32 *lock) {
    u32 old = __atomic_load_n(lock, __ATOMIC_RELAXED);
    while ((old & SRW_EXCLUSIVE) < SRW_EXCLUSIVE - 1) {
        if (__atomic_compare_exchange_n(lock, &old, old + 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return 1;
    }
    return 0;
}
void WIN(AcquireSRWLockShared, 4) AcquireSRWLockShared(u32 *lock) {
    u32 spins = SRW_SPINS;
    while (!TryAcquireSRWLockShared(lock)) srw_wait(lock, &spins);
}
void WIN(ReleaseSRWLockShared, 4) ReleaseSRWLockShared(u32 *lock) {
    u32 last = SRW_SLEEPERS;
    if (__atomic_sub_fetch(lock, 1, __ATOMIC_SEQ_CST) == last &&
        __atomic_compare_exchange_n(lock, &last, 0, 0, __ATOMIC_SEQ_CST, __ATOMIC_RELAXED))
        word_wake(lock, UINT32_MAX);
}

void WIN(InitializeConditionVariable, 4) InitializeConditionVariable(u32 *cv) { *cv = 0; }
void WIN(WakeAllConditionVariable, 4) WakeAllConditionVariable(u32 *cv) { wxe_call(0x283, U(cv), 0, 0, 0); }
void WIN(WakeConditionVariable, 4) WakeConditionVariable(u32 *cv) { wxe_call(0x282, U(cv), 0, 0, 0); }
int WIN(SleepConditionVariableSRW, 16) SleepConditionVariableSRW(u32 *cv, u32 *lock, u32 ms, u32 flags) {
    if (flags > 1 || !lock || !cv) {
        SetLastError(87);
        return 0;
    }
    if (!wxe_call(0x280, U(cv), 0, 0, 0)) {
        SetLastError(8);
        return 0;
    }
    if (flags)
        ReleaseSRWLockShared(lock);
    else
        ReleaseSRWLockExclusive(lock);
    int status = wxe_call(0x281, U(cv), ms, 0, 0);
    if (flags)
        AcquireSRWLockShared(lock);
    else
        AcquireSRWLockExclusive(lock);
    return status;
}
void __stdcall EnterCriticalSection(void *);
void __stdcall LeaveCriticalSection(void *);
int WIN(SleepConditionVariableCS, 12) SleepConditionVariableCS(u32 *cv, void *section, u32 ms) {
    if (!cv || !section) {
        SetLastError(87);
        return 0;
    }
    if (!wxe_call(0x280, U(cv), 0, 0, 0)) {
        SetLastError(8);
        return 0;
    }
    LeaveCriticalSection(section);
    int status = wxe_call(0x281, U(cv), ms, 0, 0);
    EnterCriticalSection(section);
    return status;
}
