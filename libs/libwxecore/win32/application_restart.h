// SPDX-License-Identifier: MIT
// Process-local restart settings. WXE remembers the registration, but does
// not automatically relaunch applications after a crash.
#pragma once

static u16 restart_line[1024];
static u32 restart_flags = ~0u;
static u32 restart_lock;

static void lock_restart(void) {
    while (__atomic_exchange_n(&restart_lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void unlock_restart(void) {
    __atomic_store_n(&restart_lock, 0, __ATOMIC_RELEASE);
}

u32 WIN(RegisterApplicationRestart, 8) RegisterApplicationRestart(const u16 *line, u32 flags) {
    if (flags & ~15u) return 0x80070057;
    // Do not access caller memory while holding the settings lock.
    u16 copy[1024];
    u32 n = 0;
    while (line && n < 1024 && (copy[n] = line[n])) ++n;
    if (n == 1024) return 0x80070057;
    copy[n] = 0;
    lock_restart();
    for (u32 i = 0; i <= n; ++i) restart_line[i] = copy[i];
    restart_flags = flags;
    unlock_restart();
    return 0;
}

u32 WIN(UnregisterApplicationRestart, 0) UnregisterApplicationRestart(void) {
    lock_restart();
    restart_flags = ~0u;
    unlock_restart();
    return 0;
}

u32 WIN(GetApplicationRestartSettings, 16)
GetApplicationRestartSettings(uintptr_t process, u16 *line, u32 *length, u32 *flags) {
    if (!length || (!line && *length)) return 0x80070057;
    if (process != UINTPTR_MAX) {
        u32 pid = GetProcessId(process);
        if (!pid) return 0x80070057;
        if (pid != GetProcessId(UINTPTR_MAX)) return 0x80070490;
    }
    u16 copy[1024];
    u32 n = 0;
    lock_restart();
    u32 saved = restart_flags;
    if (saved != ~0u) {
        do { copy[n] = restart_line[n]; } while (copy[n++]);
    }
    unlock_restart();
    if (saved == ~0u) return 0x80070490;
    u32 room = *length;
    *length = n;
    if (line && room < n) return 0x8007007a;
    if (line) for (u32 i = 0; i < n; ++i) line[i] = copy[i];
    if (flags) *flags = saved;
    return 0;
}
