// SPDX-License-Identifier: MIT
// Process, thread and pipe ownership live in children.c and pipes.c.
#include "dispatcher.h"

u32 WIN(WaitForSingleObject, 8) WaitForSingleObject(u32 h, u32 ms) {
    if ((h >> 24) == 0x54)
        return wait_timer(h, ms);
    if ((h >> 24) == 0x52) {
        u32 r = wxe_call(0x274, h, ms, 0, 0);
        if (r == UINT32_MAX)
            SetLastError(6);
        return r;
    }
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

// Kernel WXE objects are shared with Win64. Reject unsupported security
// descriptors and inheritance before allocating a handle.
static u32 fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int local_access(const u32 *attrs) { return !attrs || (*attrs == 12 && !attrs[1] && !attrs[2]); }
static u32 event(const u32 *attrs, const void *name, u32 flags, u32 access) {
    if ((flags & ~3u) || (access & ~0x1f0003u))
        return fail(87);
    if (!local_access(attrs) || name || (access & 0x100002) != 0x100002)
        return fail(50);
    u32 h = wxe_call(0x270, 0, flags & 1, flags >> 1, 0);
    return h ? h : fail(8);
}
u32 WIN(CreateEventExW, 16) CreateEventExW(const u32 *attrs, const u16 *name, u32 flags, u32 access) {
    return event(attrs, name, flags, access);
}
u32 WIN(CreateEventExA, 16) CreateEventExA(const u32 *attrs, const char *name, u32 flags, u32 access) {
    return event(attrs, name, flags, access);
}
u32 WIN(CreateEventW, 16) CreateEventW(const u32 *attrs, int manual, int initial, const u16 *name) {
    return event(attrs, name, !!manual | (!!initial << 1), 0x1f0003);
}
u32 WIN(CreateEventA, 16) CreateEventA(const u32 *attrs, int manual, int initial, const char *name) {
    return event(attrs, name, !!manual | (!!initial << 1), 0x1f0003);
}
int WIN(SetEvent, 4) SetEvent(u32 h) { return wxe_call(0x271, h, 0, 0, 0) ? 1 : fail(6); }
int WIN(ResetEvent, 4) ResetEvent(u32 h) { return wxe_call(0x272, h, 0, 0, 0) ? 1 : fail(6); }
static u32 mutex(const u32 *attrs, const void *name, u32 flags, u32 access, int wide) {
    if ((flags & ~1u) || (access & ~0x1f0001u))
        return fail(87);
    // MUTEX_MODIFY_STATE is reserved. SYNCHRONIZE suffices to acquire
    // ownership. ReleaseMutex still checks the owner in the kernel.
    if (!local_access(attrs) || !(access & 0x100000))
        return fail(50);
    u32 h = wxe_call(wide ? 0x29c : 0x289, 0, flags, U(name), 0);
    return !h && !name ? fail(8) : h;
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
int WIN(ReleaseMutex, 4) ReleaseMutex(u32 h) { return wxe_call(0x28a, h, 0, 0, 0) ? 1 : fail(288); }
static u32 semaphore(const u32 *attrs, int initial, int max, const void *name) {
    if (initial < 0 || initial > max || max <= 0)
        return fail(87);
    if (!local_access(attrs) || name)
        return fail(50);
    u32 h = wxe_call(0x28b, 0, initial, max, 0);
    return h ? h : fail(8);
}
u32 WIN(CreateSemaphoreA, 16) CreateSemaphoreA(const u32 *attrs, int initial, int max, const char *name) {
    return semaphore(attrs, initial, max, name);
}
u32 WIN(CreateSemaphoreW, 16) CreateSemaphoreW(const u32 *attrs, int initial, int max, const u16 *name) {
    return semaphore(attrs, initial, max, name);
}
int WIN(ReleaseSemaphore, 12) ReleaseSemaphore(u32 h, int count, int *prev) {
    if (count <= 0)
        return fail(87);
    return wxe_call(0x28c, h, count, U(prev), 0) ? 1 : fail(298);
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
