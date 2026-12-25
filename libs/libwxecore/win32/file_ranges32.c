// SPDX-License-Identifier: MIT
// PE32 file locks and change notifications.
#include "runtime.h"
static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
int WIN(LockFile, 20) LockFile(u32 file, u32 low, u32 high, u32 size_low, u32 size_high) {
    return (int)wxe_call8(0x2c6, file, low, high, size_low, size_high, 0, 0, 0);
}
int WIN(UnlockFile, 20) UnlockFile(u32 file, u32 low, u32 high, u32 size_low, u32 size_high) {
    return (int)wxe_call8(0x2c7, file, low, high, size_low, size_high, 0, 0, 0);
}
// The kernel reads the OVERLAPPED of 64-bit programs.
typedef struct { u32 internal, internal_high, low, high, event; } Overlapped32;
static int change_ex(u32 service, u32 file, u32 flags, u32 reserved, u32 size_low, u32 size_high, Overlapped32 *o) {
    if (!o) return fail(87);
    uint64_t native[4] = {0, 0, o->low | (uint64_t)o->high << 32, o->event};
    int done = service == 0x2c8
        ? (int)wxe_call8(service, file, flags, reserved, size_low, size_high, U(native), 0, 0)
        : (int)wxe_call8(service, file, reserved, size_low, size_high, U(native), 0, 0, 0);
    if (done) o->internal = (u32)native[0], o->internal_high = (u32)native[1];
    return done;
}
int WIN(LockFileEx, 24) LockFileEx(u32 file, u32 flags, u32 reserved, u32 size_low, u32 size_high, void *overlapped) {
    return change_ex(0x2c8, file, flags, reserved, size_low, size_high, overlapped);
}
int WIN(UnlockFileEx, 20) UnlockFileEx(u32 file, u32 reserved, u32 size_low, u32 size_high, void *overlapped) {
    return change_ex(0x2c9, file, 0, reserved, size_low, size_high, overlapped);
}

// Like a network drive that cannot report changes.
u32 WIN(FindFirstChangeNotificationW, 12) FindFirstChangeNotificationW(const u16 *path, int recursive, u32 filter) {
    (void)recursive, (void)filter;
    fail(path ? 1 : 87);
    return UINT32_MAX;
}
u32 WIN(FindFirstChangeNotificationA, 12) FindFirstChangeNotificationA(const char *path, int recursive, u32 filter) {
    return FindFirstChangeNotificationW((const void *)path, recursive, filter);
}
int WIN(FindNextChangeNotification, 4) FindNextChangeNotification(u32 change) { return (void)change, fail(6); }
int WIN(FindCloseChangeNotification, 4) FindCloseChangeNotification(u32 change) { return (void)change, fail(6); }
