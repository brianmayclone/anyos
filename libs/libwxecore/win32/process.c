// SPDX-License-Identifier: MIT
// Process, thread and pipe ownership live in children.c and pipes.c.
#include "dispatcher.h"

u32 WIN(CreateToolhelp32Snapshot, 8) CreateToolhelp32Snapshot(u32 flags, u32 pid) {
    // TH32CS_SNAPPROCESS ignores the target process ID.
    (void)pid;
    return wxe_call(0x2de, flags, 0, 0, 0);
}
int WIN(Process32FirstW, 8) Process32FirstW(u32 snapshot, void *entry) {
    return wxe_call(0x2df, snapshot, U(entry), 1, 0);
}
int WIN(Process32NextW, 8) Process32NextW(u32 snapshot, void *entry) {
    return wxe_call(0x2df, snapshot, U(entry), 0, 0);
}

u32 WIN(OpenProcess, 12) OpenProcess(u32 rights, int inherit, u32 pid) {
    return wxe_call(0x2dc, rights, inherit, pid, 0);
}

u32 WIN(WaitForSingleObject, 8) WaitForSingleObject(u32 h, u32 ms) {
    if ((h >> 24) == 0x54)
        return wait_timer(h, ms);
    if ((h >> 24) == 0x52)
        return wxe_call(0x274, h, ms, 0, 0);
    return wait_child(h, ms);
}
int WIN(CloseHandle, 4) CloseHandle(u32 h) {
    if ((h >> 24) == 0x54)
        return close_timer(h);
    if ((h >> 24) == 0x53)
        return close_port(h);
    if ((h >> 24) == 0x52) {
        if (wxe_call(3, h, 0, 0, 0) == 0)
            return 1;
        SetLastError(6);
        return 0;
    }
    if ((h >> 24) == 0x5a)
        return close_token(h);
    if (h < DISPATCH_CHILD) {
        if (wxe_call(3, h, 0, 0, 0) == 0)
            return 1;
        SetLastError(6);
        return 0;
    }
    return close_child(h);
}

// WXE32 has no queued user APCs yet. Both alertable and non-alertable
// waits observe the same owned child and deadline.
u32 WIN(WaitForSingleObjectEx, 12) WaitForSingleObjectEx(u32 h, u32 ms, int alertable) {
    (void)alertable;
    return WaitForSingleObject(h, ms);
}

