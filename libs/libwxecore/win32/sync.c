// SPDX-License-Identifier: MIT
// A Win32 SRW lock is a single opaque DWORD. Zero initializes the lock,
// UINT32_MAX means exclusive access, other values count readers.
#include "runtime.h"
void WIN(InitializeSRWLock, 4) InitializeSRWLock(u32 *lock) { __atomic_store_n(lock, 0, __ATOMIC_RELAXED); }
int WIN(TryAcquireSRWLockExclusive, 4) TryAcquireSRWLockExclusive(u32 *lock) {
    u32 old = 0;
    return __atomic_compare_exchange_n(lock, &old, UINT32_MAX, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED);
}
void WIN(AcquireSRWLockExclusive, 4) AcquireSRWLockExclusive(u32 *lock) {
    while (!TryAcquireSRWLockExclusive(lock))
        Sleep(1);
}
void WIN(ReleaseSRWLockExclusive, 4) ReleaseSRWLockExclusive(u32 *lock) {
    __atomic_store_n(lock, 0, __ATOMIC_RELEASE);
}
int WIN(TryAcquireSRWLockShared, 4) TryAcquireSRWLockShared(u32 *lock) {
    u32 old = __atomic_load_n(lock, __ATOMIC_RELAXED);
    while (old < UINT32_MAX - 1) {
        if (__atomic_compare_exchange_n(lock, &old, old + 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return 1;
    }
    return 0;
}
void WIN(AcquireSRWLockShared, 4) AcquireSRWLockShared(u32 *lock) {
    while (!TryAcquireSRWLockShared(lock))
        Sleep(1);
}
void WIN(ReleaseSRWLockShared, 4) ReleaseSRWLockShared(u32 *lock) {
    __atomic_fetch_sub(lock, 1, __ATOMIC_RELEASE);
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