// Kernel WXE objects share the Win64 namespace, access checks and errors.
u32 WIN(CreateEventExW, 16) CreateEventExW(const u32 *attrs, const u16 *name, u32 flags, u32 access) {
    return wxe_call(0x2be, U(attrs), U(name), flags, access);
}
u32 WIN(CreateEventExA, 16) CreateEventExA(const u32 *attrs, const char *name, u32 flags, u32 access) {
    return wxe_call(0x2bd, U(attrs), U(name), flags, access);
}
u32 WIN(CreateEventW, 16) CreateEventW(const u32 *attrs, int manual, int initial, const u16 *name) {
    return wxe_call(0x2bc, U(attrs), manual, initial, U(name));
}
u32 WIN(CreateEventA, 16) CreateEventA(const u32 *attrs, int manual, int initial, const char *name) {
    return wxe_call(0x270, U(attrs), manual, initial, U(name));
}
u32 WIN(OpenEventA, 12) OpenEventA(u32 access, int inherit, const char *name) {
    return wxe_call(0x2bf, access, inherit, U(name), 0);
}
u32 WIN(OpenEventW, 12) OpenEventW(u32 access, int inherit, const u16 *name) {
    return wxe_call(0x2c0, access, inherit, U(name), 0);
}
int WIN(SetEvent, 4) SetEvent(u32 h) { return wxe_call(0x271, h, 0, 0, 0); }
int WIN(ResetEvent, 4) ResetEvent(u32 h) { return wxe_call(0x272, h, 0, 0, 0); }
static u32 mutex(const u32 *attrs, const void *name, u32 flags, u32 access, int wide) {
    return wxe_call(wide ? 0x2b6 : 0x2b5, U(attrs), U(name), flags, access);
}
u32 WIN(CreateMutexExW, 16) CreateMutexExW(const u32 *attrs, const u16 *name, u32 flags, u32 access) {
    return mutex(attrs, name, flags, access, 1);
}
u32 WIN(CreateMutexExA, 16) CreateMutexExA(const u32 *attrs, const char *name, u32 flags, u32 access) {
    return mutex(attrs, name, flags, access, 0);
}
u32 WIN(CreateMutexA, 12) CreateMutexA(const u32 *attrs, int initial, const char *name) {
    return mutex(attrs, name, !!initial, 0x1f0001, 0);
}
u32 WIN(CreateMutexW, 12) CreateMutexW(const u32 *attrs, int initial, const u16 *name) {
    return mutex(attrs, name, !!initial, 0x1f0001, 1);
}
u32 WIN(OpenMutexA, 12) OpenMutexA(u32 access, int inherit, const char *name) {
    return wxe_call(0x2b7, access, inherit, U(name), 0);
}
u32 WIN(OpenMutexW, 12) OpenMutexW(u32 access, int inherit, const u16 *name) {
    return wxe_call(0x2b8, access, inherit, U(name), 0);
}
int WIN(ReleaseMutex, 4) ReleaseMutex(u32 h) { return wxe_call(0x28a, h, 0, 0, 0); }
u32 WIN(CreateSemaphoreA, 16) CreateSemaphoreA(const u32 *attrs, int initial, int max, const char *name) {
    return wxe_call(0x28b, U(attrs), initial, max, U(name));
}
u32 WIN(CreateSemaphoreW, 16) CreateSemaphoreW(const u32 *attrs, int initial, int max, const u16 *name) {
    return wxe_call(0x2cb, U(attrs), initial, max, U(name));
}
u32 WIN(CreateSemaphoreExA, 24)
CreateSemaphoreExA(const u32 *attrs, int initial, int max, const char *name, u32 flags, u32 access) {
    const u32 options[] = {U(name), flags, access};
    return wxe_call(0x2cc, U(attrs), initial, max, U(options));
}
u32 WIN(CreateSemaphoreExW, 24)
CreateSemaphoreExW(const u32 *attrs, int initial, int max, const u16 *name, u32 flags, u32 access) {
    const u32 options[] = {U(name), flags, access};
    return wxe_call(0x2cd, U(attrs), initial, max, U(options));
}
u32 WIN(OpenSemaphoreA, 12) OpenSemaphoreA(u32 access, int inherit, const char *name) {
    return wxe_call(0x2ce, access, inherit, U(name), 0);
}
u32 WIN(OpenSemaphoreW, 12) OpenSemaphoreW(u32 access, int inherit, const u16 *name) {
    return wxe_call(0x2cf, access, inherit, U(name), 0);
}
int WIN(ReleaseSemaphore, 12) ReleaseSemaphore(u32 h, int count, int *prev) {
    return wxe_call(0x28c, h, count, U(prev), 0);
}
u32 WIN(WaitForMultipleObjectsEx, 20)
    WaitForMultipleObjectsEx(u32 count, const u32 *handles, int all, u32 ms, int alertable) {
    if (!handles || !count || count > 64) {
        SetLastError(87);
        return UINT32_MAX;
    }
    if (count == 1)
        return WaitForSingleObjectEx(handles[0], ms, alertable);
    // Sequentially acquiring several objects would consume signals even
    // on timeout. A multi-object wait-all needs an atomic kernel operation.
    if (all) {
        SetLastError(50);
        return UINT32_MAX;
    }
    u32 start = GetTickCount();
    for (;;) {
        for (u32 i = 0; i < count; i++) {
            u32 status = WaitForSingleObject(handles[i], 0);
            if (status == UINT32_MAX)
                return status;
            if (status != 258)
                return status + i;
        }
        if (ms != UINT32_MAX && GetTickCount() - start >= ms)
            return 258;
        Sleep(1);
    }
}
u32 WIN(WaitForMultipleObjects, 16) WaitForMultipleObjects(u32 count, const u32 *handles, int all, u32 ms) {
    return WaitForMultipleObjectsEx(count, handles, all, ms, 0);
}
